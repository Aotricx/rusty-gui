//! macOS backend: Network.framework (`nw_connection` over `nw_parameters_create_secure_tcp`).
//!
//! Network.framework is the non-deprecated TLS entry point (TLS 1.3 capable). Its C API
//! takes Objective-C blocks, so this file builds the minimal block ABI by hand: a
//! plain-memory block (`_NSConcreteStackBlock`, no copy/dispose helpers) whose single
//! captured value is a pointer to the connection's shared state. The runtime copies such
//! a block with `memmove`, which is all these blocks need.
//!
//! [`super::upgrade`] (STARTTLS) cannot hand an existing descriptor to Network.framework,
//! and SecureTransport (the only API that takes caller I/O callbacks) is deprecated and
//! stops at TLS 1.2. Instead the socket is relayed through a one-shot loopback listener
//! (see [`handshake`]) and Network.framework runs the full handshake, TLS 1.3 included,
//! against the real server name. The relay carries ciphertext only.
//!
//! The asynchronous API is wrapped in a blocking one: callbacks run on a private serial
//! dispatch queue and publish results into a mutex/condvar pair that the calling thread
//! waits on, with the configured timeouts.
//!
//! Verification is the system default (trust store, revocation policy and the host name
//! of the endpoint). When [`super::TlsConfig::with_root_pem`] roots are present a verify
//! block re-evaluates the trust object with those extra anchors and an explicit SSL
//! policy for the requested host, so the name must still match.
use super::{TlsConfig, TlsError, TlsVersion};
use crate::net::Watchdog;
use std::ffi::{CStr, CString, c_char, c_int, c_long, c_ulong, c_void};
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

type Obj = *mut c_void;

const STATE_WAITING: i32 = 1;
const STATE_READY: i32 = 3;
const STATE_FAILED: i32 = 4;
const STATE_CANCELLED: i32 = 5;
const TLS_V12: u16 = 0x0303;
const TLS_V13: u16 = 0x0304;
const DOMAIN_POSIX: i32 = 1;
const DOMAIN_DNS: i32 = 2;
const DOMAIN_TLS: i32 = 3;
const MAX_SEND: usize = 1 << 20;

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    static _nw_content_context_default_message: Obj;
    static _nw_content_context_final_send: Obj;
    fn nw_endpoint_create_host(host: *const c_char, port: *const c_char) -> Obj;
    fn nw_tcp_options_set_no_delay(options: Obj, no_delay: bool);
    fn nw_parameters_create_secure_tcp(tls: *const Block, tcp: *const Block) -> Obj;
    fn nw_tls_copy_sec_protocol_options(options: Obj) -> Obj;
    fn nw_connection_create(endpoint: Obj, params: Obj) -> Obj;
    fn nw_connection_set_queue(conn: Obj, queue: Obj);
    fn nw_connection_set_state_changed_handler(conn: Obj, handler: *const Block);
    fn nw_connection_start(conn: Obj);
    fn nw_connection_cancel(conn: Obj);
    fn nw_connection_send(conn: Obj, data: Obj, ctx: Obj, complete: bool, done: *const Block);
    fn nw_connection_receive(conn: Obj, min: u32, max: u32, done: *const Block);
    fn nw_connection_copy_protocol_metadata(conn: Obj, definition: Obj) -> Obj;
    fn nw_protocol_copy_tls_definition() -> Obj;
    fn nw_tls_copy_sec_protocol_metadata(meta: Obj) -> Obj;
    fn nw_error_get_error_domain(err: Obj) -> i32;
    fn nw_error_get_error_code(err: Obj) -> i32;
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn sec_protocol_options_add_tls_application_protocol(options: Obj, protocol: *const c_char);
    fn sec_protocol_options_set_min_tls_protocol_version(options: Obj, version: u16);
    fn sec_protocol_options_set_tls_server_name(options: Obj, name: *const c_char);
    fn sec_protocol_options_set_verify_block(options: Obj, verify: *const Block, queue: Obj);
    fn sec_protocol_metadata_get_negotiated_protocol(meta: Obj) -> *const c_char;
    fn sec_protocol_metadata_get_negotiated_tls_protocol_version(meta: Obj) -> u16;
    fn sec_trust_copy_ref(trust: Obj) -> Obj;
    fn SecPolicyCreateSSL(server: bool, hostname: Obj) -> Obj;
    fn SecTrustSetPolicies(trust: Obj, policies: Obj) -> i32;
    fn SecTrustSetAnchorCertificates(trust: Obj, anchors: Obj) -> i32;
    fn SecTrustSetAnchorCertificatesOnly(trust: Obj, only: bool) -> i32;
    fn SecTrustEvaluateWithError(trust: Obj, error: *mut Obj) -> bool;
    fn SecCertificateCreateWithData(alloc: Obj, data: Obj) -> Obj;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeArrayCallBacks: [u8; 0];
    fn CFRelease(obj: Obj);
    fn CFStringCreateWithCString(alloc: Obj, s: *const c_char, encoding: u32) -> Obj;
    fn CFDataCreate(alloc: Obj, bytes: *const u8, len: c_long) -> Obj;
    fn CFArrayCreate(alloc: Obj, values: *const Obj, count: c_long, callbacks: *const u8) -> Obj;
}

