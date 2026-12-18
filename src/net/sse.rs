//! Server-Sent Events (the WHATWG `text/event-stream` format) over any reader.
//!
//! [`SseReader`] parses events from a byte stream; [`SseStream`] opens one over
//! HTTPS with the right request headers and status checks. Reconnection is left
//! to the caller: [`SseStream::last_event_id`] and [`SseStream::retry`] carry the
//! state needed to resume.
use super::https::{HttpsClient, Request, StreamingResponse};
use crate::ipc::IpcError;
use std::io::{self, BufRead, BufReader, Read};
use std::time::Duration;

/// Maximum bytes of one line and of one event's data.
pub const MAX_SSE_EVENT_BYTES: usize = 4 * 1024 * 1024;

/// One dispatched event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    /// Event type; `message` when the stream did not name one.
    pub event: String,
    /// Data lines joined with `\n`.
    pub data: String,
    /// The last event id in effect when this event was dispatched.
    pub id: Option<String>,
}

/// Incremental `text/event-stream` parser.
pub struct SseReader<R: Read> {
    reader: BufReader<R>,
    last_id: Option<String>,
    retry: Option<Duration>,
    first: bool,
    // A bare CR ends a line and a following LF belongs to it.
    skip_lf: bool,
}

impl<R: Read> SseReader<R> {
    /// Wraps a reader positioned at the start of the stream.
    pub fn new(reader: R) -> Self {
        Self {
            reader: BufReader::new(reader),
            last_id: None,
            retry: None,
            first: true,
            skip_lf: false,
        }
    }

    /// The most recent `id:` value seen (send it as `Last-Event-ID` on reconnect).
    pub fn last_event_id(&self) -> Option<&str> {
        self.last_id.as_deref()
    }

    /// The most recent `retry:` hint from the server.
    pub fn retry(&self) -> Option<Duration> {
        self.retry
    }

    fn read_line(&mut self) -> io::Result<Option<String>> {
        let mut line = Vec::new();
        loop {
            let buf = self.reader.fill_buf()?;
            if buf.is_empty() {
                return Ok(if line.is_empty() {
                    None
                } else {
                    Some(String::from_utf8_lossy(&line).into_owned())
                });
            }
            let mut used = 0;
            let mut done = false;
            for &b in buf {
                used += 1;
                if self.skip_lf {
                    self.skip_lf = false;
                    if b == b'\n' {
                        continue;
                    }
                }
                match b {
                    b'\n' => {
                        done = true;
                        break;
                    }
                    b'\r' => {
                        self.skip_lf = true;
                        done = true;
                        break;
                    }
                    _ => line.push(b),
                }
                if line.len() > MAX_SSE_EVENT_BYTES {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "SSE line too long",
                    ));
                }
            }
            self.reader.consume(used);
            if done {
                return Ok(Some(String::from_utf8_lossy(&line).into_owned()));
            }
        }
    }

    /// Reads the next event, or `None` at the end of the stream. A trailing event
    /// that was not terminated by a blank line is discarded, as the specification requires.
    pub fn next_event(&mut self) -> io::Result<Option<SseEvent>> {
        let mut event = String::new();
        let mut data = String::new();
        let mut has_data = false;
        loop {
            let Some(mut line) = self.read_line()? else {
                return Ok(None);
            };
            if self.first {
                self.first = false;
                if let Some(stripped) = line.strip_prefix('\u{feff}') {
                    line = stripped.to_owned();
                }
            }
            if line.is_empty() {
                if has_data {
                    if data.ends_with('\n') {
                        data.pop();
                    }
                    return Ok(Some(SseEvent {
                        event: if event.is_empty() {
                            "message".into()
                        } else {
                            event
                        },
                        data,
                        id: self.last_id.clone(),
                    }));
                }
                event.clear();
                data.clear();
                continue;
            }
            if line.starts_with(':') {
                continue;
            }
            let (field, value) = match line.split_once(':') {
                Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
                None => (line.as_str(), ""),
            };
            match field {
                "event" => event = value.to_owned(),
                "data" => {
                    if data.len() + value.len() + 1 > MAX_SSE_EVENT_BYTES {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "SSE event too large",
                        ));
                    }
                    data.push_str(value);
                    data.push('\n');
                    has_data = true;
                }
                "id" if !value.contains('\0') => self.last_id = Some(value.to_owned()),
                "retry" if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => {
                    if let Ok(ms) = value.parse::<u64>() {
                        self.retry = Some(Duration::from_millis(ms));
                    }
                }
                _ => {}
            }
        }
    }
}

impl<R: Read> Iterator for SseReader<R> {
    type Item = io::Result<SseEvent>;
    fn next(&mut self) -> Option<Self::Item> {
        self.next_event().transpose()
    }
}

/// An open event stream from a server.
pub struct SseStream {
    reader: SseReader<StreamingResponse>,
}

impl SseStream {
    /// Opens `request` with `Accept: text/event-stream` (and `Last-Event-ID` when
    /// given). Requires status 200 and a `text/event-stream` content type.
    /// Redirects follow the client's policy. The client's timeout is the idle limit:
    /// use a value longer than the server's keep-alive interval.
    pub fn open(
        client: &HttpsClient,
        request: Request,
        last_event_id: Option<&str>,
    ) -> Result<Self, IpcError> {
        let mut request = request
            .with_header("Accept", "text/event-stream")
            .with_header("Cache-Control", "no-cache");
        if let Some(id) = last_event_id {
            request = request.with_header("Last-Event-ID", id);
        }
        let response = client.open(&request)?;
        if response.status != 200 {
            return Err(IpcError::Protocol("event stream status is not 200"));
        }
        let ok = response.header("Content-Type").is_some_and(|v| {
            v.split(';')
                .next()
                .is_some_and(|m| m.trim().eq_ignore_ascii_case("text/event-stream"))
        });
        if !ok {
            return Err(IpcError::Protocol("response is not text/event-stream"));
        }
        let mut reader = SseReader::new(response);
        reader.last_id = last_event_id.map(str::to_owned);
        Ok(Self { reader })
    }

    /// Reads the next event; `None` when the server ended the stream.
    pub fn next_event(&mut self) -> io::Result<Option<SseEvent>> {
        self.reader.next_event()
    }

    /// The `Last-Event-ID` to present when reconnecting.
    pub fn last_event_id(&self) -> Option<&str> {
        self.reader.last_event_id()
    }

    /// The server's reconnection delay hint.
    pub fn retry(&self) -> Option<Duration> {
        self.reader.retry()
    }
}

impl Iterator for SseStream {
    type Item = io::Result<SseEvent>;
    fn next(&mut self) -> Option<Self::Item> {
        self.next_event().transpose()
    }
}
