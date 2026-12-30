//! `text/uri-list`: how X11 programs hand over files, dragged or copied.

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

/// The most files taken from one list.
const MAX_FILES: usize = 4096;

/// The local files a list names, and its other addresses.
pub(crate) fn parse(list: &[u8]) -> (Vec<PathBuf>, Vec<String>) {
    let (mut files, mut others) = (Vec::new(), Vec::new());
    let hostname = std::cell::LazyCell::new(|| {
        std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default()
    });
    for line in list.split(|b| matches!(b, b'\n' | b'\r' | 0)) {
        let line = line.trim_ascii();
        // Lines with a hash are remarks. GNOME puts the word of the action first.
        if line.is_empty() || line[0] == b'#' || line == b"copy" || line == b"cut" {
            continue;
        }
        if files.len() + others.len() >= MAX_FILES {
            break;
        }
        match file(line, || hostname.trim().as_bytes()) {
            Some(path) => files.push(path),
            None => others.push(String::from_utf8_lossy(line).into_owned()),
        }
    }
    (files, others)
}

/// The path of a `file:` address of this computer.
fn file<'a>(address: &[u8], hostname: impl FnOnce() -> &'a [u8]) -> Option<PathBuf> {
    let rest = address.strip_prefix(b"file:")?;
    // `file:/path`, `file:///path` or `file://computer/path`.
    let path = match rest.strip_prefix(b"//") {
        Some(rest) => {
            let (host, path) = rest.split_at(rest.iter().position(|b| *b == b'/')?);
            // A path on another machine may name an unrelated file here.
            if !host.is_empty()
                && !host.eq_ignore_ascii_case(b"localhost")
                && !host.eq_ignore_ascii_case(hostname())
            {
                return None;
            }
            path
        }
        None => rest,
    };
    if path.first() != Some(&b'/') {
        return None;
    }
    let mut out = Vec::with_capacity(path.len());
    let mut at = 0;
    while let Some(&byte) = path.get(at) {
        if byte == b'%' {
            let digits = std::str::from_utf8(path.get(at + 1..at + 3)?).ok()?;
            out.push(u8::from_str_radix(digits, 16).ok()?);
            at += 3;
        } else {
            out.push(byte);
            at += 1;
        }
    }
    (!out.contains(&0)).then(|| PathBuf::from(OsString::from_vec(out)))
}

/// The list that names `paths`.
pub(crate) fn write(paths: &[PathBuf]) -> std::io::Result<String> {
    let mut out = String::new();
    for path in paths {
        // Otherwise the first directory becomes the host of the URI.
        let path = std::path::absolute(path)?;
        out.push_str("file://");
        for &byte in path.as_os_str().as_bytes() {
            if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
                out.push(char::from(byte));
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        out.push_str("\r\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_come_back_whatever_their_names_hold() -> std::io::Result<()> {
        let paths: Vec<PathBuf> = vec![
            "/tmp/plain.txt".into(),
            "/tmp/Grüße, 世界 100%.png".into(),
            OsString::from_vec(b"/tmp/\xff old.txt".to_vec()).into(),
        ];
        let list = write(&paths)?;
        assert!(list.starts_with("file:///tmp/plain.txt\r\nfile:///tmp/Gr%C3%BC"));
        assert_eq!(parse(list.as_bytes()), (paths, vec![]));
        Ok(())
    }

    #[test]
    fn other_addresses_stay_text_and_damaged_ones_are_no_file() {
        let (files, others) = parse(
            b"# remark\r\nhttps://example.com/a\r\nfile://localhost/tmp/a%20b\r\nfile:///tmp/%zz\r\nfile:relative\r\n",
        );
        assert_eq!(files, [PathBuf::from("/tmp/a b")]);
        assert_eq!(
            others,
            ["https://example.com/a", "file:///tmp/%zz", "file:relative"]
        );
        // What GNOME Files puts on the clipboard.
        assert_eq!(parse(b"cut\nfile:///tmp/a\0").0, [PathBuf::from("/tmp/a")]);
    }
}