unsafe extern "C" {
    fn dispatch_queue_create(label: *const c_char, attr: Obj) -> Obj;
    fn dispatch_data_create(buf: *const u8, len: usize, queue: Obj, destructor: Obj) -> Obj;
    fn dispatch_data_create_map(data: Obj, buf: *mut *const u8, len: *mut usize) -> Obj;
    fn os_release(obj: Obj);
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn free(memory: *mut c_void);
    static _NSConcreteStackBlock: [*const c_void; 0];
}

#[repr(C)]
struct Descriptor {
    reserved: c_ulong,
    size: c_ulong,
}

static DESCRIPTOR: Descriptor = Descriptor {
    reserved: 0,
    size: size_of::<Block>() as c_ulong,
};

/// An Objective-C block literal capturing one pointer.
#[repr(C)]
struct Block {
    isa: *const c_void,
    flags: c_int,
    reserved: c_int,
    invoke: *const c_void,
    descriptor: *const Descriptor,
    shared: *const c_void,
}

/// The shared state captured by a block.
///
/// # Safety
/// `b` must be a block made by [`block`] whose state is still alive.
unsafe fn captured<'a>(b: *const Block) -> &'a Shared {
    unsafe { &*(*b).shared.cast::<Shared>() }
}

fn block(invoke: *const c_void, shared: *const Shared) -> Block {
    Block {
        isa: std::ptr::addr_of!(_NSConcreteStackBlock).cast(),
        flags: 0,
        reserved: 0,
        invoke,
        descriptor: &DESCRIPTOR,
        shared: shared.cast(),
    }
}

enum Incoming {
    Data(Vec<u8>),
    Eof,
    Error(i32, i32),
}

#[derive(Default)]
struct Inner {
    state: i32,
    error: Option<(i32, i32)>,
    incoming: Option<Incoming>,
    recv_pending: bool,
    send_done: Option<Option<(i32, i32)>>,
    verify_failure: Option<String>,
}

struct Shared {
    inner: Mutex<Inner>,
    cv: Condvar,
    host: String,
    /// The endpoint is a loopback relay, so the name must be set and checked explicitly.
    relayed: bool,
    alpn: Vec<String>,
    min_version: u16,
    roots: Vec<Vec<u8>>,
    /// Serial dispatch queue (an `Obj` stored as an integer so the state is `Send + Sync`).
    queue: usize,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }
}

fn error_pair(error: Obj) -> Option<(i32, i32)> {
    if error.is_null() {
        return None;
    }
    Some(unsafe {
        (
            nw_error_get_error_domain(error),
            nw_error_get_error_code(error),
        )
    })
}

unsafe extern "C" fn on_state(b: *const Block, state: i32, error: Obj) {
    let shared = unsafe { captured(b) };
    let mut inner = shared.lock();
    inner.state = state;
    if let Some(e) = error_pair(error) {
        inner.error = Some(e);
    }
    shared.cv.notify_all();
}

unsafe extern "C" fn on_send(b: *const Block, error: Obj) {
    let shared = unsafe { captured(b) };
    let mut inner = shared.lock();
    inner.send_done = Some(error_pair(error));
    shared.cv.notify_all();
}

