//! ProseMirror-style JSON: `{"type":"doc","content":[...]}` with `paragraph`, `heading`,
//! `bullet_list`, `ordered_list`, `task_list`, `blockquote`, `code_block`, `image` and
//! `horizontal_rule` nodes, `hard_break` inlines and `strong`/`em`/`underline`/`strike`/`code`/
//! `link`/`mention` marks. Reading is lenient: camelCase node names, `bold`/`italic` mark names and
//! unknown containers (their text is kept) are accepted, and tables become one line per row.

use super::doc::{Block, BlockKind, Doc, MAX_INDENT, Marks, Run};
use super::safe_url;
use crate::ipc::json::{JsonValue, parse_json, to_json_string};

/// Deepest node nesting read; anything below is ignored.
const MAX_DEPTH: usize = 64;

fn obj(pairs: Vec<(&str, JsonValue)>) -> JsonValue {
    JsonValue::Object(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}
fn text_value(s: &str) -> JsonValue {
    JsonValue::String(s.to_owned())
}
fn node(kind: &str, content: Vec<JsonValue>) -> JsonValue {
    let mut pairs = vec![("type", text_value(kind))];
    if !content.is_empty() {
        pairs.push(("content", JsonValue::Array(content)));
    }
    obj(pairs)
}
fn node_attrs(kind: &str, attrs: JsonValue, content: Vec<JsonValue>) -> JsonValue {
    let mut pairs = vec![("type", text_value(kind)), ("attrs", attrs)];
    if !content.is_empty() {
        pairs.push(("content", JsonValue::Array(content)));
    }
    obj(pairs)
}

fn mark_nodes(m: &Marks) -> Vec<JsonValue> {
    let mut out = Vec::new();
    if let Some(url) = &m.link {
        out.push(node_attrs(
            "link",
            obj(vec![("href", text_value(url))]),
            vec![],
        ));
    }
    if let Some(id) = &m.mention {
        out.push(node_attrs(
            "mention",
            obj(vec![("id", text_value(id))]),
            vec![],
        ));
    }
    for (on, name) in [
        (m.bold, "strong"),
        (m.italic, "em"),
        (m.underline, "underline"),
        (m.strike, "strike"),
        (m.code, "code"),
    ] {
        if on {
            out.push(node(name, vec![]));
        }
    }
    out
}

/// Inline content of a block: text nodes with marks and `hard_break` for each newline.
fn inline_nodes(runs: &[Run]) -> Vec<JsonValue> {
    let mut out = Vec::new();
    for run in runs {
        let marks = mark_nodes(&run.marks);
        for (i, part) in run.text.split('\n').enumerate() {
            if i > 0 {
                out.push(node("hard_break", vec![]));
            }
            if part.is_empty() {
                continue;
            }
            let mut pairs = vec![("type", text_value("text")), ("text", text_value(part))];
            if !marks.is_empty() {
                pairs.push(("marks", JsonValue::Array(marks.clone())));
            }
            out.push(obj(pairs));
        }
    }
    out
}

#[derive(PartialEq, Clone, Copy)]
enum ListKind {
    Bullet,
    Numbered,
    Task,
}
impl ListKind {
    fn of(kind: &BlockKind) -> Option<Self> {
        match kind {
            BlockKind::Bullet => Some(Self::Bullet),
            BlockKind::Numbered => Some(Self::Numbered),
            BlockKind::Task { .. } => Some(Self::Task),
            _ => None,
        }
    }
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Bullet => ("bullet_list", "list_item"),
            Self::Numbered => ("ordered_list", "list_item"),
            Self::Task => ("task_list", "task_item"),
        }
    }
}

