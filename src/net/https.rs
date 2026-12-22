//! An HTTP/1.1 client over plain TCP or the operating system's TLS stack.
//!
//! It is a thin layer over [`crate::ipc`]'s HTTP framing: one connection per
//! request, `Connection: close`, `Content-Length` and chunked bodies decoded.
//! Plaintext `http://` is refused unless [`HttpsClient::allow_plain_http`] is set.
//! A request also has a total time limit ([`HttpsClient::with_total_timeout`]), so a
//! server that drips its answer cannot hold the caller for ever.
//!
//! # Redirects
//!
//! The default [`RedirectPolicy::None`] returns 3xx responses untouched so the
//! caller decides; [`Response::redirect_target`] resolves the `Location`.
//! [`RedirectPolicy::Follow`] follows up to a bounded number of hops. On every hop to
//! a different origin (scheme, host or port) the client drops `Authorization`,
//! `Proxy-Authorization`, `Cookie` and any header whose name says it is a credential
//! (containing `auth`, `token`, `secret`, `api-key`, `apikey`, `cookie`, `session`,
//! `credential`, `password` or `signature`), plus those named with
//! [`HttpsClient::with_sensitive_header`], so a bearer token is never forwarded to
//! another host. A redirect that would send the request body to another origin, as a 307
//! or 308 does, fails unless [`HttpsClient::allow_cross_origin_body`] is set. A hop from
//! `https` to `http` is always refused.
use super::{NetStream, Scheme, TlsConfig, Url};
use crate::ipc::{
    HttpBody, HttpMethod, HttpRequest, HttpResponse, IpcError, http::redact_headers, http_exchange,
    http_request_stream,
};
use std::io::{self, BufReader, Read};
use std::ops::Deref;
use std::time::{Duration, Instant};

/// Name fragments of headers that carry credentials and are removed when leaving an origin.
const SENSITIVE: [&str; 10] = [
    "auth",
    "token",
    "secret",
    "api-key",
    "apikey",
    "cookie",
    "session",
    "credential",
    "password",
    "signature",
];

fn is_sensitive(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SENSITIVE.iter().any(|part| name.contains(part))
}

/// What to do with a 301, 302, 303, 307 or 308 response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectPolicy {
    /// Return the redirect response to the caller (the default).
    None,
    /// Follow up to `max` hops. When `same_host_only` is true a hop that changes
    /// the host (ignoring port and scheme) is an error instead of being followed.
    Follow {
        /// Maximum number of redirects to follow.
        max: u8,
        /// Refuse hops to a different host.
        same_host_only: bool,
    },
}

/// One HTTP request to a full URL.
#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    /// Method.
    pub method: HttpMethod,
    /// Target URL (`http` or `https`).
    pub url: Url,
    /// Header fields in order. `Host`, `Content-Length` and `Connection` are added
    /// when absent.
    pub headers: Vec<(String, String)>,
    /// Request payload.
    pub body: Vec<u8>,
}

/// Redacts credentials: header values and the URL query are hidden and only the length of
/// the body is shown.
impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Request")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &redact_headers(&self.headers))
            .field("body_len", &self.body.len())
            .finish()
    }
}

impl Request {
    /// Builds a request after parsing `url`.
    pub fn new(method: HttpMethod, url: &str) -> Result<Self, IpcError> {
        Ok(Self {
            method,
            url: Url::parse(url)?,
            headers: vec![],
            body: vec![],
        })
    }

    /// Shorthand for a GET request.
    pub fn get(url: &str) -> Result<Self, IpcError> {
        Self::new(HttpMethod::Get, url)
    }

    /// Appends a header field.
    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    /// Sets `Authorization: Bearer <token>`, replacing an existing Authorization.
    /// The token is only ever sent to this request's origin.
    pub fn with_bearer(mut self, token: &str) -> Self {
        self.headers
            .retain(|(k, _)| !k.eq_ignore_ascii_case("authorization"));
        self.headers
            .push(("Authorization".into(), format!("Bearer {token}")));
        self
    }

