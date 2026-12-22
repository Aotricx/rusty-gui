//! Windows backend: SChannel through SSPI (`secur32.dll`).
//!
//! The handshake is the standard `InitializeSecurityContextW` loop over a blocking
//! [`TcpStream`]. SChannel validates the chain against the Windows certificate stores and
//! the target name (`pszTargetName`) because manual credential validation is never
//! requested. Credentials use `SCH_CREDENTIALS`, which is what enables TLS 1.3 on
//! Windows 11 and Server 2022; older releases negotiate TLS 1.2. TLS 1.0 and 1.1 are
//! always disabled. Records are protected with `EncryptMessage` and opened with
//! `DecryptMessage`; shutdown sends `close_notify` via `ApplyControlToken`.
//!
//! This backend is compile-checked in CI but has not been exercised on a Windows host:
//! treat it as untested. [`super::TlsConfig::with_root_pem`] is not supported here.
use super::{TlsConfig, TlsError, TlsVersion, validate_host};
use crate::net::Watchdog;
use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::{Duration, Instant};

type Status = i32;

const SECPKG_CRED_OUTBOUND: u32 = 2;
const SECURITY_NATIVE_DREP: u32 = 0x10;
const SCH_CREDENTIALS_VERSION: u32 = 5;
const SCH_CRED_AUTO_CRED_VALIDATION: u32 = 0x20;
const SCH_CRED_NO_DEFAULT_CREDS: u32 = 0x10;
const SCH_USE_STRONG_CRYPTO: u32 = 0x0040_0000;
const SP_PROT_SSL2_CLIENT: u32 = 0x8;
const SP_PROT_SSL3_CLIENT: u32 = 0x20;
const SP_PROT_TLS1_0_CLIENT: u32 = 0x80;
const SP_PROT_TLS1_1_CLIENT: u32 = 0x200;
const SP_PROT_TLS1_2_CLIENT: u32 = 0x800;
const SP_PROT_TLS1_3_CLIENT: u32 = 0x2000;

const ISC_REQ_REPLAY_DETECT: u32 = 0x4;
const ISC_REQ_SEQUENCE_DETECT: u32 = 0x8;
const ISC_REQ_CONFIDENTIALITY: u32 = 0x10;
const ISC_REQ_ALLOCATE_MEMORY: u32 = 0x100;
const ISC_REQ_EXTENDED_ERROR: u32 = 0x4000;
const ISC_REQ_STREAM: u32 = 0x8000;
const ISC_FLAGS: u32 = ISC_REQ_SEQUENCE_DETECT
    | ISC_REQ_REPLAY_DETECT
    | ISC_REQ_CONFIDENTIALITY
    | ISC_REQ_ALLOCATE_MEMORY
    | ISC_REQ_EXTENDED_ERROR
    | ISC_REQ_STREAM;

const SECBUFFER_EMPTY: u32 = 0;
const SECBUFFER_DATA: u32 = 1;
const SECBUFFER_TOKEN: u32 = 2;
const SECBUFFER_EXTRA: u32 = 5;
const SECBUFFER_STREAM_TRAILER: u32 = 6;
const SECBUFFER_STREAM_HEADER: u32 = 7;
const SECBUFFER_APPLICATION_PROTOCOLS: u32 = 18;
const SECBUFFER_VERSION: u32 = 0;

const SECPKG_ATTR_STREAM_SIZES: u32 = 4;
const SECPKG_ATTR_CONNECTION_INFO: u32 = 0x5A;
const SECPKG_ATTR_APPLICATION_PROTOCOL: u32 = 35;
const SEC_APPLICATION_PROTOCOL_NEGOTIATION_EXT_ALPN: u32 = 2;
const SEC_APPLICATION_PROTOCOL_NEGOTIATION_STATUS_SUCCESS: u32 = 1;
const SCHANNEL_SHUTDOWN: u32 = 1;

const SEC_E_OK: Status = 0;
const SEC_I_CONTINUE_NEEDED: Status = 0x0009_0312;
const SEC_I_CONTEXT_EXPIRED: Status = 0x0009_0317;
/// The server asked for an optional client certificate.
const SEC_I_INCOMPLETE_CREDENTIALS: Status = 0x0009_0320;
const SEC_I_RENEGOTIATE: Status = 0x0009_0321;
const SEC_E_INCOMPLETE_MESSAGE: Status = 0x8009_0318_u32 as i32;