/// A list being built: its items, each as the content of one `list_item`.
struct Frame {
    kind: ListKind,
    indent: u8,
    items: Vec<(JsonValue, Vec<JsonValue>)>,
}
impl Frame {
    fn finish(self) -> JsonValue {
        let (list, item) = self.kind.names();
        let items = self
            .items
            .into_iter()
            .map(|(head, nested)| {
                let mut content = vec![head];
                content.extend(nested);
                let task_attrs = match self.kind {
                    ListKind::Task => Some(head_checked(&content[0])),
                    _ => None,
                };
                match task_attrs {
                    Some(checked) => node_attrs(
                        item,
                        obj(vec![("checked", JsonValue::Bool(checked))]),
                        strip_marker(content),
                    ),
                    None => node(item, content),
                }
            })
            .collect();
        node(list, items)
    }
}
// The checked state rides on the paragraph through a private attribute, removed on output.
fn head_checked(paragraph: &JsonValue) -> bool {
    paragraph
        .get("attrs")
        .and_then(|a| a.get("checked"))
        .and_then(JsonValue::as_bool)
        .unwrap_or(false)
}
fn strip_marker(mut content: Vec<JsonValue>) -> Vec<JsonValue> {
    if let Some(JsonValue::Object(pairs)) = content.first_mut() {
        pairs.retain(|(k, _)| k != "attrs");
    }
    content
}

fn close_to(stack: &mut Vec<Frame>, out: &mut Vec<JsonValue>, keep: usize) {
    while stack.len() > keep {
        let Some(frame) = stack.pop() else { break };
        let list = frame.finish();
        match stack.last_mut().and_then(|f| f.items.last_mut()) {
            Some((_, nested)) => nested.push(list),
            None => out.push(list),
        }
    }
}

/// The document as ProseMirror JSON.
#[must_use]
pub fn render(doc: &Doc) -> JsonValue {
    let mut out = Vec::new();
    let mut stack: Vec<Frame> = Vec::new();
    for block in &doc.blocks {
        let inline = inline_nodes(&block.runs);
        if let Some(kind) = ListKind::of(&block.kind) {
            let indent = block.indent.min(MAX_INDENT);
            // Close lists that are deeper, or of another kind at this depth.
            while let Some(top) = stack.last() {
                if top.indent > indent || (top.indent == indent && top.kind != kind) {
                    let keep = stack.len() - 1;
                    close_to(&mut stack, &mut out, keep);
                } else {
                    break;
                }
            }
            if stack.last().is_none_or(|f| f.indent < indent) {
                stack.push(Frame {
                    kind,
                    indent,
                    items: Vec::new(),
                });
            }
            let mut head = node("paragraph", inline);
            if let BlockKind::Task { checked } = block.kind {
                head = node_attrs(
                    "paragraph",
                    obj(vec![("checked", JsonValue::Bool(checked))]),
                    head.get("content")
                        .and_then(JsonValue::as_array)
                        .map(<[JsonValue]>::to_vec)
                        .unwrap_or_default(),
                );
            }
            if let Some(frame) = stack.last_mut() {
                frame.items.push((head, Vec::new()));
            }
            continue;
        }
        close_to(&mut stack, &mut out, 0);
        out.push(match &block.kind {
            BlockKind::Heading(level) => node_attrs(
                "heading",
                obj(vec![("level", JsonValue::Number(f64::from(*level)))]),
                inline,
            ),
            BlockKind::Quote => node("blockquote", vec![node("paragraph", inline)]),
            BlockKind::Code { lang } => {
                let body = block.text();
                let content = if body.is_empty() {
                    vec![]
                } else {
                    vec![obj(vec![
                        ("type", text_value("text")),
                        ("text", text_value(&body)),
                    ])]
                };
                node_attrs(
                    "code_block",
                    obj(vec![("language", text_value(lang))]),
                    content,
                )
            }
            BlockKind::Image { src, alt } => node_attrs(
                "image",
                obj(vec![("src", text_value(src)), ("alt", text_value(alt))]),
                vec![],
            ),
            BlockKind::Rule => node("horizontal_rule", vec![]),
            _ => node("paragraph", inline),
        });
    }
    close_to(&mut stack, &mut out, 0);
    node("doc", out)
}

