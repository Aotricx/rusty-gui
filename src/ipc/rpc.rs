//! JSON-RPC 2.0 over newline-delimited JSON (one message per line, no batches).
//! A client has one outstanding request and buffers intervening notifications.
//! Set transport timeouts before use. Reconnect after I/O or protocol errors.
use super::{IpcError, JsonValue, json::Encoder, parse_json};
use crate::runtime::Task;
use IpcError::{Limit, Protocol};
use JsonValue::{Null, Number, Object};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};

/// Maximum frame length including the line terminator. The same byte budget
/// applies to all notifications queued during calls, with at most 1024 entries.
pub const MAX_RPC_LINE_BYTES: usize = 1024 * 1024;
const MAX_NOTIFICATIONS: usize = 1024;
const MAX_ID: u64 = (1 << 53) - 1;

/// A single JSON-RPC 2.0 envelope. Use [`JsonValue::Null`] for absent params.
#[derive(Debug, Clone, PartialEq)]
pub enum RpcMessage {
    /// Invocation expecting one response.
    Request {
        /// String, number or null correlation identifier.
        id: JsonValue,
        /// Operation name.
        method: String,
        /// Positional array or named object, if present.
        params: JsonValue,
    },
    /// Success or failure for one request. Exactly one payload is present.
    Response {
        /// Echoed request identifier.
        id: JsonValue,
        /// Success payload, including explicit JSON null.
        result: Option<JsonValue>,
        /// Error object containing integer code, string message and optional data.
        error: Option<JsonValue>,
    },
    /// Invocation without a response.
    Notification {
        /// Event or operation name.
        method: String,
        /// Positional array or named object, if present.
        params: JsonValue,
    },
}

fn validate_id(id: &JsonValue) -> Result<(), IpcError> {
    match id {
        JsonValue::String(_) | Null => Ok(()),
        Number(n) if n.is_finite() && n.abs() <= MAX_ID as f64 => Ok(()),
        _ => Err(Protocol("invalid JSON-RPC identifier")),
    }
}
fn validate_response(
    result: Option<&JsonValue>,
    error: Option<&JsonValue>,
) -> Result<(), IpcError> {
    match (result, error) {
        (Some(_), None) => Ok(()),
        (None, Some(err))
            if err.get("code").and_then(JsonValue::as_i64).is_some()
                && err.get("message").and_then(JsonValue::as_str).is_some() =>
        {
            Ok(())
        }
        _ => Err(Protocol("invalid JSON-RPC response")),
    }
}

fn validate_params(params: &JsonValue) -> Result<(), IpcError> {
    if matches!(params, Null | Object(_) | JsonValue::Array(_)) {
        Ok(())
    } else {
        Err(Protocol("invalid JSON-RPC params"))
    }
}

impl RpcMessage {
    fn decode(value: JsonValue) -> Result<Self, IpcError> {
        let Object(fields) = value else {
            return Err(Protocol("expected JSON-RPC object"));
        };
        let (mut version, mut id, mut method, mut params, mut result, mut error) =
            (None, None, None, None, None, None);
        for (k, v) in fields {
            let slot = match k.as_str() {
                "jsonrpc" => &mut version,
                "id" => &mut id,
                "method" => &mut method,
                "params" => &mut params,
                "result" => &mut result,
                "error" => &mut error,
                _ => continue,
            };
            if slot.replace(v).is_some() {
                return Err(Protocol("duplicate JSON-RPC field"));
            }
        }
        if version.as_ref().and_then(JsonValue::as_str) != Some("2.0") {
            return Err(Protocol("expected JSON-RPC 2.0"));
        }
        if let Some(key) = &id {
            validate_id(key)?;
        }
        match method {
            Some(JsonValue::String(method)) if result.is_none() && error.is_none() => {
                let params = params.unwrap_or(Null);
                validate_params(&params)?;
                Ok(if let Some(id) = id {
                    Self::Request { id, method, params }
                } else {
                    Self::Notification { method, params }
                })
            }
            None if params.is_none() => {
                let id = id.ok_or(Protocol("missing JSON-RPC id"))?;
                validate_response(result.as_ref(), error.as_ref())?;
                Ok(Self::Response { id, result, error })
            }
            _ => Err(Protocol("invalid JSON-RPC envelope")),
        }
    }

    fn encode(&self) -> Result<String, IpcError> {
        let mut line = Encoder::bounded(MAX_RPC_LINE_BYTES);
        line.raw("{\"jsonrpc\":\"2.0\"")?;
        if let Self::Request { id, .. } | Self::Response { id, .. } = self {
            validate_id(id)?;
            line.raw(",\"id\":")?;
            line.value(id, 1)?;
        }
        match self {
            Self::Request { method, params, .. } | Self::Notification { method, params } => {
                validate_params(params)?;
                line.raw(",\"method\":")?;
                line.quote(method)?;
                if *params != Null {
                    line.raw(",\"params\":")?;
                    line.value(params, 1)?;
                }
            }
            Self::Response { result, error, .. } => {
                validate_response(result.as_ref(), error.as_ref())?;
                if let Some(v) = result {
                    line.raw(",\"result\":")?;
                    line.value(v, 1)?;
                }
                if let Some(e) = error {
                    line.raw(",\"error\":")?;
                    line.value(e, 1)?;
                }
            }
        }
        line.raw("}\n")?;
        Ok(line.finish())
    }
}

