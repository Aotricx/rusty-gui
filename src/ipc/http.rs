//! One-shot HTTP/1.1 over plaintext TCP and Unix sockets. Header values
//! must be UTF-8. No redirects, proxies or content decompression.
use super::{IpcError, JsonValue, is_retryable, parse_json};
use std::io::{self, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// Maximum bytes in the start line and header section, including CRLFs.
pub const MAX_HTTP_HEADER_BYTES: usize = 64 * 1024;
/// Maximum decoded message body, including the sum of all chunks.
pub const MAX_HTTP_BODY_BYTES: usize = 16 * 1024 * 1024;

type Headers = Vec<(String, String)>;
type Result<T> = std::result::Result<T, IpcError>;
use IpcError::{Limit, Protocol};

/// Methods supported by the local HTTP transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    /// Retrieve a representation.
    Get,
    /// Submit data.
    Post,
    /// Replace a resource.
    Put,
    /// Partially update a resource.
    Patch,
    /// Remove a resource.
    Delete,
    /// Retrieve metadata only.
    Head,
    /// Query supported operations.
    Options,
}

const METHODS: [(HttpMethod, &str); 7] = [
    (HttpMethod::Get, "GET"),
    (HttpMethod::Post, "POST"),
    (HttpMethod::Put, "PUT"),
    (HttpMethod::Patch, "PATCH"),
    (HttpMethod::Delete, "DELETE"),
    (HttpMethod::Head, "HEAD"),
    (HttpMethod::Options, "OPTIONS"),
];

/// Header names whose values are safe to print. Everything else may carry a credential.
const PRINTABLE_HEADERS: [&str; 12] = [
    "accept",
    "accept-encoding",
    "cache-control",
    "connection",
    "content-encoding",
    "content-length",
    "content-type",
    "date",
    "host",
    "server",
    "transfer-encoding",
    "user-agent",
];

/// `headers` for `Debug` output, with every value that could be a secret hidden.
pub(crate) fn redact_headers(headers: &[(String, String)]) -> impl std::fmt::Debug + '_ {
    struct Redacted<'a>(&'a [(String, String)]);
    impl std::fmt::Debug for Redacted<'_> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_list()
                .entries(self.0.iter().map(|(name, value)| {
                    let printable = PRINTABLE_HEADERS
                        .iter()
                        .any(|p| name.eq_ignore_ascii_case(p));
                    let value = if printable {
                        value.as_str()
                    } else {
                        "<redacted>"
                    };
                    (name.as_str(), value)
                }))
                .finish()
        }
    }
    Redacted(headers)
}

/// A request target for `Debug` output, without its query.
pub(crate) fn redact_target(target: &str) -> std::borrow::Cow<'_, str> {
    match target.split_once('?') {
        Some((path, _)) => format!("{path}?<redacted>").into(),
        None => target.into(),
    }
}

/// HTTP request with an origin-form target and ordered headers.
///
/// Its `Debug` output hides header values that may be secrets, the query and the body.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// Operation.
    pub method: HttpMethod,
    /// Path and optional query string.
    pub path: String,
    /// Header fields. Set Host explicitly for virtual hosting.
    pub headers: Vec<(String, String)>,
    /// Unencoded payload.
    pub body: Vec<u8>,
}

/// HTTP response after transfer decoding.
///
/// Its `Debug` output hides header values that may be secrets, and the body.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// Three-digit status code.
    pub status: u16,
    /// Status phrase (possibly empty).
    pub reason: String,
    /// Wire headers in arrival order.
    pub headers: Vec<(String, String)>,
    /// Decoded payload.
    pub body: Vec<u8>,
}

impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("path", &redact_target(&self.path))
            .field("headers", &redact_headers(&self.headers))
            .field("body_len", &self.body.len())
            .finish()
    }
}

impl std::fmt::Debug for HttpResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpResponse")
            .field("status", &self.status)
            .field("reason", &self.reason)
            .field("headers", &redact_headers(&self.headers))
            .field("body_len", &self.body.len())
            .finish()
    }
}

