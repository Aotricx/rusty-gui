//! Convert a deliberately small, inert HTML vocabulary directly into styled runs.
use super::{Alignment, Block, Document, Inline, MAX_BLOCKS, MAX_BODY, bounded};
use crate::markdown::html::{attr, decoded};
use crate::untrusted::{display_host, display_text, is_safe_link};

/// An inert image location. The reader never opens a file or contacts a server.
#[derive(Clone, PartialEq, Eq)]
pub enum ImageReference {
    /// Content ID in this message, without the scheme.
    Embedded(String),
    /// Absolute HTTP or HTTPS address. Loading it can disclose that the message was read.
    Web(String),
    /// Missing, relative or unsupported source.
    Unavailable,
}

impl ImageReference {
    fn from_src(src: String) -> Self {
        if let Some((scheme, id)) = src.split_once(':') {
            if scheme.eq_ignore_ascii_case("cid") {
                return if crate::untrusted::is_path_component(id)
                    && !id.chars().any(char::is_whitespace)
                {
                    Self::Embedded(id.to_owned())
                } else {
                    Self::Unavailable
                };
            }
        }
        if display_host(&src).is_some() {
            Self::Web(src)
        } else {
            Self::Unavailable
        }
    }
}

/// A fragment in reading order. Quote boundaries are balanced even when parsing stops early.
#[derive(Clone, PartialEq, Eq)]
pub enum BodyPart {
    /// Formatted text, without the envelope.
    Text(Document),
    /// Placeholder for an image, including its literal alternative.
    Image {
        /// Location for the host to resolve if permitted.
        source: ImageReference,
        /// Display-safe alternative, empty if absent.
        alt: String,
    },
    /// Begin a quoted region.
    QuoteStart,
    /// End the innermost quoted region.
    QuoteEnd,
    /// Content was cut short by a parse limit or unfinished markup.
    Omitted,
}

/// Split HTML using the same inert reader as [`super::EmailView::html`].
/// Reads at most 512 KiB, 5,000 blocks and markers, and 32 nested quotes.
#[must_use]
pub fn body_parts(html: &str) -> Vec<BodyPart> {
    let (input, cut) = bounded(html);
    let mut body = read(input, true);
    body.fragment();
    if cut || body.omitted {
        body.parts.push(BodyPart::Omitted);
    }
    body.parts
        .extend((0..body.depth).map(|_| BodyPart::QuoteEnd));
    body.parts
}