/// The document as compact ProseMirror JSON text.
#[must_use]
pub fn render_string(doc: &Doc) -> String {
    to_json_string(&render(doc))
}

/// The note body the original stores: the document plus a `plainText` mirror for search.
#[must_use]
pub fn note_json(doc: &Doc) -> JsonValue {
    let mut value = render(doc);
    if let JsonValue::Object(pairs) = &mut value {
        pairs.push(("plainText".to_owned(), text_value(&doc.plain_text())));
    }
    value
}

fn type_of(n: &JsonValue) -> &str {
    n.get("type").and_then(JsonValue::as_str).unwrap_or("")
}
fn children(n: &JsonValue) -> &[JsonValue] {
    n.get("content")
        .and_then(JsonValue::as_array)
        .unwrap_or(&[])
}
fn attr_text<'a>(n: &'a JsonValue, name: &str) -> Option<&'a str> {
    n.get("attrs")
        .and_then(|a| a.get(name))
        .and_then(JsonValue::as_str)
}

fn apply_mark(marks: &mut Marks, m: &JsonValue) {
    match type_of(m) {
        "strong" | "bold" | "b" => marks.bold = true,
        "em" | "italic" | "i" => marks.italic = true,
        "underline" | "u" => marks.underline = true,
        "strike" | "strikethrough" | "s" => marks.strike = true,
        "code" => marks.code = true,
        "link" => {
            marks.link = attr_text(m, "href").and_then(safe_url);
        }
        "mention" => marks.mention = attr_text(m, "id").map(str::to_owned),
        _ => {}
    }
}

/// Where parsed blocks go, with the paragraph being collected.
struct Reader {
    blocks: Vec<Block>,
}

impl Reader {
    /// Inline runs of `parent`; pictures inside text are returned as separate blocks.
    fn runs(&self, parent: &JsonValue, runs: &mut Vec<Run>, images: &mut Vec<(usize, Block)>) {
        for n in children(parent) {
            match type_of(n) {
                "text" => {
                    let mut marks = Marks::default();
                    if let Some(list) = n.get("marks").and_then(JsonValue::as_array) {
                        for m in list {
                            apply_mark(&mut marks, m);
                        }
                    }
                    if let Some(t) = n.get("text").and_then(JsonValue::as_str) {
                        push_after(runs, images, t, marks);
                    }
                }
                "hard_break" | "hardBreak" | "br" => {
                    push_after(runs, images, "\n", Marks::default());
                }
                "mention" => {
                    let label = attr_text(n, "label").or(attr_text(n, "id")).unwrap_or("");
                    let marks = Marks {
                        mention: attr_text(n, "id").map(str::to_owned),
                        ..Marks::default()
                    };
                    let name = format!("@{}", label.trim_start_matches('@'));
                    push_after(runs, images, &name, marks);
                }
                "image" => match image_block(n) {
                    Some(image) => images.push((runs.len(), image)),
                    None => {
                        let alt = attr_text(n, "alt").unwrap_or("");
                        push_after(runs, images, alt, Marks::default());
                    }
                },
                _ => self.runs(n, runs, images),
            }
        }
    }

    fn paragraph_like(&mut self, n: &JsonValue, kind: BlockKind, indent: u8) {
        let mut runs = Vec::new();
        let mut images = Vec::new();
        self.runs(n, &mut runs, &mut images);
        let mut block = Block::new(kind);
        block.indent = indent;
        block.runs = runs;
        if images.is_empty() {
            self.blocks.push(block);
            return;
        }
        // Pictures split the text around them.
        let mut rest = block.runs.clone();
        let mut taken = 0;
        for (at, image) in images {
            let tail = rest.split_off(at - taken);
            taken = at;
            if !rest.is_empty() {
                let mut part = Block::new(block.kind.clone());
                part.indent = indent;
                part.runs = std::mem::take(&mut rest);
                self.blocks.push(part);
            }
            self.blocks.push(image);
            rest = tail;
        }
        if !rest.is_empty() {
            let mut part = Block::new(block.kind);
            part.indent = indent;
            part.runs = rest;
            self.blocks.push(part);
        }
    }