    /// Sets the payload.
    pub fn with_body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }

    /// Sets a JSON payload and `Content-Type: application/json`.
    pub fn with_json(self, json: &str) -> Self {
        self.with_header("Content-Type", "application/json")
            .with_body(json.as_bytes())
    }
}

/// A buffered response plus the URL it finally came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// URL of the last request made (after any followed redirects).
    pub url: Url,
    /// Number of redirects that were followed.
    pub redirects: u8,
    inner: HttpResponse,
}

impl Deref for Response {
    type Target = HttpResponse;
    fn deref(&self) -> &HttpResponse {
        &self.inner
    }
}

impl Response {
    /// For a redirect status with a `Location` header, the resolved target.
    pub fn redirect_target(&self) -> Option<Url> {
        redirect_target(&self.url, &self.inner)
    }
}

/// A response whose body is read incrementally (for Server-Sent Events and large downloads).
pub struct StreamingResponse {
    /// URL of the last request made.
    pub url: Url,
    /// Status code.
    pub status: u16,
    /// Reason phrase.
    pub reason: String,
    /// Header fields in arrival order.
    pub headers: Vec<(String, String)>,
    /// Decoded body reader. It has no size cap.
    pub body: HttpBody<BufReader<NetStream>>,
}

impl StreamingResponse {
    /// First header with this case-insensitive name.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

impl Read for StreamingResponse {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.body.read(buf)
    }
}

/// Configurable client. Cheap to clone and reuse; it holds no connections.
#[derive(Debug, Clone)]
pub struct HttpsClient {
    tls: TlsConfig,
    timeout: Duration,
    redirects: RedirectPolicy,
    allow_plain: bool,
    user_agent: Option<String>,
    total_timeout: Duration,
    sensitive: Vec<String>,
    cross_origin_body: bool,
}

impl Default for HttpsClient {
    fn default() -> Self {
        Self::new()
    }
}

fn redirect_target(base: &Url, res: &HttpResponse) -> Option<Url> {
    if !matches!(res.status, 301 | 302 | 303 | 307 | 308) {
        return None;
    }
    base.join(res.header("Location")?).ok()
}

impl HttpsClient {
    /// A client with the default TLS configuration, a ten-second timeout, no
    /// redirect following and plaintext HTTP disabled.
    pub fn new() -> Self {
        Self {
            tls: TlsConfig::new(),
            timeout: Duration::from_secs(10),
            redirects: RedirectPolicy::None,
            allow_plain: false,
            user_agent: None,
            total_timeout: Duration::from_secs(300),
            sensitive: vec![],
            cross_origin_body: false,
        }
    }

    /// Replaces the TLS configuration.
    pub fn with_tls(mut self, tls: TlsConfig) -> Self {
        self.tls = tls;
        self
    }

    /// Sets the connect and per-operation timeout.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Sets the time allowed for a whole request, redirects included (five minutes by
    /// default). [`Self::send`] covers everything up to the last body byte;
    /// [`Self::open`] stops counting once the response head has arrived, so long-lived
    /// streams are not cut.
    pub fn with_total_timeout(mut self, timeout: Duration) -> Self {
        self.total_timeout = timeout;
        self
    }

    /// Also drops the header `name` when a redirect leaves the origin.
    pub fn with_sensitive_header(mut self, name: &str) -> Self {
        self.sensitive.push(name.to_owned());
        self
    }

    /// Lets a followed redirect send the request body to another origin (off by
    /// default). A body often holds credentials or private data, and the server that
    /// redirects chooses where it goes.
    pub fn allow_cross_origin_body(mut self, allow: bool) -> Self {
        self.cross_origin_body = allow;
        self
    }

    /// Chooses how redirects are handled.
    pub fn with_redirects(mut self, policy: RedirectPolicy) -> Self {
        self.redirects = policy;
        self
    }