pub(super) fn values<'a>(
    headers: &'a [(String, String)],
    name: &'a str,
) -> impl Iterator<Item = &'a str> {
    headers
        .iter()
        .filter(move |(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

pub(super) fn single<'a>(headers: &'a [(String, String)], name: &str) -> Result<Option<&'a str>> {
    let mut found = None;
    for (k, v) in headers {
        if k.eq_ignore_ascii_case(name) && found.replace(v.as_str()).is_some() {
            return Err(Protocol("duplicate singleton header"));
        }
    }
    Ok(found)
}

macro_rules! accessors {
    () => {
        /// Finds the first field with this case-insensitive name.
        pub fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }
        /// Interprets the payload as UTF-8.
        pub fn body_str(&self) -> Result<&str> {
            std::str::from_utf8(&self.body).map_err(|_| Protocol("invalid UTF-8 body"))
        }
        /// Parses a JSON payload.
        pub fn json(&self) -> Result<JsonValue> {
            parse_json(self.body_str()?)
        }
    };
}
impl HttpRequest {
    /// Constructs an empty request. The client supplies Host, Connection and framing.
    pub fn new(method: HttpMethod, path: impl Into<String>) -> Self {
        Self {
            method,
            path: path.into(),
            headers: vec![],
            body: vec![],
        }
    }
    accessors!();
}
impl HttpResponse {
    /// Constructs a response without extra headers.
    pub fn new(status: u16, reason: impl Into<String>, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            reason: reason.into(),
            headers: vec![],
            body: body.into(),
        }
    }
    accessors!();
}

fn check_value(s: &str) -> Result<()> {
    if s.bytes().any(|b| b.is_ascii_control() && b != b'\t') {
        return Err(Protocol("invalid HTTP field value"));
    }
    Ok(())
}

fn check_header(k: &str, v: &str) -> Result<()> {
    if k.is_empty()
        || !k
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_\x60|~".contains(&b))
    {
        return Err(Protocol("invalid HTTP field name"));
    }
    check_value(v)
}

pub(crate) fn check_target(path: &str) -> Result<()> {
    if !(path.starts_with('/') || path == "*")
        || path.contains('#')
        || !path.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(Protocol("invalid HTTP request target"));
    }
    Ok(())
}

pub(crate) fn check_host(host: &str) -> Result<()> {
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_graphic() && !b"/?#@,".contains(&b))
    {
        return Err(Protocol("invalid Host"));
    }
    Ok(())
}

// Never read past a line: the server may switch protocols or read a pipelined
// request. Callers retaining a BufReader across messages can amortize syscalls.
fn line(reader: &mut impl Read, budget: &mut usize) -> Result<String> {
    let mut bytes = vec![];
    loop {
        *budget = budget.checked_sub(1).ok_or(Limit("HTTP metadata"))?;
        let mut b = [0];
        reader.read_exact(&mut b)?;
        if b[0] == b'\n' {
            if bytes.pop() != Some(b'\r') {
                return Err(Protocol("expected CRLF"));
            }
            return String::from_utf8(bytes).map_err(|_| Protocol("non-UTF-8 HTTP header"));
        }
        bytes.push(b[0]);
    }
}

fn headers(reader: &mut impl Read, budget: &mut usize) -> Result<Headers> {
    let mut result = vec![];
    loop {
        let field = line(reader, budget)?;
        if field.is_empty() {
            return Ok(result);
        }
        let (k, v) = field
            .split_once(':')
            .ok_or(Protocol("malformed HTTP field"))?;
        check_header(k, v)?;
        result.push((k.to_owned(), v.trim_matches([' ', '\t']).to_owned()));
    }
}

#[derive(Clone, Copy)]
enum Framing {
    Fixed(usize),
    Chunked,
    Unspecified,
}

fn framing(fields: &Headers) -> Result<Framing> {
    match (
        single(fields, "Content-Length")?,
        single(fields, "Transfer-Encoding")?,
    ) {
        (None, None) => Ok(Framing::Unspecified),
        (Some(n), None) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => Ok(
            Framing::Fixed(n.parse().map_err(|_| Limit("Content-Length"))?),
        ),
        (None, Some(te)) if te.eq_ignore_ascii_case("chunked") => Ok(Framing::Chunked),
        _ => Err(Protocol("unsupported or ambiguous HTTP framing")),
    }
}