    /// Adds a later paragraph of a list item to the block at `at`, keeping its pictures in place.
    fn continue_item(&mut self, at: &mut usize, part: &JsonValue, kind: &BlockKind, indent: u8) {
        let mut runs = Vec::new();
        let mut images = Vec::new();
        self.runs(part, &mut runs, &mut images);
        let mut taken = 0;
        let mut separate = true;
        for (split, image) in images {
            let tail = runs.split_off(split - taken);
            taken = split;
            self.continue_text(at, runs, kind, indent, separate);
            *at = self.blocks.len();
            self.blocks.push(image);
            separate = false;
            runs = tail;
        }
        self.continue_text(at, runs, kind, indent, separate);
    }

    /// Appends `runs` to the text block at `at`, after a line break when `separate`, or starts a
    /// new item block when `at` is a picture.
    fn continue_text(
        &mut self,
        at: &mut usize,
        runs: Vec<Run>,
        kind: &BlockKind,
        indent: u8,
        separate: bool,
    ) {
        match self.blocks.get_mut(*at) {
            Some(block) if block.kind.has_text() => {
                if separate {
                    push_run(&mut block.runs, "\n", Marks::default());
                }
                for run in runs {
                    push_run(&mut block.runs, &run.text, run.marks);
                }
            }
            _ if !runs.is_empty() => {
                let mut block = Block::new(kind.clone());
                block.indent = indent;
                block.runs = runs;
                *at = self.blocks.len();
                self.blocks.push(block);
            }
            _ => {}
        }
    }

    fn list(&mut self, n: &JsonValue, kind: &BlockKind, indent: u8, depth: usize) {
        let indent = indent.min(MAX_INDENT);
        for item in children(n) {
            let checked = item
                .get("attrs")
                .and_then(|a| a.get("checked").or_else(|| a.get("done")))
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let item_kind = match kind {
                BlockKind::Task { .. } => BlockKind::Task { checked },
                other => other.clone(),
            };
            let mut head: Option<usize> = None;
            for part in children(item) {
                match type_of(part) {
                    "bullet_list" | "bulletList" | "ordered_list" | "orderedList" | "task_list"
                    | "taskList" => self.block(part, indent + 1, depth + 1),
                    _ => match head {
                        None => {
                            let before = self.blocks.len();
                            if type_of(part) == "image" {
                                self.block(part, indent, depth + 1);
                            } else {
                                self.paragraph_like(part, item_kind.clone(), indent);
                            }
                            // Later paragraphs continue the last block the first one made.
                            if self.blocks.len() > before {
                                head = Some(self.blocks.len() - 1);
                            }
                        }
                        // More paragraphs in one item continue it after a line break.
                        Some(mut at) => {
                            self.continue_item(&mut at, part, &item_kind, indent);
                            head = Some(at);
                        }
                    },
                }
            }
            if head.is_none() && children(item).is_empty() {
                let mut b = Block::new(item_kind);
                b.indent = indent;
                self.blocks.push(b);
            }
        }
    }

