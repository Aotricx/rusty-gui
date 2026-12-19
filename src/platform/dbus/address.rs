//! D-Bus address parsing and connecting.
use super::{Error, Result};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

/// Where a `unix:` transport address points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnixTarget {
    /// Filesystem socket (`unix:path=`).
    Path(PathBuf),
    /// Linux abstract socket (`unix:abstract=`), name without the leading NUL.
    Abstract(Vec<u8>),
}

/// One parsed `transport:key=value,...` address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// Socket target.
    pub target: UnixTarget,
    /// Optional server GUID.
    pub guid: Option<String>,
}

fn unescape(s: &str) -> Result<Vec<u8>> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = b
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            match hex {
                Some(v) => out.push(v),
                None => return Err(Error::Address("bad percent escape".into())),
            }
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Ok(out)
}

impl Address {
    /// Parses a single address such as `unix:path=/run/user/1000/bus,guid=abc`.
    pub fn parse(text: &str) -> Result<Self> {
        let Some(rest) = text.strip_prefix("unix:") else {
            return Err(Error::Address(format!("unsupported transport in {text:?}")));
        };
        let (mut path, mut abs, mut guid) = (None, None, None);
        for pair in rest.split(',').filter(|p| !p.is_empty()) {
            let Some((k, v)) = pair.split_once('=') else {
                return Err(Error::Address(format!("bad key/value {pair:?}")));
            };
            match k {
                "path" => path = Some(unescape(v)?),
                "abstract" => abs = Some(unescape(v)?),
                "guid" => guid = Some(v.to_owned()),
                _ => {}
            }
        }
        let target = match (path, abs) {
            (Some(p), None) => {
                let s =
                    String::from_utf8(p).map_err(|_| Error::Address("path not UTF-8".into()))?;
                UnixTarget::Path(PathBuf::from(s))
            }
            (None, Some(a)) => UnixTarget::Abstract(a),
            _ => {
                return Err(Error::Address(
                    "need exactly one of path= or abstract=".into(),
                ));
            }
        };
        Ok(Self { target, guid })
    }

    /// Connects a blocking stream to this address.
    pub fn connect(&self) -> Result<UnixStream> {
        match &self.target {
            UnixTarget::Path(p) => Ok(UnixStream::connect(p)?),
            UnixTarget::Abstract(name) => connect_abstract(name),
        }
    }
}

#[cfg(target_os = "linux")]
fn connect_abstract(name: &[u8]) -> Result<UnixStream> {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::SocketAddr;
    let addr = SocketAddr::from_abstract_name(name)?;
    Ok(UnixStream::connect_addr(&addr)?)
}

#[cfg(not(target_os = "linux"))]
fn connect_abstract(_name: &[u8]) -> Result<UnixStream> {
    Err(Error::Address("abstract sockets require Linux".into()))
}

/// Parses a `;`-separated address list, skipping unsupported transports. Fails if none is usable.
pub fn parse_address_list(list: &str) -> Result<Vec<Address>> {
    let out: Vec<Address> = list
        .split(';')
        .filter(|s| !s.trim().is_empty())
        .filter_map(|s| Address::parse(s.trim()).ok())
        .collect();
    if out.is_empty() {
        Err(Error::Address(format!("no usable address in {list:?}")))
    } else {
        Ok(out)
    }
}

/// The session bus address from `DBUS_SESSION_BUS_ADDRESS`, falling back to
/// `$XDG_RUNTIME_DIR/bus`.
#[must_use]
pub fn session_bus_address() -> Option<String> {
    if let Some(v) = std::env::var_os("DBUS_SESSION_BUS_ADDRESS") {
        let v = v.to_string_lossy().into_owned();
        if !v.is_empty() {
            return Some(v);
        }
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    let path = PathBuf::from(dir).join("bus");
    path.exists()
        .then(|| format!("unix:path={}", path.display()))
}