fn chunks(reader: &mut impl Read) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut metadata = MAX_HTTP_BODY_BYTES;
    loop {
        let mut budget = MAX_HTTP_HEADER_BYTES;
        let size = line(reader, &mut budget)?;
        metadata = metadata
            .checked_sub(size.len() + 4)
            .ok_or(Limit("chunk metadata"))?;
        check_value(&size)?;
        let hex = size
            .split(';')
            .next()
            .unwrap_or_default()
            .trim_end_matches([' ', '\t']);
        if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Protocol("invalid chunk size"));
        }
        let n = usize::from_str_radix(hex, 16).map_err(|_| Limit("chunk size"))?;
        if n == 0 {
            let trailers = headers(reader, &mut budget)?;
            if !matches!(framing(&trailers)?, Framing::Unspecified) {
                return Err(Protocol("framing field in trailers"));
            }
            return Ok(out);
        }
        let start = out.len();
        if n > MAX_HTTP_BODY_BYTES - start {
            return Err(Limit("HTTP body"));
        }
        out.resize(start + n, 0);
        reader.read_exact(&mut out[start..])?;
        let mut end = [0; 2];
        reader.read_exact(&mut end)?;
        if &end != b"\r\n" {
            return Err(Protocol("invalid chunk terminator"));
        }
    }
}

fn body(reader: &mut impl Read, mode: Framing, response: bool) -> Result<Vec<u8>> {
    match mode {
        Framing::Fixed(n) if n > MAX_HTTP_BODY_BYTES => Err(Limit("HTTP body")),
        Framing::Fixed(n) => {
            let mut data = vec![0; n];
            reader.read_exact(&mut data)?;
            Ok(data)
        }
        Framing::Chunked => chunks(reader),
        Framing::Unspecified if response => {
            let mut data = vec![];
            reader
                .take(MAX_HTTP_BODY_BYTES as u64 + 1)
                .read_to_end(&mut data)?;
            if data.len() > MAX_HTTP_BODY_BYTES {
                return Err(Limit("HTTP body"));
            }
            Ok(data)
        }
        Framing::Unspecified => Ok(vec![]),
    }
}

/// How long a peer may take to send a request head once its first byte is in.
pub(super) const REQUEST_HEAD_TIMEOUT: Duration = Duration::from_secs(10);
/// The same for a buffered request body.
const REQUEST_BODY_TIMEOUT: Duration = Duration::from_secs(300);

/// Fails I/O on `inner` after a deadline. A socket timeout restarts with every byte, so
/// only this stops a peer that drips. One call may overrun by the socket's own timeout.
struct Timed<'a, S: ?Sized> {
    inner: &'a mut S,
    deadline: Option<Instant>,
    /// Starts the clock at the first byte read, so that an idle connection is not cut.
    from_first_byte: Option<Duration>,
}

impl<'a, S: ?Sized> Timed<'a, S> {
    fn until(inner: &'a mut S, deadline: Option<Instant>) -> Self {
        Self {
            inner,
            deadline,
            from_first_byte: None,
        }
    }

    fn from_first_byte(inner: &'a mut S, limit: Duration) -> Self {
        Self {
            inner,
            deadline: None,
            from_first_byte: Some(limit),
        }
    }

    fn check(&self) -> io::Result<()> {
        if self.deadline.is_some_and(|at| Instant::now() >= at) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }
}

impl<S: Read + ?Sized> Read for Timed<'_, S> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        let n = self.inner.read(out)?;
        if n > 0 {
            if let Some(limit) = self.from_first_byte.take() {
                self.deadline = Instant::now().checked_add(limit);
            }
        }
        Ok(n)
    }
}

impl<S: Write + ?Sized> Write for Timed<'_, S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.check()?;
        self.inner.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// [`request_head`], failing once a started head has taken longer than `limit`.
pub(super) fn request_head_within(reader: &mut impl Read, limit: Duration) -> Result<HttpRequest> {
    request_head(&mut Timed::from_first_byte(reader, limit))
}

fn request_head(reader: &mut impl Read) -> Result<HttpRequest> {
    let mut budget = MAX_HTTP_HEADER_BYTES;
    let start = line(reader, &mut budget)?;
    let (verb, target) = start
        .split_once(' ')
        .ok_or(Protocol("invalid request line"))?;
    let path = target
        .strip_suffix(" HTTP/1.1")
        .ok_or(Protocol("expected HTTP/1.1"))?;
    check_target(path)?;
    let method = METHODS
        .iter()
        .find(|(_, s)| *s == verb)
        .ok_or(Protocol("unknown HTTP method"))?
        .0;
    let mut req = HttpRequest::new(method, path);
    req.headers = headers(reader, &mut budget)?;
    check_host(single(&req.headers, "Host")?.ok_or(Protocol("missing Host"))?)?;
    Ok(req)
}