#[derive(Default)]
struct Body {
    doc: Document,
    line: Vec<Inline>,
    heading: Option<u8>,
    depth: usize,
    split: bool,
    parts: Vec<BodyPart>,
    blocks: usize,
    omitted: bool,
    // Bound the total bytes cloned into links spanning numerous styled runs.
    link_bytes: usize,
    bold: bool,
    italic: bool,
    link: Option<String>,
    /// The text of the open link.
    label: String,
    /// The rows of an open table that holds data.
    table: Option<Vec<Vec<Vec<Inline>>>>,
}
impl Body {
    fn fragment(&mut self) {
        self.flush();
        if !self.doc.blocks.is_empty() {
            self.parts
                .push(BodyPart::Text(std::mem::take(&mut self.doc)));
        }
    }
    /// The words since the last cell, as one more cell.
    fn end_cell(&mut self) {
        let content = std::mem::take(&mut self.line);
        if let Some(row) = self.table.as_mut().and_then(|t| t.last_mut()) {
            row.push(content);
        }
    }
    fn end_table(&mut self) {
        if self.table.is_some() && !self.line.is_empty() {
            self.end_cell();
        }
        let Some(mut rows) = self.table.take() else {
            return;
        };
        rows.retain(|r| !r.is_empty());
        if rows.is_empty() {
            return;
        }
        let headers = rows.remove(0);
        self.blocks += 1;
        let table = Block::Table {
            alignments: vec![Alignment::Left; headers.len()],
            headers,
            rows,
        };
        self.doc.blocks.push(if self.depth > 0 && !self.split {
            Block::Quote(vec![table])
        } else {
            table
        });
    }
    fn flush(&mut self) {
        if self.line.is_empty() {
            return;
        }
        if self.table.is_some() {
            // Lines within a cell go on in the same line.
            return self.line.push(Inline::Text(" ".into()));
        }
        self.blocks += 1;
        let content = std::mem::take(&mut self.line);
        self.doc.blocks.push(if let Some(level) = self.heading {
            Block::Heading { level, content }
        } else if self.depth > 0 && !self.split {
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
            self.link_bytes += url.len();
            if self.link_bytes > MAX_BODY {
                self.omitted = true;
                return;
            }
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
pub(super) fn parse(input: &str) -> Document {
    let mut body = read(input, false);
    if body.omitted && body.doc.blocks.len() <= MAX_BLOCKS {
        body.doc.blocks.push(Block::Paragraph(vec![Inline::Text(
            "Message truncated.".into(),
        )]));
    }
    body.doc
}

/// Whether the table that begins here holds data, which its column titles tell. Most tables of a
/// mail only arrange the page, and their cells are read one after another.
fn holds_data(table: &str) -> bool {
    let mut titles = false;
    for (at, _) in table.match_indices('<') {
        let tag = &table[at + 1..];
        let end = tag.find(|c: char| !(c.is_ascii_alphanumeric() || c == '/'));
        let name = tag[..end.unwrap_or(tag.len())].to_ascii_lowercase();
        match name.as_str() {
            "/table" => return titles,
            "th" => titles = true,
            "table" | "img" | "ul" | "ol" | "blockquote" | "hr" | "h1" | "h2" | "h3" => {
                return false;
            }
            _ => {}
        }
    }
    false
}

fn read(mut input: &str, split: bool) -> Body {
    let mut body = Body {
        split,
        ..Body::default()
    };
    let mut hidden = None;
    while let Some((text, tail)) = input.split_once('<') {
        if body.omitted || body.blocks >= MAX_BLOCKS {
            body.omitted = true;
            break;
        }
        if hidden.is_none() {
            body.text(decoded(text))
        }
        if tail.starts_with("!--") {
            let Some((_, rest)) = tail.split_once("-->") else {
                body.omitted = true;
                break;
            };
            input = rest;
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
            body.omitted = true;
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
                if closing && body.depth == 0 {
                    continue;
                }
                if !closing && body.depth == 32 {
                    body.omitted = true;
                    break;
                }
                if split {
                    body.fragment();
                    body.parts.push(if closing {
                        BodyPart::QuoteEnd
                    } else {
                        BodyPart::QuoteStart
                    });
                    body.blocks += 1;
                }
                if closing {
                    body.depth -= 1;
                } else {
                    body.depth += 1;
                }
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
            "tr" if body.table.is_some() => {
                if !body.line.is_empty() {
                    body.end_cell();
                }
                if let Some(rows) = body.table.as_mut().filter(|_| !closing) {
                    body.blocks += 1;
                    rows.push(vec![]);
                }
            }
            "p" | "div" | "br" | "tr" | "section" => body.flush(),
            "table" if closing => body.end_table(),
            "table" if body.table.is_none() && holds_data(input) => {
                body.flush();
                body.table = Some(vec![]);
            }
            "td" | "th" if body.table.is_some() => {
                if closing || !body.line.is_empty() {
                    body.end_cell();
                }
            }
            "td" | "th" if closing => body.text("    ".into()),
            "hr" => {
                body.flush();
                body.blocks += 1;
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
            "img" if split && !closing => {
                body.fragment();
                let alt = attr(attrs, "alt").unwrap_or_default();
                if body.link.is_some() {
                    body.label.push_str(&alt);
                }
                body.parts.push(BodyPart::Image {
                    source: ImageReference::from_src(attr(attrs, "src").unwrap_or_default()),
                    alt: display_text(&alt).into_owned(),
                });
                body.blocks += 1;
            }
            "img" => {
                if let Some(alt) = attr(attrs, "alt") {
                    body.text(alt)
                }
            }
            _ => {}
        }
    }
    if hidden.is_some() {
        body.omitted = true;
    }
    if !body.omitted {
        body.text(decoded(input))
    }
    body.close_link();
    body.end_table();
    body.flush();
    body
}
