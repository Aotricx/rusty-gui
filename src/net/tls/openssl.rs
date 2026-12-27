//! Linux and other Unix backend: the system OpenSSL loaded with `dlopen`.
//!
//! Nothing is linked at build time. The first connection looks for
//! `libssl.so.3`, `libssl.so.4`, `libssl.so` and `libssl.so.1.1` (OpenSSL 1.1 and
//! later share the used ABI) and resolves the functions declared in [`Api`]. A
//! missing library or symbol is reported as [`TlsError::Unavailable`].
//!
//! Verification: `SSL_VERIFY_PEER` with the library's default verify paths, plus
//! `SSL_set1_host` (DNS names) or `X509_VERIFY_PARAM_set1_ip_asc` (IP literals)
//! so the certificate must match the requested host.
use super::{TlsConfig, TlsError, TlsVersion, validate_host};
use crate::net::Watchdog;
use std::ffi::{CStr, CString, c_char, c_int, c_long, c_uchar, c_uint, c_ulong, c_void};
use std::io;
use std::net::{IpAddr, TcpStream};
use std::os::fd::AsRawFd;
use std::ptr::{null, null_mut};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const RTLD_NOW: c_int = 2;
const SSL_VERIFY_PEER: c_int = 1;
const SSL_CTRL_SET_TLSEXT_HOSTNAME: c_int = 55;
const SSL_CTRL_SET_MIN_PROTO_VERSION: c_int = 123;
const TLSEXT_NAMETYPE_HOST_NAME: c_long = 0;
const SSL_ERROR_SSL: c_int = 1;
const SSL_ERROR_WANT_READ: c_int = 2;
const SSL_ERROR_WANT_WRITE: c_int = 3;
const SSL_ERROR_SYSCALL: c_int = 5;
const SSL_ERROR_ZERO_RETURN: c_int = 6;
const TLS1_2_VERSION: c_long = 0x0303;
const TLS1_3_VERSION: c_long = 0x0304;
/// OpenSSL leaves its memory to the system when the program ends.
const OPENSSL_INIT_NO_ATEXIT: u64 = 0x0008_0000;
const LIBRARIES: [&str; 4] = ["libssl.so.3", "libssl.so.4", "libssl.so", "libssl.so.1.1"];

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
}

macro_rules! api {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Api {
            $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }
        impl Api {
            fn load(handle: *mut c_void) -> Result<Self, String> {
                Ok(Self { $($name: {
                    let sym = unsafe {
                        dlsym(handle, concat!(stringify!($name), "\0").as_ptr().cast())
                    };
                    if sym.is_null() {
                        return Err(format!("missing OpenSSL function {}", stringify!($name)));
                    }
                    // SAFETY: the symbol has the C signature declared above.
                    unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(sym) }
                },)* })
            }
        }
    };
}

api! {
    OPENSSL_init_crypto: fn(u64, *const c_void) -> c_int;
    TLS_client_method: fn() -> *const c_void;
    SSL_CTX_new: fn(*const c_void) -> *mut c_void;
    SSL_CTX_free: fn(*mut c_void);
    SSL_CTX_ctrl: fn(*mut c_void, c_int, c_long, *mut c_void) -> c_long;
    SSL_CTX_set_verify: fn(*mut c_void, c_int, *const c_void);
    SSL_CTX_set_default_verify_paths: fn(*mut c_void) -> c_int;
    SSL_CTX_get_cert_store: fn(*mut c_void) -> *mut c_void;
    X509_STORE_add_cert: fn(*mut c_void, *mut c_void) -> c_int;
    d2i_X509: fn(*mut *mut c_void, *mut *const c_uchar, c_long) -> *mut c_void;
    X509_free: fn(*mut c_void);
    SSL_new: fn(*mut c_void) -> *mut c_void;
    SSL_free: fn(*mut c_void);
    SSL_set_fd: fn(*mut c_void, c_int) -> c_int;
    SSL_ctrl: fn(*mut c_void, c_int, c_long, *mut c_void) -> c_long;
    SSL_set1_host: fn(*mut c_void, *const c_char) -> c_int;
    SSL_get0_param: fn(*mut c_void) -> *mut c_void;
    X509_VERIFY_PARAM_set1_ip_asc: fn(*mut c_void, *const c_char) -> c_int;
    SSL_set_alpn_protos: fn(*mut c_void, *const c_uchar, c_uint) -> c_int;
    SSL_get0_alpn_selected: fn(*const c_void, *mut *const c_uchar, *mut c_uint);
    SSL_connect: fn(*mut c_void) -> c_int;
    SSL_read: fn(*mut c_void, *mut c_void, c_int) -> c_int;
    SSL_write: fn(*mut c_void, *const c_void, c_int) -> c_int;
    SSL_shutdown: fn(*mut c_void) -> c_int;
    SSL_get_error: fn(*const c_void, c_int) -> c_int;
    SSL_get_verify_result: fn(*const c_void) -> c_long;
    SSL_version: fn(*const c_void) -> c_int;
    X509_verify_cert_error_string: fn(c_long) -> *const c_char;
    ERR_get_error: fn() -> c_ulong;
    ERR_error_string_n: fn(c_ulong, *mut c_char, usize);
    ERR_clear_error: fn();
}