/// Reads exactly one HTTP/1.1 request, leaving subsequent bytes untouched.
///
/// The head must arrive within 10 seconds of its first byte and the body within five
/// minutes, or the call fails with [`io::ErrorKind::TimedOut`]. The caller owns socket
/// timeouts, which bound a peer that sends nothing, and the connection lifetime.
pub fn read_http_request(reader: &mut impl Read) -> Result<HttpRequest> {
    read_request_within(reader, REQUEST_HEAD_TIMEOUT, REQUEST_BODY_TIMEOUT)
}

fn read_request_within(
    reader: &mut impl Read,
    head_limit: Duration,
    body_limit: Duration,
) -> Result<HttpRequest> {
    let mut req = request_head_within(reader, head_limit)?;
    let mut timed = Timed::from_first_byte(reader, body_limit);
    req.body = body(&mut timed, framing(&req.headers)?, false)?;
    Ok(req)
}

pub(super) fn response_head(reader: &mut impl Read) -> Result<HttpResponse> {
    let mut budget = MAX_HTTP_HEADER_BYTES;
    loop {
        let start = line(reader, &mut budget)?;
        let (code, reason) = start
            .strip_prefix("HTTP/1.1 ")
            .and_then(|s| s.split_once(' '))
            .ok_or(Protocol("invalid HTTP/1.1 status line"))?;
        let status = code
            .parse::<u16>()
            .map_err(|_| Protocol("invalid HTTP status"))?;
        if code.len() != 3 || !(100..600).contains(&status) {
            return Err(Protocol("invalid HTTP status"));
        }
        check_value(reason)?;
        let fields = headers(reader, &mut budget)?;
        if status >= 200 || status == 101 {
            return Ok(HttpResponse {
                status,
                reason: reason.into(),
                headers: fields,
                body: vec![],
            });
        }
        if !matches!(framing(&fields)?, Framing::Unspecified) {
            return Err(Protocol("framed informational response"));
        }
    }
}

fn no_body(status: u16) -> bool {
    status < 200 || matches!(status, 204 | 304)
}

fn write_message(
    writer: &mut impl Write,
    mut head: String,
    fields: &Headers,
    data: &[u8],
    omit: bool,
) -> Result<()> {
    use std::fmt::Write as _;
    if data.len() > MAX_HTTP_BODY_BYTES {
        return Err(Limit("HTTP body"));
    }
    let mode = framing(fields)?;
    match mode {
        Framing::Fixed(n) if n != data.len() => return Err(Protocol("Content-Length mismatch")),
        Framing::Unspecified if !omit => {
            let _ = write!(head, "Content-Length: {}\r\n", data.len());
        }
        _ => {}
    }
    if omit && (!data.is_empty() || !matches!(mode, Framing::Unspecified)) {
        return Err(Protocol("unexpected HTTP body or framing"));
    }
    for (k, v) in fields {
        check_header(k, v)?;
        if head.len() + k.len() + v.len() + 4 > MAX_HTTP_HEADER_BYTES {
            return Err(Limit("HTTP headers"));
        }
        let _ = write!(head, "{k}: {v}\r\n");
    }
    if single(fields, "Connection")?.is_none() {
        head.push_str("Connection: close\r\n");
    }
    head.push_str("\r\n");
    if head.len() > MAX_HTTP_HEADER_BYTES {
        return Err(Limit("HTTP headers"));
    }
    writer.write_all(head.as_bytes())?;
    if matches!(mode, Framing::Chunked) {
        if !data.is_empty() {
            write!(writer, "{:x}\r\n", data.len())?;
            writer.write_all(data)?;
            writer.write_all(b"\r\n")?;
        }
        writer.write_all(b"0\r\n\r\n")?;
    } else {
        writer.write_all(data)?;
    }
    writer.flush()?;
    Ok(())
}