/// Statuses that mean the peer certificate was rejected.
const CERTIFICATE_STATUSES: [u32; 9] = [
    0x8009_0325, // SEC_E_UNTRUSTED_ROOT
    0x8009_0322, // SEC_E_WRONG_PRINCIPAL
    0x8009_0328, // SEC_E_CERT_EXPIRED
    0x8009_0327, // SEC_E_CERT_UNKNOWN
    0x800B_010F, // CERT_E_CN_NO_MATCH
    0x800B_0109, // CERT_E_UNTRUSTEDROOT
    0x800B_0101, // CERT_E_EXPIRED
    0x800B_010A, // CERT_E_CHAINING
    0x800B_0112, // CERT_E_UNTRUSTEDTESTROOT
];

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SecHandle {
    lower: usize,
    upper: usize,
}

#[repr(C)]
struct SecBuffer {
    size: u32,
    kind: u32,
    data: *mut c_void,
}

impl SecBuffer {
    fn new(kind: u32, data: *mut u8, size: usize) -> Self {
        Self {
            size: size as u32,
            kind,
            data: data.cast(),
        }
    }
    fn empty() -> Self {
        Self::new(SECBUFFER_EMPTY, null_mut(), 0)
    }
}

#[repr(C)]
struct SecBufferDesc {
    version: u32,
    count: u32,
    buffers: *mut SecBuffer,
}

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *mut u16,
}

#[repr(C)]
struct TlsParameters {
    alpn_count: u32,
    alpn_ids: *mut UnicodeString,
    disabled_protocols: u32,
    disabled_crypto_count: u32,
    disabled_crypto: *mut c_void,
    flags: u32,
}

#[repr(C)]
struct SchCredentials {
    version: u32,
    cred_format: u32,
    cred_count: u32,
    creds: *mut *const c_void,
    root_store: *mut c_void,
    mapper_count: u32,
    mappers: *mut *mut c_void,
    session_lifespan: u32,
    flags: u32,
    tls_parameters_count: u32,
    tls_parameters: *mut TlsParameters,
}

#[repr(C)]
#[derive(Default)]
struct StreamSizes {
    header: u32,
    trailer: u32,
    max_message: u32,
    buffers: u32,
    block_size: u32,
}

#[repr(C)]
#[derive(Default)]
struct ConnectionInfo {
    protocol: u32,
    cipher: u32,
    cipher_strength: u32,
    hash: u32,
    hash_strength: u32,
    exchange: u32,
    exchange_strength: u32,
}

#[repr(C)]
struct ApplicationProtocol {
    status: u32,
    extension: u32,
    size: u8,
    id: [u8; 255],
}