fn api() -> Result<&'static Api, TlsError> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| {
        let mut last = String::new();
        for name in LIBRARIES {
            let Ok(c) = CString::new(name) else { continue };
            let handle = unsafe { dlopen(c.as_ptr(), RTLD_NOW) };
            if handle.is_null() {
                let e = unsafe { dlerror() };
                if !e.is_null() {
                    last = unsafe { CStr::from_ptr(e) }.to_string_lossy().into_owned();
                }
                continue;
            }
            let api = Api::load(handle).map_err(|e| format!("{name}: {e}"))?;
            // By default OpenSSL cleans itself up when the program ends, while another thread may
            // still use it, and the program crashed. Only the first call decides that. A version
            // that does not know the choice goes on as before.
            unsafe { (api.OPENSSL_init_crypto)(OPENSSL_INIT_NO_ATEXIT, null()) };
            return Ok(api);
        }
        Err(format!(
            "no system OpenSSL found (tried {}): install libssl. {last}",
            LIBRARIES.join(", ")
        ))
    })
    .as_ref()
    .map_err(|e| TlsError::Unavailable(e.clone()))
}

// SAFETY: function pointers are plain addresses; OpenSSL 1.1+ is thread safe.
unsafe impl Sync for Api {}
unsafe impl Send for Api {}

fn last_error(api: &Api) -> String {
    let mut parts = vec![];
    loop {
        let code = unsafe { (api.ERR_get_error)() };
        if code == 0 {
            break;
        }
        let mut buf = [0 as c_char; 256];
        unsafe { (api.ERR_error_string_n)(code, buf.as_mut_ptr(), buf.len()) };
        parts.push(
            unsafe { CStr::from_ptr(buf.as_ptr()) }
                .to_string_lossy()
                .into_owned(),
        );
        if parts.len() >= 4 {
            break;
        }
    }
    if parts.is_empty() {
        "unknown OpenSSL error".into()
    } else {
        parts.join("; ")
    }
}

pub(super) struct Stream {
    api: &'static Api,
    ctx: *mut c_void,
    ssl: *mut c_void,
    tcp: Arc<TcpStream>,
    closed: bool,
}

// SAFETY: the raw handles are owned exclusively by the stream and OpenSSL objects may
// move between threads when used by one thread at a time (`&mut self`).
unsafe impl Send for Stream {}

struct Guard<'a> {
    api: &'a Api,
    ctx: *mut c_void,
    ssl: *mut c_void,
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        unsafe {
            if !self.ssl.is_null() {
                (self.api.SSL_free)(self.ssl);
            }
            if !self.ctx.is_null() {
                (self.api.SSL_CTX_free)(self.ctx);
            }
        }
    }
}

pub(super) fn connect(host: &str, port: u16, config: &TlsConfig) -> Result<Stream, TlsError> {
    validate_host(host)?;
    let deadline = Instant::now().checked_add(config.connect_timeout());
    let tcp =
        crate::ipc::dial_tcp((host, port), config.connect_timeout()).map_err(|e| match e {
            crate::ipc::IpcError::Io(e) => TlsError::Io(e),
            _ => TlsError::InvalidInput("cannot resolve host"),
        })?;
    handshake_until(tcp, host, config, deadline)
}