unsafe extern "C" fn on_receive(b: *const Block, data: Obj, _ctx: Obj, complete: bool, error: Obj) {
    let shared = unsafe { captured(b) };
    let mut bytes = vec![];
    if !data.is_null() {
        let mut ptr: *const u8 = null();
        let mut len = 0usize;
        let mapped = unsafe { dispatch_data_create_map(data, &mut ptr, &mut len) };
        if !ptr.is_null() && len > 0 {
            bytes.extend_from_slice(unsafe { std::slice::from_raw_parts(ptr, len) });
        }
        if !mapped.is_null() {
            unsafe { os_release(mapped) };
        }
    }
    let mut inner = shared.lock();
    inner.recv_pending = false;
    inner.incoming = Some(if !bytes.is_empty() {
        Incoming::Data(bytes)
    } else if let Some((d, c)) = error_pair(error) {
        Incoming::Error(d, c)
    } else if complete {
        Incoming::Eof
    } else {
        // Nothing yet and not complete: treat as an empty read to be retried.
        Incoming::Data(bytes)
    });
    shared.cv.notify_all();
}

unsafe extern "C" fn configure_tls(b: *const Block, options: Obj) {
    let shared = unsafe { captured(b) };
    let sec = unsafe { nw_tls_copy_sec_protocol_options(options) };
    if sec.is_null() {
        return;
    }
    unsafe {
        sec_protocol_options_set_min_tls_protocol_version(sec, shared.min_version);
        if shared.relayed && shared.host.parse::<std::net::IpAddr>().is_err() {
            if let Ok(name) = CString::new(shared.host.as_str()) {
                sec_protocol_options_set_tls_server_name(sec, name.as_ptr());
            }
        }
        if shared.relayed || !shared.roots.is_empty() {
            // Same shared context pointer as this block: it outlives the connection.
            let verify_block = block(verify as *const c_void, (*b).shared.cast());
            sec_protocol_options_set_verify_block(sec, &verify_block, shared.queue as Obj);
        }
        for proto in &shared.alpn {
            if let Ok(c) = CString::new(proto.as_str()) {
                sec_protocol_options_add_tls_application_protocol(sec, c.as_ptr());
            }
        }
    }
    unsafe { os_release(sec) };
}

unsafe extern "C" fn configure_tcp(_: *const Block, options: Obj) {
    // Keystrokes are tiny writes: Nagle would hold each one for the peer's delayed ACK.
    unsafe { nw_tcp_options_set_no_delay(options, true) };
}

unsafe extern "C" fn verify(b: *const Block, _meta: Obj, trust: Obj, complete: Obj) {
    let shared = unsafe { captured(b) };
    let ok = unsafe { evaluate_trust(shared, trust) };
    // The completion block's invoke pointer is its third pointer-sized word.
    let invoke = unsafe { *(complete as *const *const c_void).add(2) };
    let call: unsafe extern "C" fn(Obj, bool) = unsafe { std::mem::transmute(invoke) };
    unsafe { call(complete, ok) };
}

unsafe fn evaluate_trust(shared: &Shared, trust: Obj) -> bool {
    const UTF8: u32 = 0x0800_0100;
    let t = unsafe { sec_trust_copy_ref(trust) };
    if t.is_null() {
        return false;
    }
    let mut certs: Vec<Obj> = vec![];
    for der in &shared.roots {
        let data = unsafe { CFDataCreate(null_mut(), der.as_ptr(), der.len() as c_long) };
        if data.is_null() {
            continue;
        }
        let cert = unsafe { SecCertificateCreateWithData(null_mut(), data) };
        unsafe { CFRelease(data) };
        if !cert.is_null() {
            certs.push(cert);
        }
    }
    let mut ok = false;
    unsafe {
        let anchors = CFArrayCreate(
            null_mut(),
            certs.as_ptr(),
            certs.len() as c_long,
            kCFTypeArrayCallBacks.as_ptr(),
        );
        let host = CString::new(shared.host.as_str()).unwrap_or_default();
        let name = CFStringCreateWithCString(null_mut(), host.as_ptr(), UTF8);
        let policy = SecPolicyCreateSSL(true, name);
        if !anchors.is_null() && !name.is_null() && !policy.is_null() {
            SecTrustSetAnchorCertificates(t, anchors);
            SecTrustSetAnchorCertificatesOnly(t, false);
            SecTrustSetPolicies(t, policy);
            let mut err: Obj = null_mut();
            ok = SecTrustEvaluateWithError(t, &mut err);
            if !err.is_null() {
                CFRelease(err);
            }
        }
        for obj in [policy, name, anchors, t] {
            if !obj.is_null() {
                CFRelease(obj);
            }
        }
        for c in certs {
            CFRelease(c);
        }
    }
    if !ok {
        shared.lock().verify_failure =
            Some("the server certificate is not trusted for this host name".into());
    }
    ok
}