/// Writes and flushes one response. Defaults to Content-Length and Connection:
/// close. An explicit chunked transfer encoding frames the body as one chunk.
pub fn write_http_response(writer: &mut impl Write, res: &HttpResponse) -> Result<()> {
    if !(100..600).contains(&res.status) {
        return Err(Protocol("invalid HTTP status"));
    }
    check_value(&res.reason)?;
    write_message(
        writer,
        format!("HTTP/1.1 {} {}\r\n", res.status, res.reason),
        &res.headers,
        &res.body,
        no_body(res.status),
    )
}

/// Writes one request (adding Host, Content-Length and `Connection: close` when
/// absent) to `writer` without reading the reply.
pub fn write_http_request(
    writer: &mut impl Write,
    req: &HttpRequest,
    default_host: &str,
) -> Result<()> {
    check_target(&req.path)?;
    let verb = METHODS
        .iter()
        .find(|(m, _)| *m == req.method)
        .ok_or(Protocol("unknown method"))?
        .1;
    let mut head = format!("{verb} {} HTTP/1.1\r\n", req.path);
    if let Some(host) = single(&req.headers, "Host")? {
        check_host(host)?;
    } else {
        head.push_str(&format!("Host: {default_host}\r\n"));
    }
    write_message(writer, head, &req.headers, &req.body, false)
}

/// Performs one request/response exchange on a connected stream (plain TCP, TLS
/// or anything else that is `Read + Write`) and buffers the decoded body. Host
/// defaults to `default_host`. The stream is consumed; the request asks the
/// peer to close afterwards unless it carries its own `Connection` header.
pub fn http_exchange(
    stream: impl Read + Write,
    req: &HttpRequest,
    default_host: &str,
) -> Result<HttpResponse> {
    exchange(stream, req, default_host)
}

fn exchange(
    mut stream: impl Read + Write,
    req: &HttpRequest,
    default_host: &str,
) -> Result<HttpResponse> {
    write_http_request(&mut stream, req, default_host)?;
    let mut reader = BufReader::new(stream);
    let mut res = response_head(&mut reader)?;
    let mode = framing(&res.headers)?;
    if req.method != HttpMethod::Head && !no_body(res.status) {
        res.body = body(&mut reader, mode, true)?;
    }
    Ok(res)
}

/// Sends one request and returns the response head plus an incremental body
/// reader, for long-lived responses such as Server-Sent Events. The returned
/// response has an empty `body`; read it from the [`HttpBody`].
pub fn http_request_stream<S: Read + Write>(
    mut stream: S,
    req: &HttpRequest,
    default_host: &str,
) -> Result<(HttpResponse, HttpBody<BufReader<S>>)> {
    write_http_request(&mut stream, req, default_host)?;
    let mut reader = BufReader::new(stream);
    let res = response_head(&mut reader)?;
    let mode = if req.method == HttpMethod::Head || no_body(res.status) {
        BodyState::Done
    } else {
        match framing(&res.headers)? {
            Framing::Fixed(n) if n > 0 => BodyState::Fixed(n),
            Framing::Fixed(_) => BodyState::Done,
            Framing::Chunked => BodyState::Chunk(0),
            Framing::Unspecified => BodyState::UntilClose,
        }
    };
    Ok((
        res,
        HttpBody {
            reader,
            state: mode,
            partial: vec![],
            trailer_bytes: 0,
        },
    ))
}

#[derive(Clone, Copy)]
enum BodyState {
    Fixed(usize),
    /// Bytes left in the current chunk; zero means a size line comes next.
    Chunk(usize),
    /// The CRLF after a chunk's data comes next.
    ChunkEnd,
    Trailers,
    UntilClose,
    Done,
    /// The framing broke: every further read is an error.
    Failed,
}

/// Incremental reader of a response body: decodes `Content-Length`, chunked or
/// read-until-close framing as the bytes arrive. Unlike the buffered helpers it
/// has no total size cap, so apply your own limit to unbounded feeds. A body
/// cut short by the peer reports [`io::ErrorKind::UnexpectedEof`]. After a read timeout,
/// read again: nothing already received is lost.
pub struct HttpBody<R: Read> {
    reader: R,
    state: BodyState,
    /// A line of chunk framing that has only partly arrived.
    partial: Vec<u8>,
    trailer_bytes: usize,
}

