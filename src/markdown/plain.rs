use super::{Block, Document, Inline};

impl Document {
    /// The words alone on one line, without marks, addresses of links or numbers of lists: for the
    /// line under a name in a list, a notification, or a search. Reading stops after `limit`
    /// characters, so a long text costs no more than a short one, and "…" ends what is cut.
    ///
    /// ```
    /// use rusty_gui::markdown::parse;
    /// let text = parse("# Room two\n\n- the **map** goes [left](https://example.com)\n- benches stay");
    /// assert_eq!(text.plain_text(200), "Room two the map goes left benches stay");
    /// assert_eq!(text.plain_text(8), "Room two…");
    /// ```
    pub fn plain_text(&self, limit: usize) -> String {
        let mut line = Line {
            text: String::new(),
            left: limit,
            space: false,
            cut: false,
        };
        line.blocks(&self.blocks);
        if line.cut {
            line.text.push('…');
        }
        line.text
    }
}

struct Line {
    text: String,
    left: usize,
    space: bool,
    cut: bool,
}
impl Line {
    fn words(&mut self, text: &str) {
        for c in text.chars() {
            if c.is_whitespace() {
                self.space = true;
                continue;
            }
            if self.left == 0 {
                self.cut = true;
                return;
            }
            if std::mem::take(&mut self.space) && !self.text.is_empty() {
                self.left -= 1;
                if self.left == 0 {
                    self.cut = true;
                    return;
                }
                self.text.push(' ');
            }
            self.left -= 1;
            self.text.push(c);
        }
    }
    fn inlines(&mut self, inlines: &[Inline]) {
        for inline in inlines {
            match inline {
                Inline::Text(text) | Inline::Code(text) => self.words(text),
                Inline::Bold(inside) | Inline::Italic(inside) | Inline::Strike(inside) => {
                    self.inlines(inside)
                }
                Inline::Link { label, .. } => self.inlines(label),
            }
        }
    }
    fn blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            if self.cut {
                return;
            }
            self.space = true;
            match block {
                Block::Heading { content, .. } | Block::Paragraph(content) => self.inlines(content),
                Block::Quote(inside) => self.blocks(inside),
                Block::Rule => {}
                Block::List { items, .. } => {
                    for item in items {
                        self.blocks(&item.blocks);
                    }
                }
                Block::Table { headers, rows, .. } => {
                    for cell in headers.iter().chain(rows.iter().flatten()) {
                        self.space = true;
                        self.inlines(cell);
                    }
                }
                Block::Code { code, .. } => self.words(code),
            }
        }
    }
}