pub(super) struct Stream {
    shared: Arc<Shared>,
    /// The reference count handed to block contexts; reclaimed after cancellation.
    leaked: *const Shared,
    conn: Obj,
    endpoint: Obj,
    params: Obj,
    queue: Obj,
    pending: Vec<u8>,
    pos: usize,
    eof: bool,
    poisoned: bool,
    closed: bool,
    read_timeout: Option<Duration>,
    write_timeout: Option<Duration>,
    /// Total bound on top of the per-operation timeouts.
    deadline: Option<Instant>,
    alpn: Option<String>,
    version: Option<TlsVersion>,
}

// SAFETY: the Network.framework objects are thread safe reference-counted handles and all
// mutation of this struct goes through `&mut self`.
unsafe impl Send for Stream {}

fn classify(shared: &Shared, domain: i32, code: i32) -> TlsError {
    if let Some(msg) = shared.lock().verify_failure.clone() {
        return TlsError::Certificate(msg);
    }
    match domain {
        DOMAIN_TLS => {
            let cert = matches!(
                code,
                -9807 | -9808 | -9812 | -9813 | -9814 | -9815 | -9829..=-9825 | -9843
            );
            if cert {
                TlsError::Certificate(format!("certificate rejected (TLS status {code})"))
            } else {
                TlsError::Handshake(format!("TLS status {code}"))
            }
        }
        DOMAIN_POSIX if code == 60 => TlsError::Timeout,
        DOMAIN_POSIX => TlsError::Io(io::Error::from_raw_os_error(code)),
        DOMAIN_DNS => TlsError::Io(io::Error::new(
            io::ErrorKind::NotFound,
            format!("cannot resolve host (DNS status {code})"),
        )),
        _ => TlsError::Handshake(format!("connection error {domain}/{code}")),
    }
}

pub(super) fn connect(host: &str, port: u16, config: &TlsConfig) -> Result<Stream, TlsError> {
    start(host, port, host, false, config)
}

/// Upgrades an existing socket. Network.framework only dials endpoints, so the socket's
/// bytes are carried through a private loopback relay: the framework connects to a
/// one-shot listener on `127.0.0.1`, and two threads copy bytes between that connection
/// and `tcp`. TLS runs inside Network.framework and ends at the real server, so the
/// relay only ever sees ciphertext. The server name for SNI and for certificate
/// validation is `host`, not the loopback endpoint.
pub(super) fn handshake(
    tcp: TcpStream,
    host: &str,
    config: &TlsConfig,
) -> Result<Stream, TlsError> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    tcp.set_read_timeout(None)?;
    tcp.set_write_timeout(None)?;
    let _ = tcp.set_nodelay(true);
    let accept_timeout = config.connect_timeout();
    std::thread::spawn(move || relay(listener, tcp, accept_timeout));
    start("127.0.0.1", port, host, true, config)
}

/// Accepts Network.framework's one loopback connection and pumps bytes both ways until
/// either side closes. Dropping the TLS stream cancels the connection, which ends both
/// directions.
fn relay(listener: TcpListener, tcp: TcpStream, timeout: Duration) {
    if listener.set_nonblocking(true).is_err() {
        return;
    }
    let deadline = Instant::now() + timeout;
    let local = loop {
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(_) => return,
        }
    };
    drop(listener);
    if local.set_nonblocking(false).is_err() {
        return;
    }
    let (Ok(tcp_in), Ok(local_in)) = (tcp.try_clone(), local.try_clone()) else {
        return;
    };
    let up = std::thread::spawn(move || pump(local_in, tcp_in));
    pump(tcp, local);
    let _ = up.join();
}

