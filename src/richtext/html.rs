//! HTML reading and writing for [`Doc`]: the clipboard flavor browsers and word processors exchange.
use super::doc::{Block, BlockKind, Doc, MAX_INDENT, Marks, Run};
use super::safe_url;

/// Deepest nesting of formatting elements that is tracked.
const MAX_MARKS: usize = 64;
/// Longest mention identifier read.
const MAX_MENTION: usize = 512;
/// Bytes of link and mention addresses that may be copied into runs while reading one fragment.
const ADDRESS_BUDGET: usize = 4 * 1024 * 1024;

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("<br>"),
            c => out.push(c),
        }
    }
}

fn inline(block: &Block, out: &mut String) {
    for run in &block.runs {
        let m = &run.marks;
        let mut close = Vec::new();
        if let Some(id) = &m.mention {
            out.push_str("<span data-mention=\"");
            escape(id, out);
            out.push_str("\">");
            close.push("</span>");
        }
        if let Some(url) = m.link.as_deref().and_then(safe_url) {
            out.push_str("<a href=\"");
            escape(&url, out);
            out.push_str("\">");
            close.push("</a>");
        }
        for (on, open, shut) in [
            (m.bold, "<strong>", "</strong>"),
            (m.italic, "<em>", "</em>"),
            (m.strike, "<s>", "</s>"),
            (m.underline, "<u>", "</u>"),
            (m.code, "<code>", "</code>"),
        ] {
            if on {
                out.push_str(open);
                close.push(shut);
            }
        }
        escape(&run.text, out);
        for tag in close.iter().rev() {
            out.push_str(tag);
        }
    }
}

/// Writes the document as an HTML fragment.
pub fn render(doc: &Doc) -> String {
    let mut out = String::new();
    let mut lists: Vec<&str> = Vec::new();
    for block in &doc.blocks {
        if block.kind.is_list() {
            let tag = if block.kind == BlockKind::Numbered {
                "ol"
            } else {
                "ul"
            };
            let depth = block.indent as usize + 1;
            while lists.len() > depth || (lists.len() == depth && lists[depth - 1] != tag) {
                out.push_str(&format!("</{}>", lists.pop().unwrap_or("ul")));
            }
            while lists.len() < depth {
                out.push_str(&format!("<{tag}>"));
                lists.push(tag);
            }
            out.push_str("<li>");
            if let BlockKind::Task { checked } = block.kind {
                out.push_str(if checked {
                    "<input type=\"checkbox\" checked disabled> "
                } else {
                    "<input type=\"checkbox\" disabled> "
                });
            }
            inline(block, &mut out);
            out.push_str("</li>");
            continue;
        }
        while let Some(tag) = lists.pop() {
            out.push_str(&format!("</{tag}>"));
        }
        match &block.kind {
            BlockKind::Heading(l) => {
                let l = (*l).clamp(1, 3);
                out.push_str(&format!("<h{l}>"));
                inline(block, &mut out);
                out.push_str(&format!("</h{l}>"));
            }
            BlockKind::Quote => {
                out.push_str("<blockquote><p>");
                inline(block, &mut out);
                out.push_str("</p></blockquote>");
            }
            BlockKind::Code { lang } => {
                out.push_str("<pre><code");
                if !lang.is_empty() {
                    out.push_str(" class=\"language-");
                    escape(lang, &mut out);
                    out.push('"');
                }
                out.push('>');
                let mut body = String::new();
                escape(&block.text(), &mut body);
                out.push_str(&body.replace("<br>", "\n"));
                out.push_str("</code></pre>");
            }
            BlockKind::Image { src, alt } => {
                out.push_str("<p>");
                if let Some(src) = safe_url(src) {
                    out.push_str("<img src=\"");
                    escape(&src, &mut out);
                    out.push_str("\" alt=\"");
                    escape(alt, &mut out);
                    out.push_str("\">");
                } else {
                    escape(alt, &mut out);
                }
                out.push_str("</p>");
            }
            BlockKind::Rule => out.push_str("<hr>"),
            _ => {
                out.push_str("<p>");
                inline(block, &mut out);
                out.push_str("</p>");
            }
        }
    }
    while let Some(tag) = lists.pop() {
        out.push_str(&format!("</{tag}>"));
    }
    out
}

enum Token {
    Text(String),
    Open {
        name: String,
        attrs: Vec<(String, String)>,
        selfclose: bool,
    },
    Close(String),
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => {
            let n = name.strip_prefix('#')?;
            let code = match n.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => n.parse().ok()?,
            };
            char::from_u32(code)?
        }
    })
}

fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        // Entities are short: never search the whole remainder for the semicolon.
        match rest
            .bytes()
            .take(11)
            .position(|b| b == b';')
            .and_then(|e| entity(&rest[1..e]).map(|c| (c, e)))
        {
            Some((c, e)) => {
                out.push(c);
                rest = &rest[e + 1..];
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

fn tokenize(html: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut rest = html;
    while !rest.is_empty() {
        // A `<` that cannot start a tag, as in `a < b`, is text.
        let tag_at = rest.match_indices('<').map(|(i, _)| i).find(|&i| {
            rest[i + 1..]
                .starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?'))
        });
        let Some(lt) = tag_at else {
            tokens.push(Token::Text(decode(rest)));
            break;
        };
        if lt > 0 {
            tokens.push(Token::Text(decode(&rest[..lt])));
        }
        rest = &rest[lt..];
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = r.find("-->").map_or("", |e| &r[e + 3..]);
            continue;
        }
        let Some(gt) = tag_end(rest) else {
            tokens.push(Token::Text(decode(rest)));
            break;
        };
        let inner = &rest[1..gt];
        rest = &rest[gt + 1..];
        if let Some(name) = inner.strip_prefix('/') {
            tokens.push(Token::Close(name.trim().to_ascii_lowercase()));
        } else if inner.starts_with('!') || inner.starts_with('?') {
        } else {
            let selfclose = inner.ends_with('/');
            let inner = inner.trim_end_matches('/');
            let name_end = inner.find(char::is_whitespace).unwrap_or(inner.len());
            tokens.push(Token::Open {
                name: inner[..name_end].to_ascii_lowercase(),
                attrs: attributes(&inner[name_end..]),
                selfclose,
            });
        }
    }
    tokens
}

/// Index of the `>` closing the tag at the start of `s`, skipping quoted attribute values.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => return Some(i),
            _ => {}
        }
    }
    None
}

fn attributes(mut s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    loop {
        s = s.trim_start();
        let end = s
            .find(|c: char| c == '=' || c.is_whitespace())
            .unwrap_or(s.len());
        if end == 0 {
            break;
        }
        let name = s[..end].to_ascii_lowercase();
        s = s[end..].trim_start();
        let mut value = String::new();
        if let Some(r) = s.strip_prefix('=') {
            s = r.trim_start();
            if let Some(q) = s.chars().next().filter(|c| matches!(c, '"' | '\'')) {
                let body = &s[1..];
                let e = body.find(q).unwrap_or(body.len());
                value = decode(&body[..e]);
                s = body.get(e + 1..).unwrap_or("");
            } else {
                let e = s.find(char::is_whitespace).unwrap_or(s.len());
                value = decode(&s[..e]);
                s = &s[e..];
            }
        }
        out.push((name, value));
    }
    out
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
}

struct Builder {
    blocks: Vec<Block>,
    cur: Option<Block>,
    marks: Vec<(String, Marks)>,
    lists: Vec<bool>,
    item: Option<BlockKind>,
    quote: usize,
    pre: bool,
    skip: usize,
    /// What is left of [`ADDRESS_BUDGET`].
    addresses: usize,
}

