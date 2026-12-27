//! Tolerant XML tokenizer producing an element tree.
//!
//! Comments, processing instructions, doctypes, CDATA and text are skipped. Entities in
//! attribute values are decoded. Malformed input never panics: unterminated constructs end the
//! document and mismatched end tags are repaired.

/// Maximum element nesting kept in the tree; deeper content is dropped.
pub const MAX_DEPTH: usize = 128;
/// Maximum number of elements parsed from one document.
pub const MAX_ELEMENTS: usize = 100_000;

/// One XML element with decoded attributes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct XmlNode {
    /// Local element name with any namespace prefix removed.
    pub name: String,
    /// Attributes in source order. Names keep their prefix (`xlink:href`).
    pub attrs: Vec<(String, String)>,
    /// Child elements in source order.
    pub children: Vec<XmlNode>,
}

impl XmlNode {
    /// Returns the first attribute named `name`.
    #[must_use]
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Decodes the predefined and numeric character entities of `text`. Unknown entities stay as-is.
#[must_use]
pub fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // The longest entity handled ends within 11 bytes; searching further is quadratic.
        let end = rest.bytes().take(11).position(|b| b == b';');
        let decoded = end.and_then(|end| {
            let body = &rest[1..end];
            let ch = match body {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => body.strip_prefix('#').and_then(|n| {
                    let code = match n.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => n.parse::<u32>().ok(),
                    };
                    code.and_then(char::from_u32)
                }),
            };
            ch.map(|c| (c, end + 1))
        });
        match decoded {
            Some((c, used)) => {
                out.push(c);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn local_name(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, n)| n)
}

struct Cursor<'a> {
    src: &'a str,
    at: usize,
}

impl<'a> Cursor<'a> {
    fn rest(&self) -> &'a str {
        self.src.get(self.at..).unwrap_or("")
    }
    fn starts(&self, pat: &str) -> bool {
        self.rest().starts_with(pat)
    }
    fn skip_past(&mut self, pat: &str) {
        match self.rest().find(pat) {
            Some(i) => self.at += i + pat.len(),
            None => self.at = self.src.len(),
        }
    }
    fn skip_ws(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }
    fn take_while(&mut self, f: impl Fn(char) -> bool) -> &'a str {
        let rest = self.rest();
        let end = rest.find(|c| !f(c)).unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }
    fn eof(&self) -> bool {
        self.at >= self.src.len()
    }
}

fn is_name(c: char) -> bool {
    !c.is_whitespace() && !matches!(c, '=' | '>' | '/' | '<' | '"' | '\'')
}

/// Skips a `<!DOCTYPE ...>` including a bracketed internal subset.
fn skip_doctype(cur: &mut Cursor<'_>) {
    let mut depth = 0i32;
    while let Some(c) = cur.rest().chars().next() {
        cur.at += c.len_utf8();
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            '>' if depth <= 0 => return,
            _ => {}
        }
    }
}

fn read_attrs(cur: &mut Cursor<'_>) -> (Vec<(String, String)>, bool) {
    let mut attrs = Vec::new();
    loop {
        cur.skip_ws();
        if cur.eof() {
            return (attrs, false);
        }
        if cur.starts("/>") {
            cur.at += 2;
            return (attrs, true);
        }
        if cur.starts(">") {
            cur.at += 1;
            return (attrs, false);
        }
        let name = cur.take_while(is_name);
        if name.is_empty() {
            // Stray character such as a lone quote or slash; skip it.
            let step = cur.rest().chars().next().map_or(1, char::len_utf8);
            cur.at += step;
            continue;
        }
        let name = name.to_string();
        cur.skip_ws();
        let mut value = String::new();
        if cur.starts("=") {
            cur.at += 1;
            cur.skip_ws();
            match cur.rest().chars().next() {
                Some(q @ ('"' | '\'')) => {
                    cur.at += 1;
                    let raw = cur.take_while(|c| c != q);
                    value = decode_entities(raw);
                    if !cur.eof() {
                        cur.at += 1;
                    }
                }
                Some(_) => {
                    let raw = cur.take_while(|c| !c.is_whitespace() && c != '>');
                    value = decode_entities(raw.strip_suffix('/').unwrap_or(raw));
                }
                None => {}
            }
        }
        attrs.push((name, value));
    }
}

/// Parses `src` and returns the first (root) element, or `None` when there is none.
#[must_use]
pub fn parse(src: &str) -> Option<XmlNode> {
    read(src, false, false)
}

pub(super) fn read(src: &str, text: bool, strict_limits: bool) -> Option<XmlNode> {
    let mut cur = Cursor { src, at: 0 };
    let mut stack: Vec<XmlNode> = Vec::new();
    let mut root: Option<XmlNode> = None;
    let mut count = 0usize;
    let mut dropped_depth = 0usize;
    while !cur.eof() {
        let Some(lt) = cur.rest().find('<') else {
            break;
        };
        if text && lt > 0 && dropped_depth == 0 {
            if let Some(parent) = stack
                .last_mut()
                .filter(|p| matches!(p.name.as_str(), "text" | "tspan"))
            {
                count += 1;
                if count > MAX_ELEMENTS {
                    return None;
                }
                parent.children.push(XmlNode {
                    name: String::new(),
                    attrs: vec![("text".into(), decode_entities(&cur.rest()[..lt]))],
                    children: vec![],
                });
            }
        }
        cur.at += lt;
        if cur.starts("<!--") {
            cur.skip_past("-->");
        } else if cur.starts("<![CDATA[") {
            cur.skip_past("]]>");
        } else if cur.starts("<?") {
            cur.skip_past("?>");
        } else if cur.starts("<!") {
            skip_doctype(&mut cur);
        } else if cur.starts("</") {
            cur.at += 2;
            let name = local_name(cur.take_while(is_name)).to_string();
            cur.skip_past(">");
            if dropped_depth > 0 {
                dropped_depth -= 1;
                continue;
            }
            // Repair: close up to the nearest matching open element, ignore strays.
            if let Some(pos) = stack.iter().rposition(|n| n.name == name) {
                while stack.len() > pos {
                    let Some(done) = stack.pop() else { break };
                    match stack.last_mut() {
                        Some(parent) => parent.children.push(done),
                        None => root = root.or(Some(done)),
                    }
                }
            }
            if root.is_some() && stack.is_empty() {
                break;
            }
        } else {
            cur.at += 1;
            let name = local_name(cur.take_while(is_name)).to_string();
            if name.is_empty() {
                continue;
            }
            let (attrs, self_closing) = read_attrs(&mut cur);
            count += 1;
            if count > MAX_ELEMENTS || stack.len() >= MAX_DEPTH {
                if strict_limits {
                    return None;
                }
                if !self_closing {
                    dropped_depth += 1;
                }
                continue;
            }
            let node = XmlNode {
                name,
                attrs,
                children: Vec::new(),
            };
            if self_closing {
                match stack.last_mut() {
                    Some(parent) => parent.children.push(node),
                    None => {
                        root = Some(node);
                        break;
                    }
                }
            } else {
                stack.push(node);
            }
        }
    }
    // Unterminated document: fold whatever is open.
    while let Some(done) = stack.pop() {
        match stack.last_mut() {
            Some(parent) => parent.children.push(done),
            None => root = root.or(Some(done)),
        }
    }
    root
}