/// Runs the handshake over an already connected socket (`SSL_set_fd` on its descriptor).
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
    let api = api()?;
    tcp.set_read_timeout(Some(config.connect_timeout()))?;
    tcp.set_write_timeout(Some(config.connect_timeout()))?;
    let _ = tcp.set_nodelay(true);
    let tcp = Arc::new(tcp);
    let c_host = CString::new(host).map_err(|_| TlsError::InvalidInput("invalid host name"))?;
    let mut guard = Guard {
        api,
        ctx: null_mut(),
        ssl: null_mut(),
    };
    unsafe {
        (api.ERR_clear_error)();
        guard.ctx = (api.SSL_CTX_new)((api.TLS_client_method)());
        if guard.ctx.is_null() {
            return Err(TlsError::Handshake(last_error(api)));
        }
        let min = match config.min_version() {
            TlsVersion::Tls12 => TLS1_2_VERSION,
            TlsVersion::Tls13 => TLS1_3_VERSION,
        };
        if (api.SSL_CTX_ctrl)(guard.ctx, SSL_CTRL_SET_MIN_PROTO_VERSION, min, null_mut()) != 1 {
            return Err(TlsError::Handshake(last_error(api)));
        }
        (api.SSL_CTX_set_verify)(guard.ctx, SSL_VERIFY_PEER, null());
        if (api.SSL_CTX_set_default_verify_paths)(guard.ctx) != 1 {
            return Err(TlsError::Unavailable(format!(
                "cannot load the system trust store: {}",
                last_error(api)
            )));
        }
        let store = (api.SSL_CTX_get_cert_store)(guard.ctx);
        for der in config.root_ders() {
            let mut p = der.as_ptr();
            let cert = (api.d2i_X509)(null_mut(), &mut p, der.len() as c_long);
            if cert.is_null() {
                return Err(TlsError::InvalidInput("invalid root certificate"));
            }
            let added = (api.X509_STORE_add_cert)(store, cert);
            (api.X509_free)(cert);
            if added != 1 {
                // A duplicate of an already trusted root is fine.
                (api.ERR_clear_error)();
            }
        }
        guard.ssl = (api.SSL_new)(guard.ctx);
        if guard.ssl.is_null() {
            return Err(TlsError::Handshake(last_error(api)));
        }
        if (api.SSL_set_fd)(guard.ssl, tcp.as_raw_fd()) != 1 {
            return Err(TlsError::Handshake(last_error(api)));
        }
        if host.parse::<IpAddr>().is_ok() {
            if (api.X509_VERIFY_PARAM_set1_ip_asc)((api.SSL_get0_param)(guard.ssl), c_host.as_ptr())
                != 1
            {
                return Err(TlsError::InvalidInput("invalid IP address"));
            }
        } else {
            (api.SSL_ctrl)(
                guard.ssl,
                SSL_CTRL_SET_TLSEXT_HOSTNAME,
                TLSEXT_NAMETYPE_HOST_NAME,
                c_host.as_ptr() as *mut c_void,
            );
            if (api.SSL_set1_host)(guard.ssl, c_host.as_ptr()) != 1 {
                return Err(TlsError::InvalidInput("invalid host name"));
            }
        }
        if !config.alpn().is_empty() {
            let mut wire = vec![];
            for p in config.alpn() {
                if p.is_empty() || p.len() > 255 {
                    return Err(TlsError::InvalidInput("invalid ALPN protocol"));
                }
                wire.push(p.len() as u8);
                wire.extend_from_slice(p.as_bytes());
            }
            // Returns 0 on success, unlike most OpenSSL calls.
            if (api.SSL_set_alpn_protos)(guard.ssl, wire.as_ptr(), wire.len() as c_uint) != 0 {
                return Err(TlsError::Handshake(last_error(api)));
            }
        }
        let watchdog = match deadline {
            Some(at) => Some(Watchdog::arm(&tcp, at)?),
            None => None,
        };
        let failed = loop {
            let rc = (api.SSL_connect)(guard.ssl);
            if rc == 1 {
                break None;
            }
            // A signal is not a failure: carry on while there is time.
            if interrupted(api, guard.ssl, rc) && deadline.is_none_or(|at| Instant::now() < at) {
                continue;
            }
            break Some(handshake_error(api, guard.ssl, rc));
        };
        if watchdog.is_some_and(Watchdog::disarm) {
            return Err(TlsError::Timeout);
        }
        if let Some(error) = failed {
            return Err(error);
        }
    }
    tcp.set_read_timeout(Some(config.io_timeout()))?;
    tcp.set_write_timeout(Some(config.io_timeout()))?;
    let (ctx, ssl) = (guard.ctx, guard.ssl);
    std::mem::forget(guard);
    Ok(Stream {
        api,
        ctx,
        ssl,
        tcp,
        closed: false,
    })
}