impl Builder {
    fn base(&self) -> BlockKind {
        match (&self.item, self.quote) {
            (Some(k), _) => k.clone(),
            (None, 0) => BlockKind::Paragraph,
            _ => BlockKind::Quote,
        }
    }
    fn indent(&self) -> u8 {
        self.lists.len().saturating_sub(1).min(MAX_INDENT as usize) as u8
    }
    fn close(&mut self) {
        if let Some(mut b) = self.cur.take() {
            if !self.pre {
                if let Some(last) = b.runs.last_mut() {
                    last.text.truncate(last.text.trim_end_matches(' ').len());
                }
                b.runs.retain(|r| !r.text.is_empty());
            }
            let keep =
                !b.is_empty() || b.kind.is_list() || matches!(b.kind, BlockKind::Code { .. });
            if keep {
                b.normalize();
                self.blocks.push(b);
            }
        }
    }
    fn open(&mut self, kind: BlockKind) {
        self.close();
        let indent = if kind.is_list() { self.indent() } else { 0 };
        self.cur = Some(Block {
            kind,
            indent,
            runs: Vec::new(),
        });
    }
    fn current(&mut self) -> &mut Block {
        if self.cur.is_none() {
            let kind = self.base();
            self.open(kind);
        }
        self.cur
            .get_or_insert_with(|| Block::new(BlockKind::Paragraph))
    }
    /// Appends to the current block, joining equal neighbours so marks are not copied per token.
    fn append(&mut self, text: &str, styled: bool) {
        self.current();
        let unstyled = Marks::default();
        let marks = match self.marks.last() {
            Some(m) if styled => &m.1,
            _ => &unstyled,
        };
        let Some(block) = self.cur.as_mut() else {
            return;
        };
        if let Some(last) = block.runs.last_mut().filter(|r| r.marks == *marks) {
            last.text.push_str(text);
            return;
        }
        let mut marks = marks.clone();
        let cost = marks.link.as_ref().map_or(0, String::len)
            + marks.mention.as_ref().map_or(0, String::len);
        if cost > self.addresses {
            marks.link = None;
            marks.mention = None;
        } else {
            self.addresses -= cost;
        }
        block.runs.push(Run {
            text: text.to_owned(),
            marks,
        });
    }
    fn text(&mut self, text: &str) {
        if self.pre {
            self.append(text, false);
            return;
        }
        let mut collapsed = String::new();
        let mut space = false;
        for c in text.chars() {
            if c.is_whitespace() {
                space = true;
            } else {
                if space {
                    collapsed.push(' ');
                }
                space = false;
                collapsed.push(c);
            }
        }
        if space {
            collapsed.push(' ');
        }
        if collapsed.is_empty() {
            return;
        }
        let at_start = self
            .cur
            .as_ref()
            .is_none_or(|b| b.runs.last().is_none_or(|r| r.text.ends_with([' ', '\n'])));
        if at_start {
            collapsed = collapsed.trim_start_matches(' ').to_owned();
        }
        if !collapsed.is_empty() {
            self.append(&collapsed, true);
        }
    }
    fn push_marks(&mut self, name: &str, attrs: &[(String, String)]) {
        if self.marks.len() >= MAX_MARKS {
            return;
        }
        let before = self.marks.last().map(|m| m.1.clone()).unwrap_or_default();
        let mut m = before.clone();
        match name {
            "b" | "strong" => m.bold = true,
            "i" | "em" | "cite" => m.italic = true,
            "u" | "ins" => m.underline = true,
            "s" | "del" | "strike" => m.strike = true,
            "code" | "tt" | "kbd" if !self.pre => m.code = true,
            "a" => {
                if let Some(url) = attr(attrs, "href").and_then(safe_url) {
                    m.link = Some(url);
                }
            }
            "span" => {
                if let Some(id) =
                    attr(attrs, "data-mention").filter(|i| !i.is_empty() && i.len() <= MAX_MENTION)
                {
                    m.mention = Some(id.to_owned());
                }
            }
            _ => {}
        }
        if let Some(style) = attr(attrs, "style") {
            for decl in style.split(';') {
                let Some((k, v)) = decl.split_once(':') else {
                    continue;
                };
                let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_ascii_lowercase());
                match k.as_str() {
                    "font-weight" => {
                        m.bold = m.bold || v == "bold" || v.parse::<u32>().is_ok_and(|n| n >= 600)
                    }
                    "font-style" => m.italic = m.italic || v == "italic",
                    "text-decoration" | "text-decoration-line" => {
                        m.underline = m.underline || v.contains("underline");
                        m.strike = m.strike || v.contains("line-through");
                    }
                    _ => {}
                }
            }
        }
        // Only elements that can change the marks, or that close an enclosing one, are tracked,
        // so unclosed `<p>`, `<li>` or `<meta>` do not use up the depth.
        const INLINE: [&str; 16] = [
            "a", "span", "font", "b", "strong", "i", "em", "cite", "u", "ins", "s", "del",
            "strike", "code", "tt", "kbd",
        ];
        if INLINE.contains(&name) || m != before || self.marks.iter().any(|x| x.0 == name) {
            self.marks.push((name.to_owned(), m));
        }
    }
}