fn frame(reader: &mut impl BufRead) -> Result<(RpcMessage, usize), IpcError> {
    let mut bytes = Vec::new();
    let n = reader
        .take(MAX_RPC_LINE_BYTES as u64 + 1)
        .read_until(b'\n', &mut bytes)?;
    if n > MAX_RPC_LINE_BYTES {
        return Err(Limit("JSON-RPC line"));
    }
    if bytes.pop() != Some(b'\n') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "missing JSON-RPC line terminator",
        )
        .into());
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    if bytes.contains(&b'\r') {
        return Err(Protocol("unexpected CR in NDJSON"));
    }
    let s = std::str::from_utf8(&bytes).map_err(|_| Protocol("invalid JSON-RPC UTF-8"))?;
    Ok((RpcMessage::decode(parse_json(s)?)?, n))
}

/// Reads a bounded LF or CRLF terminated message. Retain the same buffered
/// reader across calls so any prefetched frames remain available.
pub fn read_rpc_message(reader: &mut impl BufRead) -> Result<RpcMessage, IpcError> {
    Ok(frame(reader)?.0)
}

/// Writes one compact JSON-RPC envelope, its newline, and flushes.
pub fn write_rpc_message(writer: &mut impl Write, message: &RpcMessage) -> Result<(), IpcError> {
    let line = message.encode()?;
    writer.write_all(line.as_bytes())?;
    writer.flush()?;
    Ok(())
}

/// Synchronous single-flight client over any bidirectional byte stream.
pub struct RpcClient<S: Read + Write> {
    reader: BufReader<S>,
    next: u64,
    pending: VecDeque<(RpcMessage, usize)>,
    queued_bytes: usize,
}

impl<S: Read + Write> RpcClient<S> {
    /// Takes ownership of a connected transport.
    pub fn new(stream: S) -> Self {
        Self {
            reader: BufReader::new(stream),
            next: 1,
            pending: VecDeque::new(),
            queued_bytes: 0,
        }
    }

    /// Sends a notification without waiting for a response.
    pub fn notify(&mut self, method: &str, params: JsonValue) -> Result<(), IpcError> {
        write_rpc_message(
            self.reader.get_mut(),
            &RpcMessage::Notification {
                method: method.into(),
                params,
            },
        )
    }

    /// Sends a request and waits for its matching response, queuing notifications
    /// in order. A peer-reported failure returns [`IpcError::Remote`].
    pub fn call(&mut self, method: &str, params: JsonValue) -> Result<JsonValue, IpcError> {
        if self.next > MAX_ID {
            return Err(Limit("JSON-RPC request ids"));
        }
        let id = Number(self.next as f64);
        self.next += 1;
        write_rpc_message(
            self.reader.get_mut(),
            &RpcMessage::Request {
                id: id.clone(),
                method: method.into(),
                params,
            },
        )?;
        loop {
            let (msg, n) = frame(&mut self.reader)?;
            match msg {
                RpcMessage::Notification { .. } => {
                    if self.pending.len() >= MAX_NOTIFICATIONS
                        || self.queued_bytes + n > MAX_RPC_LINE_BYTES
                    {
                        return Err(Limit("JSON-RPC notifications"));
                    }
                    self.queued_bytes += n;
                    self.pending.push_back((msg, n));
                }
                RpcMessage::Response {
                    id: key,
                    result: Some(v),
                    ..
                } if key == id => return Ok(v),
                RpcMessage::Response {
                    id: key,
                    error: Some(e),
                    ..
                } if key == id => return Err(IpcError::Remote(e)),
                _ => return Err(Protocol("unexpected JSON-RPC message or id")),
            }
        }
    }

    /// Retrieves the oldest queued notification or blocks for the next one.
    pub fn recv_notification(&mut self) -> Result<RpcMessage, IpcError> {
        if let Some((msg, n)) = self.pending.pop_front() {
            self.queued_bytes -= n;
            return Ok(msg);
        }
        let msg = read_rpc_message(&mut self.reader)?;
        if !matches!(msg, RpcMessage::Notification { .. }) {
            return Err(Protocol("expected notification"));
        }
        Ok(msg)
    }

    /// Receives one notification on the runtime blocking pool and returns
    /// ownership alongside the result. Re-submit from update after success for
    /// backpressure. Configure a read timeout: abort cannot interrupt an OS read.
    pub fn notification_task(mut self) -> Task<(Self, Result<RpcMessage, IpcError>)>
    where
        S: Send + 'static,
    {
        Task::blocking(move || {
            let next = self.recv_notification();
            (self, next)
        })
    }
}