/// Whether the failed call was cut short by a signal (`EINTR`). Call it before anything
/// else can change `errno`.
fn interrupted(api: &Api, ssl: *mut c_void, rc: c_int) -> bool {
    let os = io::Error::last_os_error();
    let kind = unsafe { (api.SSL_get_error)(ssl, rc) };
    is_eintr(kind, os.kind())
}

fn is_eintr(ssl_error: c_int, os: io::ErrorKind) -> bool {
    matches!(
        ssl_error,
        SSL_ERROR_WANT_READ | SSL_ERROR_WANT_WRITE | SSL_ERROR_SYSCALL
    ) && os == io::ErrorKind::Interrupted
}

/// The kind a would-block style `errno` is reported as; `None` for other failures.
fn retry_kind(os: io::ErrorKind) -> Option<io::ErrorKind> {
    match os {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => Some(io::ErrorKind::TimedOut),
        io::ErrorKind::Interrupted => Some(io::ErrorKind::Interrupted),
        _ => None,
    }
}

unsafe fn handshake_error(api: &Api, ssl: *mut c_void, rc: c_int) -> TlsError {
    let kind = unsafe { (api.SSL_get_error)(ssl, rc) };
    let os = io::Error::last_os_error();
    let verify = unsafe { (api.SSL_get_verify_result)(ssl) };
    if verify != 0 {
        let msg = unsafe { CStr::from_ptr((api.X509_verify_cert_error_string)(verify)) }
            .to_string_lossy()
            .into_owned();
        unsafe { (api.ERR_clear_error)() };
        return TlsError::Certificate(msg);
    }
    match kind {
        SSL_ERROR_WANT_READ | SSL_ERROR_WANT_WRITE | SSL_ERROR_SYSCALL
            if matches!(
                os.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            TlsError::Timeout
        }
        SSL_ERROR_SYSCALL if rc == 0 || os.raw_os_error() == Some(0) => {
            TlsError::Handshake("connection closed during handshake".into())
        }
        SSL_ERROR_SYSCALL => TlsError::Io(os),
        _ => TlsError::Handshake(last_error(api)),
    }
}

impl Stream {
    pub(super) fn arm_deadline(
        &mut self,
        deadline: Option<Instant>,
    ) -> io::Result<Option<Watchdog>> {
        deadline.map(|at| Watchdog::arm(&self.tcp, at)).transpose()
    }

    pub(super) fn alpn_protocol(&self) -> Option<&str> {
        let mut data: *const c_uchar = null();
        let mut len: c_uint = 0;
        unsafe { (self.api.SSL_get0_alpn_selected)(self.ssl, &mut data, &mut len) };
        if data.is_null() || len == 0 {
            return None;
        }
        // SAFETY: OpenSSL returns a buffer valid for the lifetime of the session.
        let bytes = unsafe { std::slice::from_raw_parts(data, len as usize) };
        std::str::from_utf8(bytes).ok()
    }

    pub(super) fn protocol_version(&self) -> Option<TlsVersion> {
        match unsafe { (self.api.SSL_version)(self.ssl) } {
            0x0303 => Some(TlsVersion::Tls12),
            0x0304 => Some(TlsVersion::Tls13),
            _ => None,
        }
    }

    pub(super) fn set_read_timeout(&mut self, t: Option<Duration>) -> io::Result<()> {
        self.tcp.set_read_timeout(t)
    }

    pub(super) fn set_write_timeout(&mut self, t: Option<Duration>) -> io::Result<()> {
        self.tcp.set_write_timeout(t)
    }

