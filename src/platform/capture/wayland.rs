//! Wayland capture through the `org.freedesktop.portal.Screenshot` portal.
//!
//! Wayland lets no client read other clients' pixels, so the compositor's portal takes the
//! picture and names the file. The portal captures the whole desktop in one image; its pixel
//! grid is treated as points (scale 1). Displays and single windows cannot be selected
//! without a screencast session, so they report [`CaptureError::Unavailable`].

use super::{CaptureError, CaptureTarget, crop};
use crate::geometry::Rect;
use crate::paint::Pixmap;
use crate::platform::dbus::{Connection, DbusError, Message, Value};
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// Largest screenshot file read back.
const MAX_FILE: u64 = 256 * 1024 * 1024;

/// A portal signal: its sender and body.
type Signal = (Option<String>, Vec<Value>);

/// Whether this is a Wayland session with no X11 server to fall back on.
pub(super) fn wayland_only() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some() && std::env::var_os("DISPLAY").is_none()
}

pub(super) fn capture(target: &CaptureTarget) -> Result<Pixmap, CaptureError> {
    let shot = screenshot()?;
    match target {
        CaptureTarget::Screen => Ok(shot),
        CaptureTarget::Region(r) => {
            let desktop = Rect::new(0.0, 0.0, shot.width as f32, shot.height as f32);
            let area = r.intersection(&desktop).ok_or(CaptureError::NotFound)?;
            if area.width <= 0.0 || area.height <= 0.0 {
                return Err(CaptureError::NotFound);
            }
            Ok(crop(&shot, area, 1.0))
        }
        CaptureTarget::Display(_) | CaptureTarget::Window(_) => Err(CaptureError::Unavailable(
            "a Wayland session captures only the whole screen".into(),
        )),
    }
}

fn screenshot() -> Result<Pixmap, CaptureError> {
    let conn = Connection::session().map_err(|e| CaptureError::Unavailable(e.to_string()))?;
    // Unique per request, so concurrent captures do not receive each other's answers.
    static REQUESTS: AtomicU64 = AtomicU64::new(0);
    let token = format!(
        "rusty_gui_{}_{}",
        std::process::id(),
        REQUESTS.fetch_add(1, Ordering::Relaxed)
    );
    // The portal answers on a request object whose path is derived from our bus name.
    let request = format!(
        "/org/freedesktop/portal/desktop/request/{}/{token}",
        conn.unique_name().trim_start_matches(':').replace('.', "_")
    );
    let (tx, rx) = mpsc::channel();
    let wanted = request.clone();
    conn.on_signal(Arc::new(move |m: &Message| {
        if m.member.as_deref() == Some("Response") && m.path.as_deref() == Some(wanted.as_str()) {
            let _ = tx.send((m.sender.clone(), m.body.clone()));
        }
    }));
    conn.add_match(&format!(
        "type='signal',interface='org.freedesktop.portal.Request',member='Response',path='{request}'"
    ))
    .map_err(|e| CaptureError::Failed(e.to_string()))?;
    let reply = conn
        .call_method(
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Screenshot",
            "Screenshot",
            vec![
                Value::str(""),
                Value::props(vec![
                    ("handle_token", Value::str(token)),
                    ("interactive", Value::Bool(false)),
                ]),
            ],
            Duration::from_secs(10),
        )
        .map_err(|e| match e {
            DbusError::Remote { name, message } => {
                CaptureError::Unavailable(format!("{name}: {message}"))
            }
            other => CaptureError::Failed(other.to_string()),
        })?;
    // The reply came from the portal's unique name; any session peer can emit a signal.
    let body = portal_response(&rx, reply.sender.as_deref(), Duration::from_secs(60))
        .ok_or_else(|| CaptureError::Failed("the screenshot portal did not answer".into()))?;
    match body.first().and_then(Value::as_u32) {
        Some(0) => {}
        Some(1) => return Err(CaptureError::PermissionDenied),
        _ => {
            return Err(CaptureError::Failed(
                "the portal could not take a screenshot".into(),
            ));
        }
    }
    let uri = body
        .get(1)
        .and_then(|r| r.get("uri"))
        .and_then(Value::as_str)
        .ok_or_else(|| CaptureError::Failed("the portal returned no file".into()))?;
    take_picture(&path_of(uri)?)
}

/// The first response sent by `portal`, ignoring those any other peer forged.
fn portal_response(
    signals: &mpsc::Receiver<Signal>,
    portal: Option<&str>,
    wait: Duration,
) -> Option<Vec<Value>> {
    let deadline = Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let (sender, body) = signals.recv_timeout(left).ok()?;
        if sender.as_deref() == portal {
            return Some(body);
        }
    }
}

/// Reads the portal's picture and deletes it, which happens only once it proved to be a PNG.
fn take_picture(path: &str) -> Result<Pixmap, CaptureError> {
    let failed = |e: std::io::Error| CaptureError::Failed(e.to_string());
    // Refuse pipes and devices before opening them, which could block.
    if !std::fs::metadata(path).map_err(failed)?.is_file() {
        return Err(CaptureError::Failed("the portal path is not a file".into()));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(failed)?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(CaptureError::Failed("the screenshot is too large".into()));
    }
    let image = crate::decode_png(&bytes).map_err(|e| CaptureError::Failed(e.to_string()))?;
    // The portal wrote this file for us; it is not the user's to keep.
    let _ = std::fs::remove_file(path);
    let mut pixmap = Pixmap::with_physical_size(image.width(), image.height(), 1.0);
    pixmap.data = image.rgba().to_vec();
    Ok(pixmap)
}

/// Decodes a `file://` URI into a path, resolving `%XX` escapes.
fn path_of(uri: &str) -> Result<String, CaptureError> {
    let rest = uri
        .strip_prefix("file://")
        .ok_or_else(|| CaptureError::Failed("the portal returned a non-file URI".into()))?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| CaptureError::Failed("the portal path is not UTF-8".into()))
}

#[cfg(test)]
mod tests {
    use super::{path_of, portal_response, take_picture};
    use crate::platform::dbus::Value;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn a_forged_response_is_ignored() {
        let (tx, rx) = mpsc::channel();
        tx.send((Some(":1.66".to_owned()), vec![Value::U32(0)]))
            .ok();
        tx.send((Some(":1.7".to_owned()), vec![Value::U32(1)])).ok();
        let body = portal_response(&rx, Some(":1.7"), Duration::from_secs(5));
        assert_eq!(body, Some(vec![Value::U32(1)]));
    }

    #[test]
    fn only_a_decoded_picture_is_deleted() {
        let dir = std::env::temp_dir().join(format!("rusty-gui-shot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let keep = dir.join("notes.txt");
        std::fs::write(&keep, "not a picture").expect("write");
        assert!(take_picture(&keep.to_string_lossy()).is_err());
        assert!(keep.exists());
        let shot = dir.join("shot.png");
        std::fs::write(&shot, crate::png::encode_png(1, 1, &[1, 2, 3, 255])).expect("write");
        assert!(take_picture(&shot.to_string_lossy()).is_ok());
        assert!(!shot.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn uri_escapes_decode() {
        assert_eq!(
            path_of("file:///tmp/a%20b.png").ok().as_deref(),
            Some("/tmp/a b.png")
        );
        assert!(path_of("https://x").is_err());
    }
}
