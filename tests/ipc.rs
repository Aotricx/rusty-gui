//! Protocol vectors and isolated loopback tests for the blocking IPC toolkit.
use rusty_gui::ipc::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(5);
type Result<T = ()> = std::result::Result<T, IpcError>;

#[test]
fn json_round_trip() -> Result {
    let value =
        parse_json(r#" {"z":[null,true,-1.25e+2,"\uD83D\uDE80"],"a\"":"\\\/\b\f\n\r\t\u0000é"} "#)?;
    let array = value
        .get("z")
        .and_then(JsonValue::as_array)
        .ok_or(IpcError::Protocol("array"))?;
    assert_eq!(array[1].as_bool(), Some(true));
    assert_eq!(array[2].as_i64(), Some(-125));
    assert_eq!(array[3].as_str(), Some("🚀"));
    assert_eq!(
        value.get("z").and_then(|v| v.index(0)),
        Some(&JsonValue::Null)
    );
    assert_eq!(
        value.get("a\"").and_then(JsonValue::as_str),
        Some("\\/\u{8}\u{c}\n\r\t\0é")
    );
    for encoded in [to_json_string(&value), to_json_pretty(&value)] {
        assert_eq!(parse_json(&encoded)?, value);
    }
    assert!(to_json_string(&value).starts_with(r#"{"z":"#));
    assert!(to_json_pretty(&value).contains("\n  \"z\""));
    assert_eq!(JsonValue::Number(1.2).as_i64(), None);
    assert_eq!(JsonValue::Number(2f64.powi(63)).as_i64(), None);
    Ok(())
}

#[test]
fn json_bounds_and_syntax() {
    for bad in [
        "",
        "01",
        "-.2",
        "-",
        "1.",
        "1e",
        "2e+",
        "1e999",
        "+3",
        "NaN",
        "true false",
        "null\u{a0}",
        "[1,]",
        "{\"a\":1,}",
        "{a:1}",
        "[0 2]",
        "\"\n\"",
        r#""\x12""#,
        r#""\ud800""#,
        r#""\uDC00""#,
        r#""\ud800\uD800""#,
        r#""\u0éx""#,
    ] {
        assert!(parse_json(bad).is_err(), "{bad:?}");
    }
    assert_eq!(MAX_JSON_DEPTH, 128);
    let nested = |n| format!("{}0{}", "[".repeat(n), "]".repeat(n));
    assert!(parse_json(&nested(128)).is_ok());
    assert!(parse_json(&nested(129)).is_err());
    assert!(parse_json(&nested(100_000)).is_err());
}

#[test]
fn websocket_vector() -> Result {
    let key = "dGhlIHNhbXBsZSBub25jZQ==";
    assert_eq!(base64_decode(key)?, b"the sample nonce");
    assert_eq!(
        base64_encode(&sha1(
            format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()
        )),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
    assert_eq!(base64_encode(&sha1(b"abc")), "qZk+NkcGgWq6PiVxeFDCbJzQ2J0=");
    for n in 0..256 {
        let bytes: Vec<u8> = (0..n).map(|i| i as u8).collect();
        assert_eq!(base64_decode(&base64_encode(&bytes))?, bytes);
    }
    for bad in [
        "A", "a===", "AA=A", "AA==AA==", "AB==", "AAB=", "!!!!", "AAAA\n",
    ] {
        assert!(base64_decode(bad).is_err());
    }
    Ok(())
}

fn accept(listener: &TcpListener) -> Result<TcpStream> {
    let (stream, _) = listener.accept()?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    Ok(stream)
}

#[test]
fn http_live() -> Result {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let server = thread::spawn(move || -> Result {
        let mut s = accept(&listener)?;
        let req = read_http_request(&mut s)?;
        assert_eq!(req.method, HttpMethod::Get);
        assert_eq!(req.path, "/a");
        assert_eq!(req.header("connection"), Some("close"));
        s.write_all(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\ntRansfer-Encoding: Chunked\r\n\r\n2;foo=bar\r\ntr\r\n2\r\nue\r\n0\r\nX-T: v\r\n\r\n")?;
        let mut s = accept(&listener)?;
        let req = read_http_request(&mut s)?;
        assert_eq!(req.method, HttpMethod::Post);
        assert_eq!(req.json()?, JsonValue::Bool(true));
        write_http_response(&mut s, &HttpResponse::new(201, "Created", req.body))?;
        let mut s = accept(&listener)?;
        // Closing with unread request bytes can reset the connection before
        // the client sees the oversized Content-Length.
        read_http_request(&mut s)?;
        write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            MAX_HTTP_BODY_BYTES + 1
        )?;
        Ok(())
    });
    let get = HttpRequest::new(HttpMethod::Get, "/a");
    let res = http_request_tcp(addr, &get, TIMEOUT)?;
    assert_eq!(res.json()?, JsonValue::Bool(true));
    let mut post = HttpRequest::new(HttpMethod::Post, "/echo");
    post.body = res.body;
    let res = http_request_tcp(addr, &post, TIMEOUT)?;
    assert_eq!(res.status, 201);
    assert_eq!(res.header("content-length"), Some("4"));
    assert_eq!(res.body_str()?, "true");
    let oversized = http_request_tcp(addr, &get, TIMEOUT);
    assert!(
        matches!(oversized, Err(IpcError::Limit(_))),
        "{oversized:?}"
    );
    server.join().unwrap_or_else(|_| panic!("server failed"))
}

#[test]
fn http_framing() -> Result {
    let request = |extra: &str| {
        read_http_request(&mut format!("POST / HTTP/1.1\r\nHost: localhost\r\n{extra}").as_bytes())
    };
    for bad in [
        "Content-Length: 1\r\nContent-Length: 2\r\n\r\nab",
        "Content-Length: +1\r\n\r\na",
        "Transfer-Encoding: chunked\r\nContent-Length: 0\r\n\r\n0\r\n\r\n",
        "Transfer-Encoding: chunked\r\n\r\n1\r\nx!!0\r\n\r\n",
        "Foo : bar\r\n\r\n",
    ] {
        assert!(request(bad).is_err());
    }
    assert!(matches!(
        request(&format!("X: {}", "x".repeat(MAX_HTTP_HEADER_BYTES))),
        Err(IpcError::Limit(_))
    ));
    assert!(matches!(
        request(&format!(
            "Transfer-Encoding: chunked\r\n\r\n{:x}\r\n",
            MAX_HTTP_BODY_BYTES + 1
        )),
        Err(IpcError::Limit(_))
    ));
    assert_eq!(
        request("Transfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n\r\n")?.body,
        b"abc"
    );
    assert!(
        write_http_response(
            &mut Vec::new(),
            &HttpResponse::new(200, "OK\r\nX: bad", vec![])
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn ws_live() -> Result {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let server = thread::spawn(move || -> Result {
        let mut ws = WsConnection::accept(accept(&listener)?)?;
        for _ in 0..4 {
            let msg = ws.recv()?;
            ws.send(&msg)?;
        }
        // Fragment a UTF-8 scalar across frames with an intervening control frame.
        ws.get_mut()
            .write_all(&[1, 2, 0xf0, 0x9f, 0x89, 1, 42, 0x80, 2, 0x9a, 0x80])?;
        assert_eq!(ws.recv()?, WsMessage::Pong(vec![42]));
        assert_eq!(ws.recv()?, WsMessage::Close(Some((1000, "done".into()))));
        assert!(ws.send(&WsMessage::Text("late".into())).is_err());
        Ok(())
    });
    let mut ws = ws_client(addr)?;
    ws.get_mut().set_read_timeout(Some(TIMEOUT))?;
    for msg in [
        WsMessage::Text("hello".into()),
        WsMessage::Binary(vec![1; 125]),
        WsMessage::Binary(vec![2; 126]),
        WsMessage::Binary(vec![3; 70000]),
    ] {
        ws.send(&msg)?;
        assert_eq!(ws.recv()?, msg);
    }
    assert_eq!(ws.recv()?, WsMessage::Ping(vec![42]));
    assert_eq!(ws.recv()?, WsMessage::Text("🚀".into()));
    let close = WsMessage::Close(Some((1000, "done".into())));
    ws.send(&close)?;
    assert_eq!(ws.recv()?, close);
    server.join().unwrap_or_else(|_| panic!("server failed"))
}

#[test]
fn ws_invalid_upgrade_and_frames() -> Result {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let server = thread::spawn(move || -> Result {
        let mut s = accept(&listener)?;
        read_http_request(&mut s)?;
        s.write_all(b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: wrong\r\n\r\n")?;
        Ok(())
    });
    assert!(ws_client(addr).is_err());
    server.join().unwrap_or_else(|_| panic!("server failed"))?;
    for frame in [
        &[0x81, 0][..],
        &[0x80, 128],
        &[0x09, 128],
        &[0xc1, 128],
        &[0x82, 254, 0, 42],
        &[0x82, 255, 0, 0, 0, 1, 0, 0, 0, 0],
        &[0x81, 129, 0, 0, 0, 0, 255],
        &[0x88, 130, 0, 0, 0, 0, 3, 237],
    ] {
        let mut wire=b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: keep-alive, Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n".to_vec();
        wire.extend_from_slice(frame);
        let mut ws = WsConnection::accept(Wire::new(wire))?;
        assert!(
            matches!(ws.recv(), Err(IpcError::Protocol(_) | IpcError::Limit(_))),
            "{frame:?}"
        );
    }
    Ok(())
}

#[test]
fn rpc_wire() -> Result {
    let msg = RpcMessage::Request {
        id: JsonValue::String("a".into()),
        method: "x\ny".into(),
        params: JsonValue::Array(vec![]),
    };
    let mut wire = vec![];
    write_rpc_message(&mut wire, &msg)?;
    assert_eq!(wire.iter().filter(|b| **b == b'\n').count(), 1);
    assert_eq!(read_rpc_message(&mut wire.as_slice())?, msg);
    for bad in [
        "{}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"x\"}",
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null,\"error\":{}}\n",
    ] {
        assert!(read_rpc_message(&mut bad.as_bytes()).is_err());
    }
    assert!(matches!(
        read_rpc_message(&mut vec![b'x'; MAX_RPC_LINE_BYTES + 1].as_slice()),
        Err(IpcError::Limit(_))
    ));
    Ok(())
}

#[cfg(unix)]
#[test]
fn unix_rpc_runtime_and_http() -> Result {
    use rusty_gui::runtime::{ReactiveApp, RuntimeDriver, Task};
    use std::os::unix::net::{UnixListener, UnixStream};
    struct App(Vec<RpcMessage>);
    type Client = RpcClient<UnixStream>;
    impl ReactiveApp for App {
        type Message = (Client, Result<RpcMessage>);
        fn new() -> (Self, Task<Self::Message>) {
            (App(vec![]), Task::none())
        }
        fn update(&mut self, (client, msg): Self::Message) -> Task<Self::Message> {
            self.0.push(msg.unwrap_or_else(|err| panic!("{err}")));
            if self.0.len() < 2 {
                client.notification_task()
            } else {
                Task::none()
            }
        }
    }
    let path = std::env::temp_dir().join(format!("ipc-{}.sock", std::process::id()));
    let listener = UnixListener::bind(&path)?;
    let server = thread::spawn(move || -> Result {
        let (mut stream, _) = listener.accept()?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        let mut reader = std::io::BufReader::new(&stream);
        assert!(
            matches!(read_rpc_message(&mut reader)?,RpcMessage::Notification{method,..} if method=="start")
        );
        let RpcMessage::Request { id, method, .. } = read_rpc_message(&mut reader)? else {
            panic!("missing request")
        };
        assert_eq!(method, "add");
        let notice = |n| RpcMessage::Notification {
            method: "tick".into(),
            params: JsonValue::Array(vec![JsonValue::Number(n)]),
        };
        write_rpc_message(&mut stream, &notice(1.))?;
        write_rpc_message(
            &mut stream,
            &RpcMessage::Response {
                id,
                result: Some(JsonValue::Number(3.)),
                error: None,
            },
        )?;
        write_rpc_message(&mut stream, &notice(2.))?;
        let (mut stream, _) = listener.accept()?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        read_http_request(&mut stream)?;
        write_http_response(&mut stream, &HttpResponse::new(200, "OK", b"ok".to_vec()))
    });
    let stream = UnixStream::connect(&path)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    let mut client = RpcClient::new(stream);
    client.notify("start", JsonValue::Null)?;
    assert_eq!(
        client.call("add", parse_json("[1,2]")?)?,
        JsonValue::Number(3.)
    );
    let mut driver = RuntimeDriver::<App>::new();
    driver.submit_task(client.notification_task());
    assert!(driver.run_until(TIMEOUT, |app| app.0.len() == 2));
    for (idx, msg) in driver.app().0.iter().enumerate() {
        assert!(
            matches!(msg,RpcMessage::Notification{method,params} if method=="tick" && params.index(0)==Some(&JsonValue::Number((idx+1) as f64)))
        );
    }
    assert_eq!(
        http_request_unix(&path, &HttpRequest::new(HttpMethod::Get, "/"), TIMEOUT)?.body,
        b"ok"
    );
    std::fs::remove_file(path)?;
    server.join().unwrap_or_else(|_| panic!("server failed"))
}

struct Wire {
    input: std::io::Cursor<Vec<u8>>,
    output: Vec<u8>,
}
impl Wire {
    fn new(bytes: Vec<u8>) -> Self {
        Self {
            input: std::io::Cursor::new(bytes),
            output: vec![],
        }
    }
}
impl Read for Wire {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.input.read(b)
    }
}
impl Write for Wire {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.output.write(b)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn ws_client(addr: std::net::SocketAddr) -> Result<WsConnection<TcpStream>> {
    #[cfg(unix)]
    {
        WsConnection::connect_tcp(addr, "/socket", "localhost")
    }
    #[cfg(not(unix))]
    {
        WsConnection::connect_with_random(
            TcpStream::connect(addr)?,
            "/socket",
            "localhost",
            std::io::repeat(42),
        )
    }
}

#[test]
fn ws_mask_vector() -> Result {
    let stream=Wire::new(b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n".to_vec());
    let mut entropy = b"the sample nonce".to_vec();
    entropy.extend_from_slice(&[0x37, 0xfa, 0x21, 0x3d, 1, 2, 3, 4]);
    let mut ws =
        WsConnection::connect_with_random(stream, "/", "localhost", std::io::Cursor::new(entropy))?;
    ws.send(&WsMessage::Text("Hello".into()))?;
    ws.send(&WsMessage::Close(None))?;
    assert!(ws.get_mut().output.ends_with(&[
        0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58, 0x88, 0x80, 1, 2, 3, 4
    ]));
    Ok(())
}

#[test]
fn rpc_client_errors() {
    let call = |input: &str| {
        RpcClient::new(Wire::new(input.as_bytes().to_vec())).call("read", JsonValue::Null)
    };
    assert!(matches!(
        call("{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":-1,\"message\":\"bad\"}}\r\n"),
        Err(IpcError::Remote(_))
    ));
    assert!(matches!(
        call("{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":true}\n"),
        Err(IpcError::Protocol(_))
    ));
    assert!(matches!(
        call(&"{\"jsonrpc\":\"2.0\",\"method\":\"tick\"}\n".repeat(1025)),
        Err(IpcError::Limit(_))
    ));
}

#[test]
fn rpc_rejects_unrepresentable_output() -> Result {
    let deep = parse_json(&format!(
        "{}0{}",
        "[".repeat(MAX_JSON_DEPTH),
        "]".repeat(MAX_JSON_DEPTH)
    ))?;
    for value in [
        deep,
        JsonValue::Number(f64::NAN),
        JsonValue::String("x".repeat(MAX_RPC_LINE_BYTES)),
    ] {
        let mut wire = Vec::new();
        let res = RpcMessage::Response {
            id: JsonValue::Null,
            result: Some(value),
            error: None,
        };
        assert!(write_rpc_message(&mut wire, &res).is_err());
        assert!(wire.is_empty());
    }
    Ok(())
}

#[test]
fn http_eof_and_head() -> Result {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let server = thread::spawn(move || -> Result {
        let mut s = accept(&listener)?;
        assert_eq!(read_http_request(&mut s)?.method, HttpMethod::Head);
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 123\r\n\r\n")?;
        drop(s);
        let mut s = accept(&listener)?;
        read_http_request(&mut s)?;
        s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nend")?;
        Ok(())
    });
    assert!(
        http_request_tcp(addr, &HttpRequest::new(HttpMethod::Head, "/"), TIMEOUT)?
            .body
            .is_empty()
    );
    assert_eq!(
        http_request_tcp(addr, &HttpRequest::new(HttpMethod::Get, "/"), TIMEOUT)?.body,
        b"end"
    );
    server.join().unwrap_or_else(|_| panic!("server failed"))
}

/// A stream that plays `input` (`None` is a read that times out) and records each write.
#[derive(Default)]
struct Scripted {
    input: std::collections::VecDeque<Option<Vec<u8>>>,
    writes: Vec<Vec<u8>>,
}

impl Read for Scripted {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let Some(next) = self.input.pop_front() else {
            return Ok(0);
        };
        let Some(mut bytes) = next else {
            return Err(std::io::ErrorKind::TimedOut.into());
        };
        let n = out.len().min(bytes.len());
        out[..n].copy_from_slice(&bytes[..n]);
        if n < bytes.len() {
            self.input.push_front(Some(bytes.split_off(n)));
        }
        Ok(n)
    }
}

impl Write for Scripted {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.writes.push(bytes.to_vec());
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn upgrade_request(extra: &str) -> Vec<u8> {
    format!(
        "GET /s HTTP/1.1\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{extra}\r\n"
    )
    .into_bytes()
}

#[test]
fn ws_read_timeouts_keep_the_connection_and_frames_go_out_whole() -> Result {
    let mut stream = Scripted::default();
    stream.input.push_back(Some(upgrade_request("Host: h\r\n")));
    // A masked "hi" with a timeout inside the header, the mask and the payload.
    let frame = [0x81, 0x82, 1, 2, 3, 4, b'h' ^ 1, b'i' ^ 2];
    for part in [&frame[..1], &frame[1..4], &frame[4..7], &frame[7..]] {
        stream.input.push_back(None);
        stream.input.push_back(Some(part.to_vec()));
    }
    let mut ws = WsConnection::accept(stream)?;
    let mut timeouts = 0;
    let message = loop {
        match ws.recv() {
            Ok(message) => break message,
            Err(IpcError::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut => timeouts += 1,
            Err(e) => return Err(e),
        }
        assert!(timeouts < 10);
        ws.send(&WsMessage::Text("still here".into()))?;
    };
    assert_eq!(message, WsMessage::Text("hi".into()));
    assert!(timeouts >= 4);
    let before = ws.get_mut().writes.len();
    ws.send(&WsMessage::Binary(vec![7; 70_000]))?;
    assert_eq!(ws.get_mut().writes.len(), before + 1, "one write per frame");
    assert_eq!(ws.get_mut().writes[before].len(), 70_010);
    Ok(())
}

#[test]
fn ws_origin_policy_answers_403_to_strangers() {
    let policy = OriginPolicy::new()
        .allow_origin("https://app.example.com/")
        .allow_host("relay.example.com");
    let accept = |headers: &str, policy: &OriginPolicy| {
        let mut stream = Scripted::default();
        stream.input.push_back(Some(upgrade_request(headers)));
        let result = WsConnection::accept_from(&mut stream, policy).map(drop);
        let reply = String::from_utf8_lossy(&stream.writes.concat()).into_owned();
        (result, reply)
    };
    let good = "Host: Relay.example.com\r\nOrigin: https://app.example.com\r\n";
    let (result, reply) = accept(good, &policy);
    assert!(
        result.is_ok() && reply.starts_with("HTTP/1.1 101"),
        "{reply}"
    );
    for headers in [
        "Host: relay.example.com\r\nOrigin: https://evil.example\r\n",
        "Host: relay.example.com\r\nOrigin: null\r\n",
        "Host: relay.example.com\r\n",
        "Host: rebound.example\r\nOrigin: https://app.example.com\r\n",
        "Host: relay.example.com\r\nOrigin: https://app.example.com\r\nOrigin: https://evil.example\r\n",
    ] {
        let (result, reply) = accept(headers, &policy);
        assert!(result.is_err(), "{headers:?}");
        assert!(reply.starts_with("HTTP/1.1 403"), "{headers:?}: {reply}");
    }
    assert!(accept(good, &OriginPolicy::new()).0.is_err());
    let programs = policy.allow_missing_origin();
    assert!(accept("Host: relay.example.com\r\n", &programs).0.is_ok());
}

#[test]
fn ws_client_reports_the_refusing_status() {
    for status in [401, 403, 429] {
        let mut stream = Scripted::default();
        stream.input.push_back(Some(
            format!("HTTP/1.1 {status} No\r\nContent-Length: 2\r\n\r\nno").into_bytes(),
        ));
        let err = WsConnection::connect_with_random(stream, "/", "h", std::io::repeat(1))
            .map(drop)
            .expect_err("refused");
        assert_eq!(err.upgrade_status(), Some(status), "{err}");
    }
    assert_eq!(IpcError::Protocol("other").upgrade_status(), None);
}

#[test]
fn json_caps_the_number_of_values() {
    let text = |n: usize| format!("[{}0]", "0,".repeat(n));
    assert!(parse_json(&text(1000)).is_ok());
    assert!(matches!(
        parse_json(&text(MAX_JSON_VALUES)),
        Err(IpcError::Limit(_))
    ));
}

/// Sends its bytes one at a time, 20 ms apart, and swallows what is written.
struct Drip(std::vec::IntoIter<u8>);

impl Read for Drip {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        thread::sleep(Duration::from_millis(20));
        match (self.0.next(), out.first_mut()) {
            (Some(byte), Some(slot)) => {
                *slot = byte;
                Ok(1)
            }
            _ => Ok(0),
        }
    }
}

impl Write for Drip {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn timed_out<T>(result: &Result<T>) -> bool {
    matches!(result, Err(IpcError::Io(e)) if matches!(
        e.kind(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
    ))
}

#[test]
fn ws_handshake_has_a_total_time_limit() {
    let policy = OriginPolicy::new()
        .allow_origin("https://app.example.com")
        .allow_host("h")
        .with_handshake_timeout(Duration::from_millis(200));
    // Well over the limit in total, though every byte is prompt.
    let request = upgrade_request("Host: h\r\nOrigin: https://app.example.com\r\n");
    let result = WsConnection::accept_from(Drip(request.into_iter()), &policy).map(drop);
    assert!(timed_out(&result), "{result:?}");
}

#[test]
fn ws_accept_tcp_bounds_a_silent_peer() -> Result {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let _silent = TcpStream::connect(listener.local_addr()?)?;
    let (stream, _) = listener.accept()?;
    let policy = OriginPolicy::new().with_handshake_timeout(Duration::from_millis(200));
    let started = std::time::Instant::now();
    let result = WsConnection::accept_tcp(stream, &policy).map(drop);
    assert!(timed_out(&result), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(5));
    Ok(())
}

#[test]
fn one_shot_requests_cannot_be_held_by_a_dripping_server() -> Result {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    let server = thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let _ = read_http_request(&mut stream);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nX-Slow: ");
        for _ in 0..150 {
            thread::sleep(Duration::from_millis(50));
            if stream.write_all(b"a").is_err() {
                break;
            }
        }
    });
    let request = HttpRequest::new(HttpMethod::Get, "/");
    let started = std::time::Instant::now();
    let result = http_request_tcp(address, &request, Duration::from_millis(200));
    assert!(timed_out(&result), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(5));
    server.join().unwrap_or_else(|_| panic!("server failed"));
    Ok(())
}