#[link(name = "secur32")]
unsafe extern "system" {
    fn AcquireCredentialsHandleW(
        principal: *const u16,
        package: *const u16,
        usage: u32,
        logon_id: *const c_void,
        auth_data: *const c_void,
        get_key: *const c_void,
        get_key_arg: *const c_void,
        credential: *mut SecHandle,
        expiry: *mut i64,
    ) -> Status;
    fn FreeCredentialsHandle(credential: *mut SecHandle) -> Status;
    fn InitializeSecurityContextW(
        credential: *mut SecHandle,
        context: *mut SecHandle,
        target: *const u16,
        flags: u32,
        reserved1: u32,
        drep: u32,
        input: *mut SecBufferDesc,
        reserved2: u32,
        new_context: *mut SecHandle,
        output: *mut SecBufferDesc,
        attrs: *mut u32,
        expiry: *mut i64,
    ) -> Status;
    fn DeleteSecurityContext(context: *mut SecHandle) -> Status;
    fn ApplyControlToken(context: *mut SecHandle, input: *mut SecBufferDesc) -> Status;
    fn EncryptMessage(
        context: *mut SecHandle,
        qop: u32,
        message: *mut SecBufferDesc,
        sequence: u32,
    ) -> Status;
    fn DecryptMessage(
        context: *mut SecHandle,
        message: *mut SecBufferDesc,
        sequence: u32,
        qop: *mut u32,
    ) -> Status;
    fn QueryContextAttributesW(
        context: *mut SecHandle,
        attribute: u32,
        buffer: *mut c_void,
    ) -> Status;
    fn FreeContextBuffer(buffer: *mut c_void) -> Status;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(super) struct Stream {
    tcp: Arc<TcpStream>,
    credential: SecHandle,
    context: SecHandle,
    sizes: StreamSizes,
    /// Received ciphertext not yet decrypted.
    encrypted: Vec<u8>,
    /// Decrypted bytes not yet returned.
    plain: Vec<u8>,
    plain_pos: usize,
    eof: bool,
    closed: bool,
    poisoned: bool,
    alpn: Option<String>,
    version: Option<TlsVersion>,
    target: Vec<u16>,
}

// SAFETY: the SSPI handles are plain values used by one thread at a time (`&mut self`).
unsafe impl Send for Stream {}

fn status_error(status: Status, what: &str) -> TlsError {
    if CERTIFICATE_STATUSES.contains(&(status as u32)) {
        TlsError::Certificate(format!("{what}: status 0x{:08X}", status as u32))
    } else {
        TlsError::Handshake(format!("{what}: status 0x{:08X}", status as u32))
    }
}

fn read_some(mut tcp: &TcpStream, into: &mut Vec<u8>) -> Result<usize, TlsError> {
    let mut buf = [0u8; 16 * 1024];
    match tcp.read(&mut buf) {
        Ok(0) => Err(TlsError::Handshake(
            "connection closed during handshake".into(),
        )),
        Ok(n) => {
            into.extend_from_slice(&buf[..n]);
            Ok(n)
        }
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            Err(TlsError::Timeout)
        }
        Err(e) => Err(TlsError::Io(e)),
    }
}

pub(super) fn connect(host: &str, port: u16, config: &TlsConfig) -> Result<Stream, TlsError> {
    validate_host(host)?;
    let deadline = Instant::now().checked_add(config.connect_timeout());
    if !config.root_ders().is_empty() {
        return Err(TlsError::InvalidInput(
            "custom root certificates are not supported by the SChannel backend",
        ));
    }
    let tcp =
        crate::ipc::dial_tcp((host, port), config.connect_timeout()).map_err(|e| match e {
            crate::ipc::IpcError::Io(e) => TlsError::Io(e),
            _ => TlsError::InvalidInput("cannot resolve host"),
        })?;
    handshake_until(tcp, host, config, deadline)
}

/// Runs the SChannel handshake over an already connected socket.
pub(super) fn handshake(
    tcp: TcpStream,
    host: &str,
    config: &TlsConfig,
) -> Result<Stream, TlsError> {
    let deadline = Instant::now().checked_add(config.connect_timeout());
    handshake_until(tcp, host, config, deadline)
}

