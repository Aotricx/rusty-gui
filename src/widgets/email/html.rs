//! Convert a deliberately small, inert HTML vocabulary directly into styled runs.
use super::{Block, Document, Inline};
use crate::untrusted::{display_host, display_text, is_safe_link};

fn decoded(mut text: &str) -> String {
    let mut out = String::new();
    while let Some((prefix, rest)) = text.split_once('&') {
        out.push_str(prefix);
        text = rest;
        let Some(end) = rest.bytes().take(12).position(|b| b == b';') else {
            out.push('&');
            continue;
        };
        let entity = &rest[..end];
        let value = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "nbsp" => Some(' '),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "ndash" => Some('–'),
            "mdash" => Some('—'),
            _ => entity
                .strip_prefix("#x")
                .and_then(|v| u32::from_str_radix(v, 16).ok())
                .or_else(|| entity.strip_prefix('#')?.parse().ok())
                .and_then(char::from_u32),
        };
        if let Some(c) = value {
            out.push(c);
            text = &rest[end + 1..]
        } else {
            out.push('&')
        }
    }
    out.push_str(text);
    out
}
fn attr(mut text: &str, wanted: &str) -> Option<String> {
    while !text.trim().is_empty() {
        text = text.trim_start();
        let end = text
            .find(|c: char| c == '=' || c.is_whitespace())
            .unwrap_or(text.len());
        let key = &text[..end];
        text = text[end..].trim_start();
        let Some(value) = text.strip_prefix('=') else {
            continue;
        };
        text = value.trim_start();
        let (value, rest) = if let Some(q @ ('\'' | '"')) = text.chars().next() {
            text[1..].split_once(q)?
        } else {
            text.split_once(char::is_whitespace).unwrap_or((text, ""))
        };
        if key.eq_ignore_ascii_case(wanted) {
            return Some(decoded(value));
        }
        text = rest;
    }
    None
}
#[derive(Default)]
struct Body {
    doc: Document,
    line: Vec<Inline>,
    heading: Option<u8>,
    quote: bool,
    bold: bool,
    italic: bool,
    link: Option<String>,
    /// The text of the open link.
    label: String,
}
impl Body {
    fn flush(&mut self) {
        if self.line.is_empty() {
            return;
        }
        let content = std::mem::take(&mut self.line);
        self.doc.blocks.push(if let Some(level) = self.heading {
            Block::Heading { level, content }
        } else if self.quote {
            Block::Quote(vec![Block::Paragraph(content)])
        } else {
            Block::Paragraph(content)
        });
    }
    fn text(&mut self, text: String) {
        if text.trim().is_empty() && self.line.is_empty() {
            return;
        }
        if self.link.is_some() {
            self.label.push_str(&text);
        }
        let mut run = Inline::Text(display_text(&text).into_owned());
        if self.bold {
            run = Inline::Bold(vec![run])
        }
        if self.italic {
            run = Inline::Italic(vec![run])
        }
        if let Some(url) = &self.link {
            run = Inline::Link {
                url: url.clone(),
                label: vec![run],
            }
        }
        self.line.push(run)
    }
    /// Ends a link, naming where it really goes when its text claims somewhere else.
    fn close_link(&mut self) {
        let label = std::mem::take(&mut self.label);
        let Some(url) = self.link.take() else {
            return;
        };
        if let Some(real) = disguised(&label, &url) {
            self.line
                .push(Inline::Text(format!(" ({})", display_text(real))));
        }
    }
}

/// The site or mail domain named by a word that reads as an address.
fn claimed(word: &str) -> Option<&str> {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    let word = word.strip_prefix("mailto:").unwrap_or(word);
    let word = word.split_once("://").map_or(word, |(_, rest)| rest);
    let site = word.split(['/', '?', '#', ':']).next()?;
    let site = site.rsplit('@').next()?;
    let (name, top) = site.rsplit_once('.')?;
    (!name.is_empty() && top.len() > 1 && top.chars().all(char::is_alphabetic)).then_some(site)
}

/// Where `url` goes, when `label` names a different site.
fn disguised<'a>(label: &str, url: &'a str) -> Option<&'a str> {
    let real = match display_host(url) {
        Some(host) => host,
        None => url.strip_prefix("mailto:")?.split('?').next()?,
    };
    let bare = |site: &str| {
        let site = site.to_ascii_lowercase();
        site.strip_prefix("www.")
            .map_or_else(|| site.clone(), str::to_owned)
    };
    let domain = bare(real.rsplit('@').next()?);
    label
        .split_whitespace()
        .filter_map(claimed)
        .any(|site| bare(site) != domain)
        .then_some(real)
}
pub(super) fn parse(mut input: &str) -> Document {
    let mut body = Body::default();
    let mut hidden = None;
    while let Some((text, tail)) = input.split_once('<') {
        if hidden.is_none() {
            body.text(decoded(text))
        }
        if tail.starts_with("!--") {
            input = tail.split_once("-->").map_or("", |(_, s)| s);
            continue;
        }
        let mut quote = None;
        let end = tail.char_indices().find_map(|(i, c)| {
            if quote == Some(c) {
                quote = None
            } else if quote.is_none() {
                if c == '>' {
                    return Some(i);
                }
                if matches!(c, '\'' | '"') {
                    quote = Some(c)
                }
            }
            None
        });
        let Some(end) = end else {
            input = tail;
            break;
        };
        input = &tail[end + 1..];
        let tag = tail[..end].trim();
        let closing = tag.starts_with('/');
        let tag = tag.trim_start_matches('/');
        let (name, attrs) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        let name = name.trim_end_matches('/').to_ascii_lowercase();
        if let Some(skip) = &hidden {
            if closing && skip == &name {
                hidden = None
            }
            continue;
        }
        match name.as_str() {
            "head" | "style" | "script" | "iframe" | "template" | "object" if !closing => {
                hidden = Some(name)
            }
            "b" | "strong" => body.bold = !closing,
            "em" | "i" => body.italic = !closing,
            "blockquote" => {
                body.flush();
                body.quote = !closing
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                body.flush();
                body.heading = (!closing).then(|| name.as_bytes()[1] - b'0')
            }
            "li" => {
                body.flush();
                if !closing {
                    body.text("•  ".into())
                }
            }
            "p" | "div" | "br" | "tr" | "section" => body.flush(),
            "td" | "th" if closing => body.text("    ".into()),
            "hr" => {
                body.flush();
                body.doc.blocks.push(Block::Rule)
            }
            "a" => {
                body.close_link();
                if !closing {
                    body.link = attr(attrs, "href").filter(|url| {
                        is_safe_link(url)
                            && ["https://", "http://", "mailto:"]
                                .iter()
                                .any(|s| url.starts_with(s))
                    });
                }
            }
            "img" => {
                if let Some(alt) = attr(attrs, "alt") {
                    body.text(alt)
                }
            }
            _ => {}
        }
    }
    if hidden.is_none() {
        body.text(decoded(input))
    }
    body.close_link();
    body.flush();
    body.doc
}