impl<S: Read> HttpBody<BufReader<S>> {
    /// The stream underneath. Reading from it directly desynchronizes the framing.
    pub(crate) fn transport_mut(&mut self) -> &mut S {
        self.reader.get_mut()
    }
}

/// Reads on until `partial` holds a whole CRLF line of under `max` bytes. What has
/// arrived stays in `partial` when a read fails, so a retry carries on.
fn resume_line(reader: &mut impl Read, partial: &mut Vec<u8>, max: usize) -> Result<String> {
    loop {
        if partial.len() >= max {
            return Err(Limit("HTTP metadata"));
        }
        let mut b = [0];
        reader.read_exact(&mut b)?;
        if b[0] == b'\n' {
            if partial.pop() != Some(b'\r') {
                return Err(Protocol("expected CRLF"));
            }
            return String::from_utf8(std::mem::take(partial))
                .map_err(|_| Protocol("non-UTF-8 HTTP header"));
        }
        partial.push(b[0]);
    }
}

fn into_io(e: IpcError) -> io::Error {
    match e {
        IpcError::Io(e) => e,
        other => io::Error::new(io::ErrorKind::InvalidData, other.to_string()),
    }
}

impl<R: Read> HttpBody<R> {
    /// Reads the rest of the body, failing if it exceeds `max` bytes.
    pub fn read_to_end_limited(&mut self, max: usize) -> Result<Vec<u8>> {
        let mut out = vec![];
        let mut buf = [0u8; 8192];
        loop {
            let n = self.read(&mut buf)?;
            if n == 0 {
                return Ok(out);
            }
            if out.len() + n > max {
                return Err(Limit("HTTP body"));
            }
            out.extend_from_slice(&buf[..n]);
        }
    }

    /// Whether the full body has been consumed.
    pub fn is_finished(&self) -> bool {
        matches!(self.state, BodyState::Done)
    }
}

impl<R: Read> Read for HttpBody<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let result = self.decode(out);
        if result.as_ref().is_err_and(|e| !is_retryable(e.kind())) {
            self.state = BodyState::Failed;
        }
        result
    }
}

impl<R: Read> HttpBody<R> {
    fn decode(&mut self, out: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.state {
                BodyState::Done => return Ok(0),
                BodyState::Failed => {
                    return Err(into_io(Protocol("HTTP body failed earlier")));
                }
                BodyState::UntilClose => {
                    let n = self.reader.read(out)?;
                    if n == 0 {
                        self.state = BodyState::Done;
                    }
                    return Ok(n);
                }
                BodyState::Fixed(left) => {
                    let want = out.len().min(left);
                    let n = self.reader.read(&mut out[..want])?;
                    if n == 0 {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    self.state = if n == left {
                        BodyState::Done
                    } else {
                        BodyState::Fixed(left - n)
                    };
                    return Ok(n);
                }
                BodyState::Chunk(0) => {
                    let size =
                        resume_line(&mut self.reader, &mut self.partial, MAX_HTTP_HEADER_BYTES)
                            .map_err(into_io)?;
                    check_value(&size).map_err(into_io)?;
                    let hex = size
                        .split(';')
                        .next()
                        .unwrap_or_default()
                        .trim_end_matches([' ', '\t']);
                    if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(into_io(Protocol("invalid chunk size")));
                    }
                    let n =
                        usize::from_str_radix(hex, 16).map_err(|_| into_io(Limit("chunk size")))?;
                    self.state = if n == 0 {
                        BodyState::Trailers
                    } else {
                        BodyState::Chunk(n)
                    };
                }
                BodyState::Chunk(left) => {
                    let want = out.len().min(left);
                    let n = self.reader.read(&mut out[..want])?;
                    if n == 0 {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    self.state = if n == left {
                        BodyState::ChunkEnd
                    } else {
                        BodyState::Chunk(left - n)
                    };
                    return Ok(n);
                }
                BodyState::ChunkEnd => match resume_line(&mut self.reader, &mut self.partial, 2) {
                    Ok(end) if end.is_empty() => self.state = BodyState::Chunk(0),
                    Err(IpcError::Io(e)) => return Err(e),
                    _ => return Err(into_io(Protocol("invalid chunk terminator"))),
                },
                BodyState::Trailers => {
                    let max = MAX_HTTP_HEADER_BYTES.saturating_sub(self.trailer_bytes);
                    let field =
                        resume_line(&mut self.reader, &mut self.partial, max).map_err(into_io)?;
                    if field.is_empty() {
                        self.state = BodyState::Done;
                        return Ok(0);
                    }
                    self.trailer_bytes += field.len() + 2;
                    let (name, value) = field
                        .split_once(':')
                        .ok_or_else(|| into_io(Protocol("malformed HTTP field")))?;
                    check_header(name, value).map_err(into_io)?;
                    if name.eq_ignore_ascii_case("content-length")
                        || name.eq_ignore_ascii_case("transfer-encoding")
                    {
                        return Err(into_io(Protocol("framing field in trailers")));
                    }
                }
            }
        }
    }
}

