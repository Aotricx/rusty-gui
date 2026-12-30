use super::*;
use Action::*;
impl FormulaSheet {
    fn edit(&mut self) {
        self.hits.edit("Formula bar", self.data.raw(self.cursor))
    }
    fn tools(&mut self, p: P, c: &UiContext) {
        let mut tools = vec![
            "General",
            "Two decimals",
            "Percent",
            "Currency",
            "Copy",
            "Paste",
            "Clear",
        ];
        if self.hits.bounds.height
            < (c.control_height() + c.theme.spacing.touch_gap) * tools.len() as f32
        {
            tools.truncate(4)
        } else {
            tools.insert(6, "");
            tools.insert(4, "")
        }
        self.hits.popup(p, tools)
    }
    fn copy(&self) {
        let _ = SystemClipboard::new().write_text(&self.tsv());
    }
    fn clipboard(&mut self) {
        if let Ok(Some(text)) = SystemClipboard::new().read_text() {
            self.paste(&text)
        }
    }
    fn apply(&mut self, cmd: &str) {
        let mut values = vec![];
        for p in points(range(self.cursor, self.anchor)) {
            let mut v = self.change(p, self.data.raw(p).into());
            match cmd {
                "Clear" => v.text.clear(),
                "Percent" => v.format = Format::Percent,
                "Currency" => v.format = Format::Currency,
                "Two decimals" => v.format = Format::Decimal,
                _ => v.format = Format::General,
            }
            values.push(v)
        }
        self.commit(values)
    }
    fn page(&mut self, k: Action) {
        let (r, col) = self.first;
        let (rows, cols) = self.room;
        let next = match k {
            UpPage => (r.saturating_sub(rows), col),
            DownPage => (r + rows, col),
            Left => (r, col.saturating_sub(cols)),
            _ => (r, col + cols),
        };
        self.first = next;
        self.select(next, false)
    }
    pub(super) fn event(&mut self, e: &Event, c: &UiContext) -> EventResponse {
        use Input::*;
        if self.hits.loading {
            return EventResponse::IGNORED;
        }
        if self.hits.editor.is_some() {
            if matches!(e, Event::KeyDown { key: Key::Tab, .. })
                || matches!(e,Event::PointerDown{pos,..}if self.completion.contains_half_open(*pos))
            {
                if let Some(text) = self.suggestion() {
                    if let Some(edit) = &mut self.hits.editor {
                        edit.set_value(&text);
                        edit.set_caret(text.chars().count())
                    }
                    return feedback();
                }
            }
        } else if self.hits.menu.is_none() && c.is_focused(self.id()) {
            if let Event::TextInput(text) = e {
                if text.contains(['\t', '\n']) {
                    self.paste(text);
                    return feedback();
                }
                self.edit()
            }
        }
        let (r, col) = self.cursor;
        match self.hits.input(e, c) {
            Done(res) => return res,
            Down(k, p, b, m) => {
                if let Cell(pos) = k {
                    self.select(pos, m.shift)
                }
                if b == MouseButton::Right {
                    self.tools(p, c)
                }
            }
            Move(p) => match (self.hits.down, self.hits.at(p)) {
                (Some((Fill, _)), Some(Cell(to))) => self.fill = Some(to),
                (Some((Cell(_), _)), Some(Cell(to))) => self.cursor = to,
                _ => return repaint(),
            },
            Up(Fill, _, _) => {
                if let Some(to) = self.fill.take() {
                    self.spread(to)
                }
            }
            Up(k, _, p) if self.hits.at(p) == Some(k) => match k {
                Formula => self.edit(),
                More => self.tools(p, c),
                Undo => self.undo(),
                Cell(_) => {}
                _ => self.page(k),
            },
            Double(Cell(at)) => {
                self.select(at, false);
                self.edit()
            }
            Submit(text, tab) => {
                self.commit(vec![self.change(self.cursor, text)]);
                self.select((r, col + usize::from(tab)), false)
            }
            Command(cmd) => match cmd {
                "Copy" => self.copy(),
                "Paste" => self.clipboard(),
                _ => self.apply(cmd),
            },
            Press(key, m) => {
                let p = match key {
                    Key::ArrowDown => (r + 1, col),
                    Key::ArrowUp => (r.saturating_sub(1), col),
                    Key::ArrowLeft => (r, col.saturating_sub(1)),
                    Key::ArrowRight => (r, col + 1),
                    Key::Home => (r, 0),
                    Key::End => (r, self.data.width.saturating_sub(1)),
                    Key::PageDown => (r + self.room.0, col),
                    Key::PageUp => (r.saturating_sub(self.room.0), col),
                    _ => {
                        match key {
                            Key::Character('c') if m.meta || m.ctrl => self.copy(),
                            Key::Character('v') if m.meta || m.ctrl => self.clipboard(),
                            Key::Character('z') if m.meta || m.ctrl => self.undo(),
                            Key::Character('m') => self.tools(
                                self.hits.rect(More).unwrap_or(self.hits.bounds).center(),
                                c,
                            ),
                            Key::Enter => self.edit(),
                            Key::Delete | Key::Backspace => self.apply("Clear"),
                            Key::Escape => {
                                self.fill = None;
                                self.hits.down = None;
                                self.anchor = self.cursor
                            }
                            _ => return EventResponse::IGNORED,
                        }
                        return feedback();
                    }
                };
                self.select(p, m.shift)
            }
            Wheel(dx, dy, m) if !c.compact => {
                let (dx, dy) = if m.shift { (dy, 0.) } else { (dx, dy) };
                let advance = |v: usize, d: f32| {
                    if d == 0. {
                        v
                    } else {
                        v.saturating_add_signed(d.signum() as isize)
                    }
                };
                let old = self.first;
                self.first = (
                    advance(old.0, dy).min(self.data.raw.len().saturating_sub(self.room.0)),
                    advance(old.1, dx).min(self.data.width.saturating_sub(self.room.1)),
                );
                return if old == self.first {
                    EventResponse::IGNORED
                } else {
                    EventResponse::HANDLED_REPAINT
                };
            }
            Wheel(..) => return EventResponse::IGNORED,
            _ => {}
        }
        feedback()
    }
}