    fn block(&mut self, n: &JsonValue, indent: u8, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        match type_of(n) {
            "paragraph" => self.paragraph_like(n, BlockKind::Paragraph, 0),
            "heading" => {
                let level = n
                    .get("attrs")
                    .and_then(|a| a.get("level"))
                    .and_then(JsonValue::as_i64)
                    .unwrap_or(1)
                    .clamp(1, 3);
                self.paragraph_like(n, BlockKind::Heading(level as u8), 0);
            }
            "bullet_list" | "bulletList" => self.list(n, &BlockKind::Bullet, indent, depth),
            "ordered_list" | "orderedList" => self.list(n, &BlockKind::Numbered, indent, depth),
            "task_list" | "taskList" => {
                self.list(n, &BlockKind::Task { checked: false }, indent, depth);
            }
            "blockquote" => {
                for child in children(n) {
                    if type_of(child) == "paragraph" {
                        self.paragraph_like(child, BlockKind::Quote, 0);
                    } else {
                        self.block(child, 0, depth + 1);
                    }
                }
            }
            "code_block" | "codeBlock" => {
                let lang = attr_text(n, "language").unwrap_or("").to_owned();
                let body: String = children(n)
                    .iter()
                    .filter_map(|c| c.get("text").and_then(JsonValue::as_str))
                    .collect();
                self.blocks
                    .push(Block::plain(BlockKind::Code { lang }, &body));
            }
            "image" => match image_block(n) {
                Some(image) => self.blocks.push(image),
                None => {
                    let alt = attr_text(n, "alt").unwrap_or("");
                    if !alt.is_empty() {
                        self.blocks.push(Block::plain(BlockKind::Paragraph, alt));
                    }
                }
            },
            "horizontal_rule" | "horizontalRule" | "rule" => {
                self.blocks.push(Block::new(BlockKind::Rule));
            }
            "table" => {
                for row in children(n) {
                    let cells: Vec<String> = children(row)
                        .iter()
                        .map(|cell| {
                            let mut runs = Vec::new();
                            self.runs(cell, &mut runs, &mut Vec::new());
                            runs.iter().map(|r| r.text.as_str()).collect::<String>()
                        })
                        .collect();
                    self.blocks
                        .push(Block::plain(BlockKind::Paragraph, &cells.join(" | ")));
                }
            }
            "text" | "hard_break" | "hardBreak" => {
                self.paragraph_like(&node("paragraph", vec![n.clone()]), BlockKind::Paragraph, 0);
            }
            _ => {
                // Unknown container: keep whatever its children hold.
                if children(n).iter().any(|c| type_of(c) == "text") {
                    self.paragraph_like(n, BlockKind::Paragraph, 0);
                } else {
                    for child in children(n) {
                        self.block(child, indent, depth + 1);
                    }
                }
            }
        }
    }
}

/// The picture node `n`, unless its address may not be kept.
fn image_block(n: &JsonValue) -> Option<Block> {
    let src = attr_text(n, "src").unwrap_or("");
    let src = if src.is_empty() {
        String::new()
    } else {
        safe_url(src)?
    };
    Some(Block::new(BlockKind::Image {
        src,
        alt: attr_text(n, "alt").unwrap_or("").to_owned(),
    }))
}

/// [`push_run`], but never joining text across a picture that sits at the end of `runs`.
fn push_after(runs: &mut Vec<Run>, images: &[(usize, Block)], text: &str, marks: Marks) {
    if !text.is_empty() && images.last().is_some_and(|(at, _)| *at == runs.len()) {
        runs.push(Run {
            text: text.to_owned(),
            marks,
        });
    } else {
        push_run(runs, text, marks);
    }
}

fn push_run(runs: &mut Vec<Run>, text: &str, marks: Marks) {
    if text.is_empty() {
        return;
    }
    match runs.last_mut() {
        Some(last) if last.marks == marks => last.text.push_str(text),
        _ => runs.push(Run {
            text: text.to_owned(),
            marks,
        }),
    }
}

/// Reads a ProseMirror document. `None` unless the value is a `doc` node.
#[must_use]
pub fn parse(value: &JsonValue) -> Option<Doc> {
    if type_of(value) != "doc" {
        return None;
    }
    let mut reader = Reader { blocks: Vec::new() };
    for n in children(value) {
        reader.block(n, 0, 1);
    }
    Some(Doc::from_blocks(reader.blocks))
}

/// Reads ProseMirror JSON text.
#[must_use]
pub fn parse_str(source: &str) -> Option<Doc> {
    parse(&parse_json(source).ok()?)
}