/// Reads an HTML fragment or page. Scripts, styles and unknown tags are dropped; their text is kept.
pub fn parse(html: &str) -> Doc {
    let mut b = Builder {
        blocks: Vec::new(),
        cur: None,
        marks: Vec::new(),
        lists: Vec::new(),
        item: None,
        quote: 0,
        pre: false,
        skip: 0,
        addresses: ADDRESS_BUDGET,
    };
    for token in tokenize(html) {
        match token {
            Token::Text(t) => {
                if b.skip == 0 {
                    b.text(&t);
                }
            }
            Token::Open {
                name,
                attrs,
                selfclose,
            } => {
                if matches!(
                    name.as_str(),
                    "script" | "style" | "head" | "title" | "template"
                ) && !selfclose
                {
                    b.skip += 1;
                    continue;
                }
                if b.skip > 0 {
                    continue;
                }
                match name.as_str() {
                    "p" | "div" | "section" | "article" | "header" | "footer" | "tr" | "table"
                    | "figure" | "main" | "nav" | "aside" => {
                        let kind = b.base();
                        if b.cur
                            .as_ref()
                            .is_none_or(|c| !(c.is_empty() && c.kind.is_list()))
                        {
                            b.open(kind);
                        }
                    }
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        b.open(BlockKind::Heading((name.as_bytes()[1] - b'0').min(3)))
                    }
                    "ul" | "ol" => {
                        b.close();
                        b.item = None;
                        b.lists.push(name == "ol");
                    }
                    "li" => {
                        let kind = if b.lists.last().copied().unwrap_or(false) {
                            BlockKind::Numbered
                        } else {
                            BlockKind::Bullet
                        };
                        b.item = Some(kind.clone());
                        b.open(kind);
                    }
                    "input" if attr(&attrs, "type") == Some("checkbox") => {
                        let checked = attrs.iter().any(|(n, _)| n == "checked");
                        if b.item.is_some() {
                            b.item = Some(BlockKind::Task { checked });
                            if let Some(c) = b.cur.as_mut() {
                                c.kind = BlockKind::Task { checked };
                            }
                        }
                    }
                    "blockquote" => {
                        b.close();
                        b.quote += 1;
                    }
                    "pre" => {
                        b.open(BlockKind::Code {
                            lang: String::new(),
                        });
                        b.pre = true;
                    }
                    "hr" => {
                        b.close();
                        b.blocks.push(Block::new(BlockKind::Rule));
                    }
                    "br" => b.append("\n", false),
                    "img" => {
                        let alt = attr(&attrs, "alt").unwrap_or("");
                        match attr(&attrs, "src").and_then(safe_url) {
                            Some(src) if !src.is_empty() => {
                                b.close();
                                b.blocks.push(Block::new(BlockKind::Image {
                                    src,
                                    alt: alt.to_owned(),
                                }));
                            }
                            _ if !alt.is_empty() => b.text(alt),
                            _ => {}
                        }
                    }
                    "td" | "th" if b.cur.as_ref().is_some_and(|c| !c.is_empty()) => {
                        b.text("\t");
                    }
                    _ => {}
                }
                if b.pre && name == "code" {
                    if let (Some(class), Some(c)) = (attr(&attrs, "class"), b.cur.as_mut()) {
                        if let Some(l) = class
                            .split_whitespace()
                            .find_map(|c| c.strip_prefix("language-"))
                        {
                            c.kind = BlockKind::Code { lang: l.to_owned() };
                        }
                    }
                }
                if !selfclose && !matches!(name.as_str(), "br" | "img" | "hr" | "input") {
                    b.push_marks(&name, &attrs);
                }
            }
            Token::Close(name) => {
                if matches!(
                    name.as_str(),
                    "script" | "style" | "head" | "title" | "template"
                ) {
                    b.skip = b.skip.saturating_sub(1);
                    continue;
                }
                if b.skip > 0 {
                    continue;
                }
                if let Some(at) = b.marks.iter().rposition(|m| m.0 == name) {
                    b.marks.truncate(at);
                }
                match name.as_str() {
                    "p" | "div" | "section" | "article" | "header" | "footer" | "tr" | "table"
                    | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "figure" | "main" | "nav"
                    | "aside" => b.close(),
                    "li" => {
                        b.close();
                        b.item = None;
                    }
                    "ul" | "ol" => {
                        b.close();
                        b.lists.pop();
                    }
                    "blockquote" => {
                        b.close();
                        b.quote = b.quote.saturating_sub(1);
                    }
                    "pre" => {
                        // A trailing newline before </pre> is not content.
                        if let Some(last) = b.cur.as_mut().and_then(|c| c.runs.last_mut()) {
                            if last.text.ends_with('\n') {
                                last.text.pop();
                            }
                        }
                        b.close();
                        b.pre = false;
                    }
                    _ => {}
                }
            }
        }
    }
    b.close();
    Doc::from_blocks(b.blocks)
}