/// The connect timeout bounds the whole handshake, however slowly the peer drips.
fn handshake_until(
    tcp: TcpStream,
    host: &str,
    config: &TlsConfig,
    deadline: Option<Instant>,
) -> Result<Stream, TlsError> {
    if !config.root_ders().is_empty() {
        return Err(TlsError::InvalidInput(
            "custom root certificates are not supported by the SChannel backend",
        ));
    }
    tcp.set_read_timeout(Some(config.connect_timeout()))?;
    tcp.set_write_timeout(Some(config.connect_timeout()))?;
    let _ = tcp.set_nodelay(true);
    let tcp = Arc::new(tcp);

    // Credentials: TLS 1.2 and 1.3 only, strong crypto, automatic chain and name validation.
    let mut disabled =
        SP_PROT_SSL2_CLIENT | SP_PROT_SSL3_CLIENT | SP_PROT_TLS1_0_CLIENT | SP_PROT_TLS1_1_CLIENT;
    if config.min_version() == TlsVersion::Tls13 {
        disabled |= SP_PROT_TLS1_2_CLIENT;
    }
    let mut params = TlsParameters {
        alpn_count: 0,
        alpn_ids: null_mut(),
        disabled_protocols: disabled,
        disabled_crypto_count: 0,
        disabled_crypto: null_mut(),
        flags: 0,
    };
    let mut cred = SchCredentials {
        version: SCH_CREDENTIALS_VERSION,
        cred_format: 0,
        cred_count: 0,
        creds: null_mut(),
        root_store: null_mut(),
        mapper_count: 0,
        mappers: null_mut(),
        session_lifespan: 0,
        flags: SCH_CRED_AUTO_CRED_VALIDATION | SCH_CRED_NO_DEFAULT_CREDS | SCH_USE_STRONG_CRYPTO,
        tls_parameters_count: 1,
        tls_parameters: &mut params,
    };
    let package = wide("Microsoft Unified Security Protocol Provider");
    let mut credential = SecHandle::default();
    let mut expiry = 0i64;
    let status = unsafe {
        AcquireCredentialsHandleW(
            null(),
            package.as_ptr(),
            SECPKG_CRED_OUTBOUND,
            null(),
            (&mut cred as *mut SchCredentials).cast(),
            null(),
            null(),
            &mut credential,
            &mut expiry,
        )
    };
    if status != SEC_E_OK {
        return Err(TlsError::Unavailable(format!(
            "SChannel credentials unavailable: status 0x{:08X}",
            status as u32
        )));
    }
    let mut stream = Stream {
        tcp,
        credential,
        context: SecHandle::default(),
        sizes: StreamSizes::default(),
        encrypted: vec![],
        plain: vec![],
        plain_pos: 0,
        eof: false,
        closed: false,
        poisoned: false,
        alpn: None,
        version: None,
        target: wide(host),
    };
    // On failure the Drop impl releases whatever was acquired so far.
    let watchdog = match deadline {
        Some(at) => Some(Watchdog::arm(&stream.tcp, at)?),
        None => None,
    };
    let result = stream.handshake(config);
    if watchdog.is_some_and(Watchdog::disarm) {
        return Err(TlsError::Timeout);
    }
    result?;
    stream.tcp.set_read_timeout(Some(config.io_timeout()))?;
    stream.tcp.set_write_timeout(Some(config.io_timeout()))?;
    stream.query_attributes();
    Ok(stream)
}

fn alpn_buffer(protocols: &[String]) -> Vec<u8> {
    let mut list = vec![];
    for p in protocols {
        list.push(p.len() as u8);
        list.extend_from_slice(p.as_bytes());
    }
    // SEC_APPLICATION_PROTOCOLS { ProtocolListsSize, [ { Ext, ListSize, list } ] }
    let inner = 4 + 2 + list.len();
    let mut out = Vec::with_capacity(4 + inner);
    out.extend_from_slice(&(inner as u32).to_le_bytes());
    out.extend_from_slice(&SEC_APPLICATION_PROTOCOL_NEGOTIATION_EXT_ALPN.to_le_bytes());
    out.extend_from_slice(&(list.len() as u16).to_le_bytes());
    out.extend_from_slice(&list);
    out
}

impl Stream {
    fn handshake(&mut self, config: &TlsConfig) -> Result<(), TlsError> {
        let alpn = if config.alpn().is_empty() {
            vec![]
        } else {
            alpn_buffer(config.alpn())
        };
        self.handshake_loop(true, &alpn)
    }