fn pump(mut from: TcpStream, mut to: TcpStream) {
    let mut buf = [0u8; 16 * 1024];
    loop {
        match from.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if to.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
        }
    }
    let _ = to.shutdown(Shutdown::Both);
    let _ = from.shutdown(Shutdown::Both);
}

fn start(
    endpoint_host: &str,
    port: u16,
    host: &str,
    relayed: bool,
    config: &TlsConfig,
) -> Result<Stream, TlsError> {
    let c_host =
        CString::new(endpoint_host).map_err(|_| TlsError::InvalidInput("invalid host name"))?;
    let c_port = CString::new(port.to_string()).unwrap_or_default();
    let queue = unsafe { dispatch_queue_create(c"rusty-gui.tls".as_ptr(), null_mut()) };
    if queue.is_null() {
        return Err(TlsError::Unavailable(
            "cannot create a dispatch queue".into(),
        ));
    }
    let shared = Arc::new(Shared {
        inner: Mutex::new(Inner::default()),
        cv: Condvar::new(),
        host: host.to_owned(),
        relayed,
        alpn: config.alpn().to_vec(),
        min_version: match config.min_version() {
            TlsVersion::Tls12 => TLS_V12,
            TlsVersion::Tls13 => TLS_V13,
        },
        roots: config.root_ders().to_vec(),
        queue: queue as usize,
    });
    let leaked = Arc::into_raw(shared.clone());
    let mut stream = Stream {
        shared,
        leaked,
        conn: null_mut(),
        endpoint: null_mut(),
        params: null_mut(),
        queue,
        pending: vec![],
        pos: 0,
        eof: false,
        // Until READY nothing may be sent: a failed connect is dropped without the
        // `close_notify` wait.
        poisoned: true,
        closed: false,
        deadline: None,
        read_timeout: Some(config.io_timeout()),
        write_timeout: Some(config.io_timeout()),
        alpn: None,
        version: None,
    };
    unsafe {
        stream.endpoint = nw_endpoint_create_host(c_host.as_ptr(), c_port.as_ptr());
        let tls_block = block(configure_tls as *const c_void, leaked);
        let tcp_block = block(configure_tcp as *const c_void, leaked);
        stream.params = nw_parameters_create_secure_tcp(&tls_block, &tcp_block);
        if stream.endpoint.is_null() || stream.params.is_null() {
            return Err(TlsError::Unavailable(
                "Network.framework could not create a connection".into(),
            ));
        }
        stream.conn = nw_connection_create(stream.endpoint, stream.params);
        if stream.conn.is_null() || stream.queue.is_null() {
            return Err(TlsError::Unavailable(
                "Network.framework could not create a connection".into(),
            ));
        }
        nw_connection_set_queue(stream.conn, stream.queue);
        let handler = block(on_state as *const c_void, leaked);
        nw_connection_set_state_changed_handler(stream.conn, &handler);
        nw_connection_start(stream.conn);
    }
    let deadline = Instant::now() + config.connect_timeout();
    let outcome = {
        let mut inner = stream.shared.lock();
        loop {
            match inner.state {
                STATE_READY => break Ok(()),
                STATE_FAILED | STATE_CANCELLED => {
                    break Err(inner.error.unwrap_or((0, 0)));
                }
                // Waiting with an error (refused, unreachable) would otherwise retry forever.
                STATE_WAITING if inner.error.is_some() => break Err(inner.error.unwrap_or((0, 0))),
                _ => {}
            }
            let now = Instant::now();
            if now >= deadline {
                drop(inner);
                return Err(TlsError::Timeout);
            }
            inner = stream
                .shared
                .cv
                .wait_timeout(inner, deadline - now)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
    };
    if let Err((domain, code)) = outcome {
        return Err(classify(&stream.shared, domain, code));
    }
    stream.poisoned = false;
    stream.read_negotiated();
    Ok(stream)
}

/// The application protocol of a connection. The older call lends a text that the system may free
/// when the server closes at once, so the one that hands over a copy is used where it exists
/// (macOS 15.5).
unsafe fn negotiated(sec: Obj) -> Option<String> {
    type Copy = unsafe extern "C" fn(Obj) -> *mut c_char;
    static COPY: OnceLock<Option<Copy>> = OnceLock::new();
    const DEFAULT: *mut c_void = -2_isize as *mut c_void;
    // SAFETY: the name is the documented function of Security.framework, which is linked, with
    // this signature. The caller passes live metadata, and the copy belongs to this function.
    unsafe {
        let copy = COPY.get_or_init(|| {
            let found = dlsym(
                DEFAULT,
                c"sec_protocol_metadata_copy_negotiated_protocol".as_ptr(),
            );
            (!found.is_null()).then(|| std::mem::transmute::<*mut c_void, Copy>(found))
        });
        let owned = copy.map(|copy| copy(sec));
        let text = owned.map_or_else(
            || sec_protocol_metadata_get_negotiated_protocol(sec),
            |text| text.cast_const(),
        );
        let name = (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy().into_owned());
        if let Some(text) = owned {
            free(text.cast());
        }
        name
    }
}

impl Stream {
    fn read_negotiated(&mut self) {
        unsafe {
            let def = nw_protocol_copy_tls_definition();
            if def.is_null() {
                return;
            }
            let meta = nw_connection_copy_protocol_metadata(self.conn, def);
            os_release(def);
            if meta.is_null() {
                return;
            }
            let sec = nw_tls_copy_sec_protocol_metadata(meta);
            if !sec.is_null() {
                // A server can only choose what was offered. This also keeps a text that the
                // system had already dropped from being taken for a protocol.
                self.alpn = negotiated(sec).filter(|name| self.shared.alpn.contains(name));
                self.version = match sec_protocol_metadata_get_negotiated_tls_protocol_version(sec)
                {
                    TLS_V12 => Some(TlsVersion::Tls12),
                    TLS_V13 => Some(TlsVersion::Tls13),
                    _ => None,
                };
                os_release(sec);
            }
            os_release(meta);
        }
    }

    pub(super) fn alpn_protocol(&self) -> Option<&str> {
        self.alpn.as_deref()
    }

    pub(super) fn protocol_version(&self) -> Option<TlsVersion> {
        self.version
    }

    pub(super) fn set_read_timeout(&mut self, t: Option<Duration>) -> io::Result<()> {
        self.read_timeout = t;
        Ok(())
    }

    pub(super) fn set_write_timeout(&mut self, t: Option<Duration>) -> io::Result<()> {
        self.write_timeout = t;
        Ok(())
    }

    pub(super) fn arm_deadline(
        &mut self,
        deadline: Option<Instant>,
    ) -> io::Result<Option<Watchdog>> {
        // There is no socket to watch: every wait is cut at the deadline instead.
        self.deadline = deadline;
        Ok(None)
    }

    /// When a wait starting now with `timeout` must give up.
    fn wait_until(&self, timeout: Option<Duration>) -> Option<Instant> {
        let per_operation = timeout.map(|t| Instant::now() + t);
        match (per_operation, self.deadline) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn io_error(&self, domain: i32, code: i32) -> io::Error {
        io::Error::from(classify(&self.shared, domain, code))
    }

    pub(super) fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.closed || self.poisoned {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if self.deadline.is_some_and(|at| Instant::now() >= at) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        loop {
            if self.pos < self.pending.len() {
                let n = out.len().min(self.pending.len() - self.pos);
                out[..n].copy_from_slice(&self.pending[self.pos..self.pos + n]);
                self.pos += n;
                return Ok(n);
            }
            if self.eof {
                return Ok(0);
            }
            let deadline = self.wait_until(self.read_timeout);
            let mut inner = self.shared.lock();
            if inner.incoming.is_none() && !inner.recv_pending {
                inner.recv_pending = true;
                let b = block(on_receive as *const c_void, self.leaked);
                // Safe to call with the lock held: completions run on the private queue
                // and wait for the lock rather than re-entering this thread.
                unsafe { nw_connection_receive(self.conn, 1, 65536, &b) };
            }
            let got = loop {
                if let Some(i) = inner.incoming.take() {
                    break i;
                }
                if matches!(inner.state, STATE_FAILED | STATE_CANCELLED) {
                    let (d, c) = inner.error.unwrap_or((0, 0));
                    drop(inner);
                    self.poisoned = true;
                    return Err(self.io_error(d, c));
                }
                match deadline {
                    None => {
                        inner = self
                            .shared
                            .cv
                            .wait(inner)
                            .unwrap_or_else(|p| p.into_inner());
                    }
                    Some(d) => {
                        let now = Instant::now();
                        if now >= d {
                            return Err(io::ErrorKind::TimedOut.into());
                        }
                        inner = self
                            .shared
                            .cv
                            .wait_timeout(inner, d - now)
                            .unwrap_or_else(|p| p.into_inner())
                            .0;
                    }
                }
            };
            drop(inner);
            match got {
                Incoming::Data(d) => {
                    self.pending = d;
                    self.pos = 0;
                }
                Incoming::Eof => self.eof = true,
                Incoming::Error(d, c) => {
                    self.poisoned = true;
                    return Err(self.io_error(d, c));
                }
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
        let chunk = &data[..data.len().min(MAX_SEND)];
        self.send(chunk, false)?;
        Ok(chunk.len())
    }

    fn send(&mut self, data: &[u8], last: bool) -> io::Result<()> {
        let deadline = self.wait_until(self.write_timeout);
        let content = if data.is_empty() {
            null_mut()
        } else {
            unsafe { dispatch_data_create(data.as_ptr(), data.len(), null_mut(), null_mut()) }
        };
        let ctx = unsafe {
            if last {
                _nw_content_context_final_send
            } else {
                _nw_content_context_default_message
            }
        };
        let mut inner = self.shared.lock();
        inner.send_done = None;
        let b = block(on_send as *const c_void, self.leaked);
        unsafe { nw_connection_send(self.conn, content, ctx, true, &b) };
        if !content.is_null() {
            unsafe { os_release(content) };
        }
        loop {
            if let Some(result) = inner.send_done.take() {
                drop(inner);
                return match result {
                    None => Ok(()),
                    Some((d, c)) => {
                        self.poisoned = true;
                        Err(self.io_error(d, c))
                    }
                };
            }
            if matches!(inner.state, STATE_FAILED | STATE_CANCELLED) {
                drop(inner);
                self.poisoned = true;
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            match deadline {
                None => {
                    inner = self
                        .shared
                        .cv
                        .wait(inner)
                        .unwrap_or_else(|p| p.into_inner())
                }
                Some(d) => {
                    let now = Instant::now();
                    if now >= d {
                        drop(inner);
                        self.poisoned = true;
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    inner = self
                        .shared
                        .cv
                        .wait_timeout(inner, d - now)
                        .unwrap_or_else(|p| p.into_inner())
                        .0;
                }
            }
        }
    }

    pub(super) fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    pub(super) fn shutdown(&mut self) -> io::Result<()> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        if self.conn.is_null() {
            return Ok(());
        }
        self.deadline = None;
        let result = if self.poisoned {
            Ok(())
        } else {
            self.write_timeout = Some(Duration::from_secs(2));
            self.send(&[], true)
        };
        unsafe { nw_connection_cancel(self.conn) };
        result
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.shutdown();
        if !self.conn.is_null() {
            unsafe { nw_connection_cancel(self.conn) };
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut inner = self.shared.lock();
            while inner.state != STATE_CANCELLED {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                inner = self
                    .shared
                    .cv
                    .wait_timeout(inner, deadline - now)
                    .unwrap_or_else(|p| p.into_inner())
                    .0;
            }
            let finished = inner.state == STATE_CANCELLED;
            drop(inner);
            unsafe {
                os_release(self.conn);
                if finished {
                    // No further callbacks can arrive: give back the context reference.
                    drop(Arc::from_raw(self.leaked));
                }
            }
        } else {
            unsafe { drop(Arc::from_raw(self.leaked)) };
        }
        unsafe {
            for obj in [self.params, self.endpoint, self.queue] {
                if !obj.is_null() {
                    os_release(obj);
                }
            }
        }
    }
}
