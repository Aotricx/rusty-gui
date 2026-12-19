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
use std::sync::{Arc, mpsc};
use std::time::Duration;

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
    let token = format!("rusty_gui_{}", std::process::id());
    // The portal answers on a request object whose path is derived from our bus name.
    let request = format!(
        "/org/freedesktop/portal/desktop/request/{}/{token}",
        conn.unique_name().trim_start_matches(':').replace('.', "_")
    );
    let (tx, rx) = mpsc::channel();
    let wanted = request.clone();
    conn.on_signal(Arc::new(move |m: &Message| {
        if m.member.as_deref() == Some("Response") && m.path.as_deref() == Some(wanted.as_str()) {
            let _ = tx.send(m.body.clone());
        }
    }));
    conn.add_match(&format!(
        "type='signal',interface='org.freedesktop.portal.Request',member='Response',path='{request}'"
    ))
    .map_err(|e| CaptureError::Failed(e.to_string()))?;
    conn.call_method(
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
    let body = rx
        .recv_timeout(Duration::from_secs(60))
        .map_err(|_| CaptureError::Failed("the screenshot portal did not answer".into()))?;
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
    let path = path_of(uri)?;
    let bytes = std::fs::read(&path).map_err(|e| CaptureError::Failed(e.to_string()))?;
    // The portal wrote this file for us; it is not the user's to keep.
    let _ = std::fs::remove_file(&path);
    let image = crate::decode_png(&bytes).map_err(|e| CaptureError::Failed(e.to_string()))?;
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
    use super::path_of;

    #[test]
    fn uri_escapes_decode() {
        assert_eq!(
            path_of("file:///tmp/a%20b.png").ok().as_deref(),
            Some("/tmp/a b.png")
        );
        assert!(path_of("https://x").is_err());
    }
}