    /// Runs the `InitializeSecurityContextW` loop. `first` starts a new handshake; `false`
    /// continues one (also used for post-handshake messages that SChannel reports as
    /// `SEC_I_RENEGOTIATE`, for example TLS 1.3 session tickets and key updates).
    fn handshake_loop(&mut self, mut first: bool, alpn: &[u8]) -> Result<(), TlsError> {
        let target = self.target.clone();
        let mut asked_for_certificate = false;
        loop {
            let mut input = [
                SecBuffer::new(
                    SECBUFFER_TOKEN,
                    self.encrypted.as_mut_ptr(),
                    self.encrypted.len(),
                ),
                SecBuffer::empty(),
                SecBuffer::empty(),
            ];
            let mut alpn_copy = alpn.to_vec();
            let mut alpn_input;
            let mut input_desc = if first && !alpn.is_empty() {
                alpn_input = [SecBuffer::new(
                    SECBUFFER_APPLICATION_PROTOCOLS,
                    alpn_copy.as_mut_ptr(),
                    alpn_copy.len(),
                )];
                SecBufferDesc {
                    version: SECBUFFER_VERSION,
                    count: 1,
                    buffers: alpn_input.as_mut_ptr(),
                }
            } else {
                SecBufferDesc {
                    version: SECBUFFER_VERSION,
                    count: 3,
                    buffers: input.as_mut_ptr(),
                }
            };
            let mut output = [SecBuffer::new(SECBUFFER_TOKEN, null_mut(), 0)];
            let mut output_desc = SecBufferDesc {
                version: SECBUFFER_VERSION,
                count: 1,
                buffers: output.as_mut_ptr(),
            };
            let mut attrs = 0u32;
            let mut expiry = 0i64;
            let mut new_context = self.context;
            let status = unsafe {
                InitializeSecurityContextW(
                    &mut self.credential,
                    if first { null_mut() } else { &mut self.context },
                    target.as_ptr(),
                    ISC_FLAGS,
                    0,
                    SECURITY_NATIVE_DREP,
                    &mut input_desc,
                    0,
                    &mut new_context,
                    &mut output_desc,
                    &mut attrs,
                    &mut expiry,
                )
            };
            if status >= 0 || !first {
                self.context = new_context;
            }
            first = false;
            // Send any token SSPI produced, then release SSPI's allocation.
            if !output[0].data.is_null() {
                let token = unsafe {
                    std::slice::from_raw_parts(output[0].data.cast::<u8>(), output[0].size as usize)
                };
                let sent = (&*self.tcp).write_all(token);
                unsafe { FreeContextBuffer(output[0].data) };
                sent.map_err(|e| {
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) {
                        TlsError::Timeout
                    } else {
                        TlsError::Io(e)
                    }
                })?;
            }
            match status {
                SEC_E_OK => {
                    // Keep ciphertext that arrived after the final handshake message.
                    let extra = if input[1].kind == SECBUFFER_EXTRA {
                        input[1].size as usize
                    } else {
                        0
                    };
                    let keep = self.encrypted.len().saturating_sub(extra);
                    self.encrypted.drain(..keep);
                    return Ok(());
                }
                SEC_I_CONTINUE_NEEDED => {
                    let extra = if input[1].kind == SECBUFFER_EXTRA {
                        input[1].size as usize
                    } else {
                        0
                    };
                    let keep = self.encrypted.len().saturating_sub(extra);
                    self.encrypted.drain(..keep);
                    if extra == 0 {
                        read_some(&self.tcp, &mut self.encrypted)?;
                    }
                }
                SEC_E_INCOMPLETE_MESSAGE => {
                    read_some(&self.tcp, &mut self.encrypted)?;
                }
                // Call again with the same input: SChannel then answers without a
                // certificate. Once only, so a server cannot keep the loop spinning.
                SEC_I_INCOMPLETE_CREDENTIALS if !asked_for_certificate => {
                    asked_for_certificate = true;
                }
                other => return Err(status_error(other, "handshake")),
            }
        }
    }

    fn query_attributes(&mut self) {
        unsafe {
            QueryContextAttributesW(
                &mut self.context,
                SECPKG_ATTR_STREAM_SIZES,
                (&mut self.sizes as *mut StreamSizes).cast(),
            );
            let mut info = ConnectionInfo::default();
            if QueryContextAttributesW(
                &mut self.context,
                SECPKG_ATTR_CONNECTION_INFO,
                (&mut info as *mut ConnectionInfo).cast(),
            ) == SEC_E_OK
            {
                self.version = match info.protocol {
                    SP_PROT_TLS1_2_CLIENT => Some(TlsVersion::Tls12),
                    SP_PROT_TLS1_3_CLIENT => Some(TlsVersion::Tls13),
                    _ => None,
                };
            }
            let mut proto = ApplicationProtocol {
                status: 0,
                extension: 0,
                size: 0,
                id: [0; 255],
            };
            if QueryContextAttributesW(
                &mut self.context,
                SECPKG_ATTR_APPLICATION_PROTOCOL,
                (&mut proto as *mut ApplicationProtocol).cast(),
            ) == SEC_E_OK
                && proto.status == SEC_APPLICATION_PROTOCOL_NEGOTIATION_STATUS_SUCCESS
            {
                self.alpn = std::str::from_utf8(&proto.id[..proto.size as usize])
                    .ok()
                    .map(str::to_owned);
            }
        }
    }

    pub(super) fn arm_deadline(
        &mut self,
        deadline: Option<Instant>,
    ) -> io::Result<Option<Watchdog>> {
        deadline.map(|at| Watchdog::arm(&self.tcp, at)).transpose()
    }

    pub(super) fn alpn_protocol(&self) -> Option<&str> {
        self.alpn.as_deref()
    }

    pub(super) fn protocol_version(&self) -> Option<TlsVersion> {
        self.version
    }

    pub(super) fn set_read_timeout(&mut self, t: Option<Duration>) -> io::Result<()> {
        self.tcp.set_read_timeout(t)
    }

    pub(super) fn set_write_timeout(&mut self, t: Option<Duration>) -> io::Result<()> {
        self.tcp.set_write_timeout(t)
    }

    pub(super) fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.closed || self.poisoned {
            return Err(io::ErrorKind::NotConnected.into());
        }
        loop {
            if self.plain_pos < self.plain.len() {
                let n = out.len().min(self.plain.len() - self.plain_pos);
                out[..n].copy_from_slice(&self.plain[self.plain_pos..self.plain_pos + n]);
                self.plain_pos += n;
                return Ok(n);
            }
            if self.eof {
                return Ok(0);
            }
            if !self.encrypted.is_empty() && self.decrypt()? {
                continue;
            }
            let mut buf = [0u8; 16 * 1024];
            let n = (&*self.tcp).read(&mut buf)?;
            if n == 0 {
                // Poisoned, not `eof`: a retried read must not report a clean end.
                self.poisoned = true;
                // A close without close_notify is a possible truncation attack.
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.encrypted.extend_from_slice(&buf[..n]);
        }
    }

    /// Decrypts as much of `encrypted` as forms one record. Returns whether progress was made.
    fn decrypt(&mut self) -> io::Result<bool> {
        let mut buffers = [
            SecBuffer::new(
                SECBUFFER_DATA,
                self.encrypted.as_mut_ptr(),
                self.encrypted.len(),
            ),
            SecBuffer::empty(),
            SecBuffer::empty(),
            SecBuffer::empty(),
        ];
        let mut desc = SecBufferDesc {
            version: SECBUFFER_VERSION,
            count: 4,
            buffers: buffers.as_mut_ptr(),
        };
        let status = unsafe { DecryptMessage(&mut self.context, &mut desc, 0, null_mut()) };
        match status {
            SEC_E_OK => {
                if let Some(b) = buffers.iter().find(|b| b.kind == SECBUFFER_DATA) {
                    // SAFETY: SSPI points the data buffer into `self.encrypted`.
                    let data =
                        unsafe { std::slice::from_raw_parts(b.data.cast::<u8>(), b.size as usize) };
                    self.plain.clear();
                    self.plain_pos = 0;
                    self.plain.extend_from_slice(data);
                }
                let extra = buffers
                    .iter()
                    .find(|b| b.kind == SECBUFFER_EXTRA)
                    .map_or(0, |b| b.size as usize);
                let keep = self.encrypted.len() - extra;
                self.encrypted.drain(..keep);
                Ok(true)
            }
            SEC_E_INCOMPLETE_MESSAGE => Ok(false),
            SEC_I_CONTEXT_EXPIRED => {
                self.eof = true;
                self.encrypted.clear();
                Ok(true)
            }
            SEC_I_RENEGOTIATE => {
                // Feed the unconsumed bytes back through the handshake machinery.
                let extra = buffers
                    .iter()
                    .find(|b| b.kind == SECBUFFER_EXTRA)
                    .map_or(0, |b| b.size as usize);
                let keep = self.encrypted.len() - extra;
                self.encrypted.drain(..keep);
                self.handshake_loop(false, &[]).map_err(|e| {
                    self.poisoned = true;
                    io::Error::from(e)
                })?;
                Ok(true)
            }
            other => {
                self.poisoned = true;
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("DecryptMessage failed: status 0x{:08X}", other as u32),
                ))
            }
        }
    }

    pub(super) fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        if self.closed || self.poisoned {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let chunk = &data[..data.len().min(self.sizes.max_message as usize)];
        let (header, trailer) = (self.sizes.header as usize, self.sizes.trailer as usize);
        let mut message = vec![0u8; header + chunk.len() + trailer];
        message[header..header + chunk.len()].copy_from_slice(chunk);
        let base = message.as_mut_ptr();
        let mut buffers = [
            SecBuffer::new(SECBUFFER_STREAM_HEADER, base, header),
            // SAFETY: both offsets stay inside `message`.
            SecBuffer::new(SECBUFFER_DATA, unsafe { base.add(header) }, chunk.len()),
            SecBuffer::new(
                SECBUFFER_STREAM_TRAILER,
                unsafe { base.add(header + chunk.len()) },
                trailer,
            ),
            SecBuffer::empty(),
        ];
        let mut desc = SecBufferDesc {
            version: SECBUFFER_VERSION,
            count: 4,
            buffers: buffers.as_mut_ptr(),
        };
        let status = unsafe { EncryptMessage(&mut self.context, 0, &mut desc, 0) };
        if status != SEC_E_OK {
            self.poisoned = true;
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("EncryptMessage failed: status 0x{:08X}", status as u32),
            ));
        }
        let total = (buffers[0].size + buffers[1].size + buffers[2].size) as usize;
        if let Err(e) = (&*self.tcp).write_all(&message[..total]) {
            self.poisoned = true;
            return Err(e);
        }
        Ok(chunk.len())
    }

    pub(super) fn flush(&mut self) -> io::Result<()> {
        (&*self.tcp).flush()
    }

    pub(super) fn shutdown(&mut self) -> io::Result<()> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let mut result = Ok(());
        if !self.poisoned && self.context.lower != 0 {
            let mut token = SCHANNEL_SHUTDOWN.to_le_bytes();
            let mut control = [SecBuffer::new(
                SECBUFFER_TOKEN,
                token.as_mut_ptr(),
                token.len(),
            )];
            let mut control_desc = SecBufferDesc {
                version: SECBUFFER_VERSION,
                count: 1,
                buffers: control.as_mut_ptr(),
            };
            unsafe { ApplyControlToken(&mut self.context, &mut control_desc) };
            let mut output = [SecBuffer::new(SECBUFFER_TOKEN, null_mut(), 0)];
            let mut output_desc = SecBufferDesc {
                version: SECBUFFER_VERSION,
                count: 1,
                buffers: output.as_mut_ptr(),
            };
            let mut attrs = 0u32;
            let mut expiry = 0i64;
            let mut context = self.context;
            let status = unsafe {
                InitializeSecurityContextW(
                    &mut self.credential,
                    &mut context,
                    null(),
                    ISC_FLAGS,
                    0,
                    SECURITY_NATIVE_DREP,
                    null_mut(),
                    0,
                    &mut context,
                    &mut output_desc,
                    &mut attrs,
                    &mut expiry,
                )
            };
            if status >= 0 && !output[0].data.is_null() {
                let bytes = unsafe {
                    std::slice::from_raw_parts(output[0].data.cast::<u8>(), output[0].size as usize)
                };
                result = (&*self.tcp).write_all(bytes);
                unsafe { FreeContextBuffer(output[0].data) };
            }
        }
        let _ = self.tcp.shutdown(std::net::Shutdown::Write);
        result
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.shutdown();
        unsafe {
            if self.context.lower != 0 || self.context.upper != 0 {
                DeleteSecurityContext(&mut self.context);
            }
            FreeCredentialsHandle(&mut self.credential);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_abrupt_close_never_turns_into_a_clean_end() -> io::Result<()> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let tcp = Arc::new(TcpStream::connect(listener.local_addr()?)?);
        drop(listener.accept()?);
        let mut stream = Stream {
            tcp,
            credential: SecHandle::default(),
            context: SecHandle::default(),
            sizes: StreamSizes::default(),
            encrypted: vec![],
            plain: vec![],
            plain_pos: 0,
            eof: false,
            closed: false,
            poisoned: false,
            alpn: None,
            version: None,
            target: wide("localhost"),
        };
        let mut buf = [0u8; 4];
        assert_eq!(
            stream.read(&mut buf).map_err(|e| e.kind()),
            Err(io::ErrorKind::UnexpectedEof)
        );
        assert!(stream.read(&mut buf).is_err());
        Ok(())
    }
}