    /// Permits `http://` URLs (tokens would travel unencrypted: use for loopback fakes).
    pub fn allow_plain_http(mut self, allow: bool) -> Self {
        self.allow_plain = allow;
        self
    }

    /// Sets a `User-Agent` sent when the request has none.
    pub fn with_user_agent(mut self, agent: &str) -> Self {
        self.user_agent = Some(agent.to_owned());
        self
    }

    fn wire(&self, req: &Request) -> HttpRequest {
        let mut wire = HttpRequest::new(req.method, req.url.path.clone());
        wire.headers = req.headers.clone();
        let has_agent = wire
            .headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("user-agent"));
        if let (Some(agent), false) = (&self.user_agent, has_agent) {
            wire.headers.push(("User-Agent".into(), agent.clone()));
        }
        wire.body = req.body.clone();
        wire
    }

    fn check_scheme(url: &Url) -> Result<(), IpcError> {
        if matches!(url.scheme, Scheme::Http | Scheme::Https) {
            Ok(())
        } else {
            Err(IpcError::Protocol("not an HTTP URL"))
        }
    }

    fn connect(&self, url: &Url, deadline: Option<Instant>) -> Result<NetStream, IpcError> {
        Self::check_scheme(url)?;
        let mut timeout = self.timeout;
        if let Some(at) = deadline {
            let left = at.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(timed_out());
            }
            timeout = timeout.min(left);
        }
        let mut stream = NetStream::connect(url, &self.tls, timeout, self.allow_plain)?;
        stream.set_read_timeout(Some(self.timeout))?;
        Ok(stream)
    }

    /// Next request in a redirect chain, or `None` when `res` is not followed.
    fn next_hop(
        &self,
        req: &Request,
        res: &HttpResponse,
        hops: u8,
    ) -> Result<Option<Request>, IpcError> {
        let RedirectPolicy::Follow {
            max,
            same_host_only,
        } = self.redirects
        else {
            return Ok(None);
        };
        let Some(target) = redirect_target(&req.url, res) else {
            return Ok(None);
        };
        if hops >= max {
            return Err(IpcError::Limit("redirects"));
        }
        Self::check_scheme(&target)?;
        if req.url.scheme == Scheme::Https && target.scheme == Scheme::Http {
            return Err(IpcError::Protocol("refusing https to http redirect"));
        }
        if same_host_only && target.host != req.url.host {
            return Err(IpcError::Protocol("redirect to another host refused"));
        }
        let mut next = req.clone();
        next.url = target;
        let to_get = match res.status {
            301 | 302 => req.method == HttpMethod::Post,
            303 => req.method != HttpMethod::Head,
            _ => false,
        };
        if to_get {
            next.method = HttpMethod::Get;
            next.body.clear();
            next.headers.retain(|(k, _)| {
                ![
                    "content-type",
                    "content-length",
                    "content-encoding",
                    "transfer-encoding",
                ]
                .iter()
                .any(|h| k.eq_ignore_ascii_case(h))
            });
        }
        // An explicit Host header names the old server.
        next.headers
            .retain(|(k, _)| !k.eq_ignore_ascii_case("host"));
        if !next.url.same_origin(&req.url) {
            if !next.body.is_empty() && !self.cross_origin_body {
                return Err(IpcError::Protocol(
                    "redirect would send the request body to another origin",
                ));
            }
            next.headers.retain(|(k, _)| {
                !is_sensitive(k) && !self.sensitive.iter().any(|s| k.eq_ignore_ascii_case(s))
            });
        }
        Ok(Some(next))
    }

    /// Sends the request, following redirects per policy, and buffers the body
    /// (at most [`crate::ipc::MAX_HTTP_BODY_BYTES`]).
    pub fn send(&self, req: &Request) -> Result<Response, IpcError> {
        let mut req = req.clone();
        let mut hops = 0u8;
        let deadline = Instant::now().checked_add(self.total_timeout);
        loop {
            let mut stream = self.connect(&req.url, deadline)?;
            let watchdog = stream.arm_deadline(deadline)?;
            let result = http_exchange(&mut stream, &self.wire(&req), &req.url.host_header());
            // A cut socket can look like the end of a body, so the clock has the last word.
            if stream.disarm_deadline(watchdog) || (result.is_err() && expired(deadline)) {
                return Err(timed_out());
            }
            let res = result?;
            match self.next_hop(&req, &res, hops)? {
                Some(next) => {
                    req = next;
                    hops += 1;
                }
                None => {
                    return Ok(Response {
                        url: req.url,
                        redirects: hops,
                        inner: res,
                    });
                }
            }
        }
    }

    /// Like [`Self::send`] but returns as soon as the response head arrives, with
    /// the body readable incrementally. Redirect bodies are discarded.
    pub fn open(&self, req: &Request) -> Result<StreamingResponse, IpcError> {
        let mut req = req.clone();
        let mut hops = 0u8;
        let deadline = Instant::now().checked_add(self.total_timeout);
        loop {
            let mut stream = self.connect(&req.url, deadline)?;
            let watchdog = stream.arm_deadline(deadline)?;
            // The body reader owns the stream, so the deadline is lifted through it below.
            let result = http_request_stream(stream, &self.wire(&req), &req.url.host_header());
            let (head, mut body) = match result {
                Ok(parts) => parts,
                Err(e) => {
                    let late = watchdog.is_some_and(super::Watchdog::disarm) || expired(deadline);
                    return Err(if late { timed_out() } else { e });
                }
            };
            if body.transport_mut().disarm_deadline(watchdog) {
                return Err(timed_out());
            }
            match self.next_hop(&req, &head, hops)? {
                Some(next) => {
                    req = next;
                    hops += 1;
                }
                None => {
                    return Ok(StreamingResponse {
                        url: req.url,
                        status: head.status,
                        reason: head.reason,
                        headers: head.headers,
                        body,
                    });
                }
            }
        }
    }

    /// GET `url` and buffer the response.
    pub fn get(&self, url: &str) -> Result<Response, IpcError> {
        self.send(&Request::get(url)?)
    }
}