    pub(super) fn shutdown(&mut self) -> io::Result<()> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        unsafe {
            (self.api.ERR_clear_error)();
            let rc = (self.api.SSL_shutdown)(self.ssl);
            // 0 means our close_notify is sent and the peer's is pending; do not wait for it.
            if rc < 0 {
                let kind = (self.api.SSL_get_error)(self.ssl, rc);
                (self.api.ERR_clear_error)();
                if kind == SSL_ERROR_SYSCALL || kind == SSL_ERROR_SSL {
                    let _ = self.tcp.shutdown(std::net::Shutdown::Both);
                    return Err(io::Error::from(io::ErrorKind::BrokenPipe));
                }
            }
        }
        let _ = self.tcp.shutdown(std::net::Shutdown::Write);
        Ok(())
    }

    fn fail(&self, rc: c_int) -> io::Error {
        let os = io::Error::last_os_error();
        let kind = unsafe { (self.api.SSL_get_error)(self.ssl, rc) };
        match kind {
            SSL_ERROR_WANT_READ | SSL_ERROR_WANT_WRITE | SSL_ERROR_SYSCALL
                if retry_kind(os.kind()).is_some() =>
            {
                unsafe { (self.api.ERR_clear_error)() };
                io::Error::from(retry_kind(os.kind()).unwrap_or(io::ErrorKind::TimedOut))
            }
            SSL_ERROR_SYSCALL if os.raw_os_error().unwrap_or(0) != 0 => {
                unsafe { (self.api.ERR_clear_error)() };
                os
            }
            SSL_ERROR_SYSCALL => io::Error::from(io::ErrorKind::UnexpectedEof),
            SSL_ERROR_SSL => {
                let msg = last_error(self.api);
                if msg.contains("unexpected eof") {
                    io::Error::new(io::ErrorKind::UnexpectedEof, msg)
                } else {
                    io::Error::new(io::ErrorKind::InvalidData, msg)
                }
            }
            _ => io::Error::other(last_error(self.api)),
        }
    }

    pub(super) fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.closed {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let len = buf.len().min(c_int::MAX as usize) as c_int;
        let timeout = self.tcp.read_timeout().ok().flatten();
        let deadline = timeout.and_then(|t| Instant::now().checked_add(t));
        loop {
            unsafe { (self.api.ERR_clear_error)() };
            let rc = unsafe { (self.api.SSL_read)(self.ssl, buf.as_mut_ptr().cast(), len) };
            if rc > 0 {
                return Ok(rc as usize);
            }
            if unsafe { (self.api.SSL_get_error)(self.ssl, rc) } == SSL_ERROR_ZERO_RETURN {
                return Ok(0);
            }
            let error = self.fail(rc);
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
            if deadline.is_some_and(|at| Instant::now() >= at) {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
    }

    pub(super) fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.closed {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let len = buf.len().min(c_int::MAX as usize) as c_int;
        let timeout = self.tcp.write_timeout().ok().flatten();
        let deadline = timeout.and_then(|t| Instant::now().checked_add(t));
        loop {
            unsafe { (self.api.ERR_clear_error)() };
            let rc = unsafe { (self.api.SSL_write)(self.ssl, buf.as_ptr().cast(), len) };
            if rc > 0 {
                return Ok(rc as usize);
            }
            let error = self.fail(rc);
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
            // The retry passes the same buffer, as OpenSSL requires.
            if deadline.is_some_and(|at| Instant::now() >= at) {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
    }

    pub(super) fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.shutdown();
        unsafe {
            (self.api.SSL_free)(self.ssl);
            (self.api.SSL_CTX_free)(self.ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_is_retried_and_only_real_timeouts_time_out() {
        use io::ErrorKind::{ConnectionReset, Interrupted, TimedOut, WouldBlock};
        assert_eq!(retry_kind(Interrupted), Some(Interrupted));
        assert_eq!(retry_kind(WouldBlock), Some(TimedOut));
        assert_eq!(retry_kind(TimedOut), Some(TimedOut));
        assert_eq!(retry_kind(ConnectionReset), None);
        assert!(is_eintr(SSL_ERROR_SYSCALL, Interrupted));
        assert!(is_eintr(SSL_ERROR_WANT_READ, Interrupted));
        assert!(!is_eintr(SSL_ERROR_SSL, Interrupted));
        assert!(!is_eintr(SSL_ERROR_SYSCALL, WouldBlock));
    }
}
