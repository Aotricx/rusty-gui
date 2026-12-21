//! The one place that decides whether text from outside the app may be shown, followed or used
//! as a file name.
//!
//! Chat output, tool results, terminal bytes, pasted HTML, remote file lists and anything a
//! website or peer sends is untrusted. Widgets and parsers call these functions instead of
//! writing their own checks, so a new one cannot get the rules subtly wrong. They only answer
//! questions about text: authenticating the sender and authorising the action stay with the host.
//!
//! | Untrusted value | Before using it |
//! | --- | --- |
//! | A name, title, host or command a person decides on | [`display_text`] |
//! | A link target | [`is_safe_link`], or [`is_safe_web_link`] when nothing can resolve a relative one |
//! | The site a link claims to be | [`display_host`] |
//! | One entry of a remote folder | [`is_path_component`] |
//! | A suggested download name | [`safe_file_name`] |

use std::borrow::Cow;
use std::fmt::Write as _;

/// Characters that change the order text reads in: `invoice\u{202E}fdp.exe` shows as
/// "invoiceexe.pdf".
#[must_use]
pub fn reorders_text(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}')
}

/// `text` as a person should see it when they judge it: characters that reorder it, and control
/// characters other than line breaks and tabs, appear as `<U+202E>` instead of taking effect.
#[must_use]
pub fn display_text(text: &str) -> Cow<'_, str> {
    let hidden = |c: char| reorders_text(c) || (c.is_control() && !matches!(c, '\n' | '\r' | '\t'));
    if !text.contains(hidden) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars() {
        if hidden(c) {
            let _ = write!(out, "<U+{:04X}>", u32::from(c));
        } else {
            out.push(c);
        }
    }
    Cow::Owned(out)
}

/// The lower-case scheme of `url`, if it has one before any path, query or fragment.
fn scheme(url: &str) -> Option<String> {
    let head = url.split(['/', '?', '#']).next()?;
    head.split_once(':').map(|(s, _)| s.to_ascii_lowercase())
}

/// Whether a link from untrusted content may be offered at all: `http`, `https`, `mailto`, or a
/// relative link. Rejects every other scheme, protocol-relative links, backslashes, whitespace
/// and control characters, which browsers strip or reinterpret (`java\tscript:`).
#[must_use]
pub fn is_safe_link(url: &str) -> bool {
    !url.is_empty()
        && !url.starts_with("//")
        && !url
            .chars()
            .any(|c| c == '\\' || c.is_control() || c.is_whitespace() || reorders_text(c))
        && scheme(url).is_none_or(|s| matches!(s.as_str(), "http" | "https" | "mailto"))
}

/// [`is_safe_link`] for links that must stand on their own, such as one opened in a browser.
#[must_use]
pub fn is_safe_web_link(url: &str) -> bool {
    is_safe_link(url) && scheme(url).is_some()
}

/// The host of an `http` or `https` link as the network sees it, without the user name that can
/// pose as one: `https://google.com@evil.example/` is `evil.example`.
#[must_use]
pub fn display_host(url: &str) -> Option<&str> {
    if !is_safe_link(url) || !matches!(scheme(url)?.as_str(), "http" | "https") {
        return None;
    }
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => host.split(':').next()?,
    };
    (!host.is_empty()).then_some(host)
}

/// Whether `name` is one entry of a folder: never a path, a parent folder, or a name whose
/// reading order is disguised. Check every entry a peer lists before joining it to anything.
#[must_use]
pub fn is_path_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name
            .chars()
            .any(|c| matches!(c, '/' | '\\') || c.is_control() || reorders_text(c))
}

/// A suggested file name reduced to a plain one: the last path component, without characters
/// file systems or dialogs give a meaning, at most 200 bytes with its extension kept. Falls back
/// to `download`.
#[must_use]
pub fn safe_file_name(suggested: &str) -> String {
    const MAX: usize = 200;
    let last = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last
        .chars()
        .filter(|c| !c.is_control() && !reorders_text(*c))
        .map(|c| match c {
            ':' | '"' | '<' | '>' | '|' | '?' | '*' => '_',
            c => c,
        })
        .collect();
    // Leading dots hide the file, trailing dots and spaces vanish on Windows.
    let clean = clean
        .trim_start_matches(['.', ' '])
        .trim_end_matches(['.', ' ']);
    if clean.is_empty() {
        return "download".into();
    }
    if clean.len() <= MAX {
        return clean.into();
    }
    let ext = clean
        .rfind('.')
        .map(|at| &clean[at..])
        .filter(|ext| ext.len() <= 32)
        .unwrap_or_default();
    let mut end = MAX - ext.len();
    while !clean.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{ext}", &clean[..end])
}