fn expired(deadline: Option<Instant>) -> bool {
    deadline.is_some_and(|at| Instant::now() >= at)
}

fn timed_out() -> IpcError {
    IpcError::Io(io::ErrorKind::TimedOut.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Exercise HTTPS policy independently of whether the system TLS backend
    // can trust a local test CA. No socket is needed to decide a redirect.
    #[test]
    fn https_redirects_protect_the_original_origin() -> Result<(), IpcError> {
        let client =
            HttpsClient::new()
                .allow_plain_http(true)
                .with_redirects(RedirectPolicy::Follow {
                    max: 3,
                    same_host_only: false,
                });
        let req = Request::get("https://example.com/start")?
            .with_bearer("test")
            .with_header("Cookie", "a=b")
            .with_header("Proxy-Authorization", "test")
            .with_header("Accept", "text/plain");
        let follow = |location: &str| {
            let response = HttpResponse {
                status: 302,
                reason: String::new(),
                headers: vec![("Location".into(), location.into())],
                body: Vec::new(),
            };
            client.next_hop(&req, &response, 0)
        };
        assert!(matches!(
            follow("http://example.com/next"),
            Err(IpcError::Protocol("refusing https to http redirect"))
        ));
        let same = follow("/next")?.ok_or(IpcError::Protocol("missing same-origin hop"))?;
        assert_eq!(same.headers, req.headers);
        for url in ["https://other.example.com/", "https://example.com:8443/"] {
            let next = follow(url)?.ok_or(IpcError::Protocol("missing cross-origin hop"))?;
            assert_eq!(next.headers, [("Accept".into(), "text/plain".into())]);
        }
        Ok(())
    }
}
