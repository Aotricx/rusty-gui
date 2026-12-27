//! HTML for the library's Markdown document model, with its own lexer for code.
use rusty_gui::markdown::{Alignment, Block, Inline, Language, TokenKind, highlight, parse};
use std::collections::HashMap;
use std::fmt::Write;

/// Site-specific behavior supplied by the page builder.
pub trait Hooks {
    /// Returns the final address for a link destination found in the source.
    fn link(&mut self, url: &str) -> String;
    /// Returns the reference page for inline code that names a public item.
    fn code(&mut self, _text: &str) -> Option<String> {
        None
    }
    /// Renders a fenced block whose tag names a site component. `None` leaves it as code.
    fn component(&mut self, tag: &str, body: &str) -> Option<String>;
    /// Searchable entries written by the component just rendered.
    fn component_passages(&mut self) -> Vec<Passage> {
        Vec::new()
    }
}

/// A heading with the identifier used for its anchor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// Depth from one to six.
    pub level: u8,
    /// Anchor identifier, unique within the page.
    pub id: String,
    /// Title without formatting.
    pub text: String,
}

/// Text under one heading, kept for the search index.
#[derive(Clone, Debug, Default)]
pub struct Passage {
    /// Anchor of the heading, empty for text before the first heading.
    pub id: String,
    /// Heading title, empty for the page introduction.
    pub heading: String,
    /// Plain text of the section.
    pub text: String,
}

/// A rendered page body.
#[derive(Debug, Default)]
pub struct Output {
    /// Body markup without the page title.
    pub html: String,
    /// Text of the first level-one heading.
    pub title: Option<String>,
    /// Every heading in source order, including the title.
    pub headings: Vec<Heading>,
    /// Searchable text grouped by heading.
    pub passages: Vec<Passage>,
}

/// Appends `text` with the five significant HTML characters replaced.
pub fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
}

/// Returns `text` safe for element content and quoted attributes.
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    escape(text, &mut out);
    out
}

/// Identifier for a heading, matching the anchors that code hosts derive from Markdown.
pub fn slug(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if c == ' ' || c == '-' {
            out.push('-');
        } else if c == '_' {
            out.push('_');
        }
    }
    out
}

/// Text of a run of inline content without its formatting.
pub fn plain(items: &[Inline]) -> String {
    let mut out = String::new();
    gather(items, &mut out);
    out
}

fn gather(items: &[Inline], out: &mut String) {
    for item in items {
        match item {
            Inline::Text(text) | Inline::Code(text) => out.push_str(text),
            Inline::Bold(inner) | Inline::Italic(inner) | Inline::Strike(inner) => {
                gather(inner, out);
            }
            Inline::Link { label, .. } => gather(label, out),
        }
    }
}

/// Assigns unique anchors in source order. Repeated titles gain a numeric suffix.
#[derive(Default)]
struct Anchors(HashMap<String, usize>);

impl Anchors {
    fn next(&mut self, text: &str) -> String {
        let base = slug(text);
        let count = self.0.entry(base.clone()).or_insert(0);
        let id = if *count == 0 {
            base
        } else {
            format!("{base}-{count}")
        };
        *count += 1;
        id
    }
}

/// Class of a highlighted token, or `None` for unstyled text.
const fn token_class(kind: TokenKind) -> Option<&'static str> {
    Some(match kind {
        TokenKind::Plain => return None,
        TokenKind::Keyword => "tk-k",
        TokenKind::Type => "tk-t",
        TokenKind::String => "tk-s",
        TokenKind::Number => "tk-n",
        TokenKind::Comment => "tk-c",
        TokenKind::Function => "tk-f",
        TokenKind::Macro => "tk-m",
        TokenKind::Operator => "tk-o",
        TokenKind::Punctuation => "tk-p",
        TokenKind::DiffAdd => "tk-a",
        TokenKind::DiffRemove => "tk-r",
    })
}