pub(crate) fn dial(addr: impl ToSocketAddrs, timeout: Duration) -> Result<TcpStream> {
    let mut last = None;
    for address in addr.to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, timeout) {
            Ok(s) => {
                // Small messages must leave at once, not wait for the peer's delayed ACK.
                let _ = s.set_nodelay(true);
                s.set_read_timeout(Some(timeout))?;
                s.set_write_timeout(Some(timeout))?;
                return Ok(s);
            }
            Err(e) => last = Some(e),
        }
    }
    Err(last
        .map(IpcError::Io)
        .unwrap_or(Protocol("no socket addresses")))
}

/// Performs a single request with per-address connect and per-I/O timeouts.
/// DNS resolution uses the system resolver. Host defaults to the peer address.
///
/// The whole call is limited to ten times `timeout`, so that a server which drips its
/// answer cannot hold the caller for ever.
pub fn http_request_tcp(
    addr: impl ToSocketAddrs,
    req: &HttpRequest,
    timeout: Duration,
) -> Result<HttpResponse> {
    let deadline = total_deadline(timeout);
    let mut stream = dial(addr, timeout)?;
    let host = stream.peer_addr()?.to_string();
    exchange(Timed::until(&mut stream, deadline), req, &host)
}

/// Performs one request over a Unix socket. Timeout applies to reads and
/// writes after the blocking connect. Host defaults to localhost. The whole call is
/// limited to ten times `timeout`.
#[cfg(unix)]
pub fn http_request_unix(
    path: impl AsRef<std::path::Path>,
    req: &HttpRequest,
    timeout: Duration,
) -> Result<HttpResponse> {
    let deadline = total_deadline(timeout);
    let mut stream = std::os::unix::net::UnixStream::connect(path)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    exchange(Timed::until(&mut stream, deadline), req, "localhost")
}

/// When a one-shot request with the per-I/O `timeout` must be over.
fn total_deadline(timeout: Duration) -> Option<Instant> {
    Instant::now().checked_add(timeout.saturating_mul(10))
}

/// Validates an origin-form request target (path and query).
pub fn check_request_target(path: &str) -> Result<()> {
    check_target(path)
}

/// Connects over TCP with a per-address connect timeout and per-I/O timeouts.
pub fn dial_tcp(addr: impl ToSocketAddrs, timeout: Duration) -> Result<TcpStream> {
    dial(addr, timeout)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One byte at a time, 20 ms apart.
    struct Drip(std::vec::IntoIter<u8>);

    impl Read for Drip {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            std::thread::sleep(Duration::from_millis(20));
            match (self.0.next(), out.first_mut()) {
                (Some(byte), Some(slot)) => {
                    *slot = byte;
                    Ok(1)
                }
                _ => Ok(0),
            }
        }
    }

    #[test]
    fn a_dripped_request_head_or_body_times_out() {
        let head = "POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 40\r\n\r\n";
        let text = format!("{head}{}", "a".repeat(40));
        let long = Duration::from_secs(60);
        let short = Duration::from_millis(100);
        for (head_limit, body_limit) in [(short, long), (long, short)] {
            let mut peer = Drip(text.clone().into_bytes().into_iter());
            let result = read_request_within(&mut peer, head_limit, body_limit);
            assert!(
                matches!(&result, Err(IpcError::Io(e)) if e.kind() == io::ErrorKind::TimedOut),
                "{result:?}"
            );
        }
        let mut peer = Drip(text.into_bytes().into_iter());
        assert!(read_request_within(&mut peer, long, long).is_ok());
    }
}
