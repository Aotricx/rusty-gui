//! SASL `EXTERNAL` authentication (client and, for tests and fakes, server side).
use super::{Error, Result};

unsafe extern "C" {
    fn getuid() -> u32;
}

/// Real user id of this process.
#[must_use]
pub fn current_uid() -> u32 {
    // SAFETY: getuid has no preconditions and cannot fail.
    unsafe { getuid() }
}

/// Lower-case hex encoding.
#[must_use]
pub fn hex_encode(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

/// Decodes hex (either case); `None` on odd length or bad digits.
#[must_use]
pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    s.as_bytes()
        .chunks(2)
        .map(|c| {
            let t = std::str::from_utf8(c).ok()?;
            u8::from_str_radix(t, 16).ok()
        })
        .collect()
}

/// What the caller should do after feeding a line to an authenticator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthProgress {
    /// Send these bytes and keep reading lines.
    Send(Vec<u8>),
    /// Authentication finished; send the bytes (if any) and switch to message mode. The
    /// payload is the server GUID for clients.
    Done(Vec<u8>, String),
}

/// Client state machine for `EXTERNAL` auth.
#[derive(Debug)]
pub struct ClientAuth {
    uid: u32,
}

impl ClientAuth {
    /// Authenticates as `uid`.
    #[must_use]
    pub fn new(uid: u32) -> Self {
        Self { uid }
    }

    /// Initial bytes: the NUL credentials byte plus the `AUTH` line.
    #[must_use]
    pub fn start(&self) -> Vec<u8> {
        let mut out = vec![0u8];
        out.extend_from_slice(
            format!(
                "AUTH EXTERNAL {}\r\n",
                hex_encode(self.uid.to_string().as_bytes())
            )
            .as_bytes(),
        );
        out
    }

    /// Handles one server line (without CRLF).
    pub fn feed(&mut self, line: &str) -> Result<AuthProgress> {
        if let Some(guid) = line.strip_prefix("OK") {
            return Ok(AuthProgress::Done(
                b"BEGIN\r\n".to_vec(),
                guid.trim().to_owned(),
            ));
        }
        if line.starts_with("REJECTED") || line.starts_with("ERROR") {
            return Err(Error::Auth(line.to_owned()));
        }
        if line.starts_with("DATA") {
            return Ok(AuthProgress::Send(b"DATA\r\n".to_vec()));
        }
        Err(Error::Auth(format!("unexpected server line {line:?}")))
    }
}

/// Server-side `EXTERNAL` handler used by in-process fake buses.
#[derive(Debug)]
pub struct ServerAuth {
    uid: u32,
    guid: String,
    got_nul: bool,
    authed: bool,
}

impl ServerAuth {
    /// Accepts clients that claim `uid`.
    #[must_use]
    pub fn new(uid: u32, guid: &str) -> Self {
        Self {
            uid,
            guid: guid.to_owned(),
            got_nul: false,
            authed: false,
        }
    }

    /// Notes the leading credentials byte.
    pub fn credentials_byte(&mut self, byte: u8) -> Result<()> {
        if byte != 0 {
            return Err(Error::Auth("first byte must be NUL".into()));
        }
        self.got_nul = true;
        Ok(())
    }

    /// Handles one client line. `BEGIN` completes authentication.
    pub fn feed(&mut self, line: &str) -> Result<AuthProgress> {
        if !self.got_nul {
            return Err(Error::Auth("missing credentials byte".into()));
        }
        if line == "BEGIN" {
            return if self.authed {
                Ok(AuthProgress::Done(Vec::new(), self.guid.clone()))
            } else {
                Err(Error::Auth("BEGIN before AUTH".into()))
            };
        }
        if let Some(rest) = line.strip_prefix("AUTH EXTERNAL") {
            let claimed = hex_decode(rest.trim())
                .and_then(|b| String::from_utf8(b).ok())
                .and_then(|s| s.parse::<u32>().ok());
            if claimed == Some(self.uid) {
                self.authed = true;
                return Ok(AuthProgress::Send(
                    format!("OK {}\r\n", self.guid).into_bytes(),
                ));
            }
            return Ok(AuthProgress::Send(b"REJECTED EXTERNAL\r\n".to_vec()));
        }
        if line.starts_with("AUTH") {
            return Ok(AuthProgress::Send(b"REJECTED EXTERNAL\r\n".to_vec()));
        }
        Ok(AuthProgress::Send(b"ERROR \"Unsupported\"\r\n".to_vec()))
    }
}