/// The lines of a Rust example that are meant for readers. A doc test hides a line that begins with
/// `# ` and writes `##` for one that shall begin with `#`. An attribute has no space there.
fn shown(tag: &str, code: &str) -> String {
    if tag.split([',', ' ']).next() != Some("rust") {
        return code.to_owned();
    }
    let lines = code.lines().filter_map(|line| {
        let text = line.trim_start();
        let space = &line[..line.len() - text.len()];
        match text.strip_prefix('#') {
            Some(rest) if rest.is_empty() || rest.starts_with(' ') => None,
            Some(rest) if rest.starts_with('#') => Some(format!("{space}{rest}")),
            _ => Some(line.to_owned()),
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// A source listing colored by the same lexer as the `CodeBlock` widget.
pub fn code_block(tag: &str, code: &str) -> String {
    let language = Language::from_tag(tag);
    let label = tag.split([',', ' ']).next().unwrap_or_default();
    let mut out = String::with_capacity(code.len() * 2 + 96);
    out.push_str("<div class=\"code\"");
    if !label.is_empty() {
        let _ = write!(out, " data-lang=\"{}\"", escaped(label));
    }
    out.push_str("><pre tabindex=\"0\"><code>");
    for (index, line) in highlight(language, &shown(tag, code)).iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        for span in line {
            match token_class(span.kind) {
                Some(class) => {
                    let _ = write!(out, "<span class=\"{class}\">");
                    escape(&span.text, &mut out);
                    out.push_str("</span>");
                }
                None => escape(&span.text, &mut out),
            }
        }
    }
    out.push_str("</code></pre></div>\n");
    out
}

struct Renderer<'a> {
    hooks: &'a mut dyn Hooks,
    anchors: Anchors,
    out: Output,
    /// Inside a link label, where a second link would be invalid.
    linked: bool,
}

impl<'a> Renderer<'a> {
    fn new(hooks: &'a mut dyn Hooks) -> Self {
        Self {
            hooks,
            anchors: Anchors::default(),
            out: Output::default(),
            linked: false,
        }
    }
}

impl Renderer<'_> {
    fn inline(&mut self, items: &[Inline], html: &mut String) {
        for item in items {
            match item {
                Inline::Text(text) => escape(text, html),
                Inline::Code(text) => {
                    let reference = if self.linked {
                        None
                    } else {
                        self.hooks.code(text)
                    };
                    if let Some(href) = &reference {
                        let _ = write!(html, "<a class=\"api\" href=\"{}\">", escaped(href));
                    }
                    html.push_str("<code>");
                    escape(text, html);
                    html.push_str("</code>");
                    if reference.is_some() {
                        html.push_str("</a>");
                    }
                }
                Inline::Bold(inner) => self.wrapped("strong", inner, html),
                Inline::Italic(inner) => self.wrapped("em", inner, html),
                Inline::Strike(inner) => self.wrapped("s", inner, html),
                Inline::Link { label, url } => {
                    let href = self.hooks.link(url);
                    let _ = write!(html, "<a href=\"{}\"", escaped(&href));
                    if href.starts_with("http://") || href.starts_with("https://") {
                        html.push_str(" class=\"ext\"");
                    }
                    html.push('>');
                    let outer = std::mem::replace(&mut self.linked, true);
                    self.inline(label, html);
                    self.linked = outer;
                    html.push_str("</a>");
                }
            }
        }
    }

    fn wrapped(&mut self, tag: &str, inner: &[Inline], html: &mut String) {
        let _ = write!(html, "<{tag}>");
        self.inline(inner, html);
        let _ = write!(html, "</{tag}>");
    }

    /// Adds text to the passage of the most recent heading.
    fn remember(&mut self, text: &str) {
        if self.out.passages.is_empty() {
            self.out.passages.push(Passage::default());
        }
        if let Some(passage) = self.out.passages.last_mut() {
            if !passage.text.is_empty() {
                passage.text.push(' ');
            }
            passage.text.push_str(text);
        }
    }

    fn block(&mut self, block: &Block) {
        let mut html = String::new();
        match block {
            Block::Heading { level, content } => {
                let text = plain(content);
                let id = self.anchors.next(&text);
                self.out.headings.push(Heading {
                    level: *level,
                    id: id.clone(),
                    text: text.clone(),
                });
                if *level == 1 && self.out.title.is_none() {
                    self.out.title = Some(text);
                    return;
                }
                self.out.passages.push(Passage {
                    id: id.clone(),
                    heading: text,
                    text: String::new(),
                });
                // A page has one level-one heading, supplied by the layout.
                let level = (*level).clamp(2, 6);
                let _ = write!(html, "<h{level} id=\"{}\">", escaped(&id));
                self.inline(content, &mut html);
                let _ = writeln!(
                    html,
                    "<a class=\"anchor\" href=\"#{}\" aria-label=\"Link to this section\">#</a></h{level}>",
                    escaped(&id)
                );
            }
            Block::Paragraph(content) => {
                self.remember(&plain(content));
                html.push_str("<p>");
                self.inline(content, &mut html);
                html.push_str("</p>\n");
            }
            Block::Quote(blocks) => {
                self.out.html.push_str("<blockquote>");
                for block in blocks {
                    self.block(block);
                }
                html.push_str("</blockquote>\n");
            }
            Block::Rule => html.push_str("<hr>\n"),
            Block::List {
                start,
                tight,
                items,
            } => {
                let tasks = items.iter().any(|item| item.checked.is_some());
                let open = match start {
                    Some(1) => "<ol>\n".to_owned(),
                    Some(first) => format!("<ol start=\"{first}\">\n"),
                    None if tasks => "<ul class=\"tasks\">\n".to_owned(),
                    None => "<ul>\n".to_owned(),
                };
                self.out.html.push_str(&open);
                for item in items {
                    self.out.html.push_str(match item.checked {
                        Some(true) => "<li class=\"task done\">",
                        Some(false) => "<li class=\"task\">",
                        None => "<li>",
                    });
                    for block in &item.blocks {
                        match block {
                            Block::Paragraph(content) if *tight => {
                                self.remember(&plain(content));
                                let mut text = String::new();
                                self.inline(content, &mut text);
                                self.out.html.push_str(&text);
                            }
                            _ => self.block(block),
                        }
                    }
                    self.out.html.push_str("</li>\n");
                }
                html.push_str(if start.is_some() {
                    "</ol>\n"
                } else {
                    "</ul>\n"
                });
            }
            Block::Table {
                headers,
                alignments,
                rows,
            } => {
                let class = |column: usize| match alignments.get(column) {
                    Some(Alignment::Right) => " class=\"end\"",
                    Some(Alignment::Center) => " class=\"mid\"",
                    _ => "",
                };
                html.push_str("<div class=\"table\" tabindex=\"0\"><table>\n<thead><tr>");
                for (column, cell) in headers.iter().enumerate() {
                    let _ = write!(html, "<th scope=\"col\"{}>", class(column));
                    self.inline(cell, &mut html);
                    html.push_str("</th>");
                }
                html.push_str("</tr></thead>\n<tbody>\n");
                for row in rows {
                    html.push_str("<tr>");
                    for column in 0..headers.len() {
                        let _ = write!(html, "<td{}>", class(column));
                        if let Some(cell) = row.get(column) {
                            self.remember(&plain(cell));
                            self.inline(cell, &mut html);
                        }
                        html.push_str("</td>");
                    }
                    html.push_str("</tr>\n");
                }
                html.push_str("</tbody></table></div>\n");
            }
            Block::Code { tag, code } => match self.hooks.component(tag, code) {
                Some(component) => {
                    html.push_str(&component);
                    let entries = self.hooks.component_passages();
                    if !entries.is_empty() {
                        // Later text still belongs to the section the component sits in.
                        let section = self.out.passages.last().map(|passage| Passage {
                            id: passage.id.clone(),
                            heading: passage.heading.clone(),
                            text: String::new(),
                        });
                        self.out.passages.extend(entries);
                        self.out.passages.extend(section);
                    }
                }
                None => html.push_str(&code_block(tag, code)),
            },
        }
        self.out.html.push_str(&html);
    }
}

/// Renders a Markdown source. Links and site components go through `hooks`.
pub fn render(source: &str, hooks: &mut dyn Hooks) -> Output {
    let mut renderer = Renderer::new(hooks);
    for block in &parse(source).blocks {
        renderer.block(block);
    }
    renderer.out
}

/// Renders parsed inline content, such as a table cell taken from another document.
pub fn inline_html(items: &[Inline], hooks: &mut dyn Hooks) -> String {
    let mut renderer = Renderer::new(hooks);
    let mut html = String::new();
    renderer.inline(items, &mut html);
    html
}

/// Renders inline Markdown such as a caption, without a surrounding paragraph.
pub fn render_inline(source: &str, hooks: &mut dyn Hooks) -> String {
    let mut renderer = Renderer::new(hooks);
    let mut html = String::new();
    for block in &parse(source).blocks {
        if let Block::Paragraph(content) = block {
            if !html.is_empty() {
                html.push(' ');
            }
            renderer.inline(content, &mut html);
        }
    }
    html
}
