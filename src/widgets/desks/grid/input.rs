use super::*;
use Part::*;
impl DataGrid {
    fn menu(&mut self, k: usize, p: P) {
        self.active = k;
        let mut labels = vec![
            "Ascending",
            "Descending",
            "",
            if self.group.is_some() {
                "Ungroup"
            } else {
                "Group rows"
            },
        ];
        if !self.fold.is_empty() {
            labels.push("Expand all")
        }
        labels.push("Filter");
        if self.filter.is_some() {
            labels.push("Clear filter")
        }
        labels.push("");
        if !self.layout.cards
            && self.order.len() > 1
            && k + 1 != self.pin
            && k + 1 < self.order.len()
        {
            labels.push("Freeze through")
        }
        if !self.layout.cards && self.layout.pin > 0. {
            labels.push("Unfreeze")
        }
        if self.order.len() > 1 {
            labels.push("Hide column")
        }
        if self.order.len() < self.headers.len() {
            labels.push("Show all")
        }
        self.hits.popup(p, labels);
    }
    fn column(&mut self, cmd: &str) {
        let Some(&k) = self.order.get(self.active) else {
            return;
        };
        match cmd {
            "Ascending" | "Descending" => self.sort = Some((k, cmd == "Descending")),
            "Expand all" => self.fold.clear(),
            "Group rows" => self.group = Some(k),
            "Ungroup" => self.group = None,
            "Filter" => {
                self.filtering = true;
                self.hits.edit("Contains", "");
                return;
            }
            "Clear filter" => self.filter = None,
            "Freeze through" => self.pin = self.active + 1,
            "Unfreeze" => self.pin = 0,
            "Hide column" if self.order.len() > 1 => {
                self.order.remove(self.active);
            }
            "Show all" => self.order = (0..self.headers.len()).collect(),
            _ => return,
        }
        self.fold.clear();
        self.rebuild()
    }
    fn edit(&mut self) {
        if self.visible.is_empty() || self.order.is_empty() {
            return;
        }
        let (r, k) = self.cursor;
        let value = self.value(r, k).to_owned();
        let col = self.order[k];
        if self.kinds[col] == CellKind::Check {
            self.write((self.visible[r], col), (value != "true").to_string(), true)
        } else {
            self.filtering = false;
            self.hits.edit(&self.headers[col], &value)
        }
    }
    fn write(&mut self, (id, k): Pos, v: String, save: bool) {
        if self.kinds[k] == CellKind::Status {
            self.statuses.add(&v)
        }
        let row = &mut self.rows[id];
        if row.len() <= k {
            row.resize(k + 1, String::new())
        }
        let old = std::mem::replace(&mut row[k], v);
        if save {
            self.undo.push(((id, k), old))
        }
        self.changed = true;
        self.edit_at = Some((id, k));
        self.choice = None;
        let detail = self.detail;
        let page = self.phone_page;
        let offset = self.layout.offset;
        if self.group.is_some() || self.sort.is_some() || self.filter.is_some() {
            self.rebuild();
            self.layout.offset = offset;
            self.phone_page = page
        }
        if let Some(r) = self.visible.iter().position(|&v| v == id) {
            self.detail = detail;
            self.select(
                (
                    r,
                    self.order.iter().position(|&v| v == k).unwrap_or_default(),
                ),
                false,
            )
        }
    }
    fn fold(&mut self, i: usize) {
        if let Some(Line::Group(name, ..)) = self.lines.get(i) {
            if !self.fold.remove(name) {
                self.fold.insert(name.clone());
            }
            let offset = self.layout.offset;
            self.rebuild();
            self.layout.offset = offset
        }
    }
    fn resize(&mut self, k: usize, w: f32, c: &UiContext) {
        self.widths[self.order[k]] = w.max(c.theme.spacing.s8 * 4.)
    }
    pub(super) fn event(&mut self, e: &Event, c: &UiContext) -> EventResponse {
        use Input::*;
        let (r, k) = self.cursor;
        let s = c.theme.spacing;
        let cap = (self.layout.body.height / self.layout.row).floor().max(1.) as usize;
        if let Some(editor) = &self.hits.editor {
            if let Event::PointerDown { pos, .. } = e {
                match self.hits.at(*pos) {
                    Some(Part::Cancel) => {
                        self.hits.editor = None;
                        return feedback();
                    }
                    Some(Apply) => {
                        let value = editor.value().to_owned();
                        self.hits.editor = None;
                        self.submit(value);
                        return feedback();
                    }
                    _ => {}
                }
            }
        }
        match self.hits.input(e, c) {
            Done(res) => return res,
            Down(part, pos, button, m) => match part {
                Cell(p) => {
                    self.select(p, m.shift);
                    if button == MouseButton::Right {
                        self.menu(p.1, pos)
                    }
                }
                Card(row) => self.select((row, 0), false),
                Grip(j) => {
                    let g = c.theme.control_heights.xs + c.control_height();
                    for i in 0..self.order.len() {
                        if let Some(b) = self.hits.rect(Title(i)) {
                            self.widths[self.order[i]] = b.width + g
                        }
                    }
                    self.resize = self.widths[self.order[j]]
                }
                _ => {}
            },
            Move(pos) => {
                if let Some((part, start)) = self.hits.down {
                    match part {
                        Cell(_) => {
                            if let Some(Cell(p)) = self.hits.at(pos) {
                                self.select(p, true)
                            }
                        }
                        Grip(j) => self.resize(j, self.resize + pos.x - start.x, c),
                        Card(_) => {
                            if let Some(Card(row)) = self.hits.at(pos) {
                                self.select((row, self.order.len().saturating_sub(1)), true)
                            }
                        }
                        _ => {}
                    }
                }
                return repaint();
            }
            Up(part, start, pos) => {
                let hit = self.hits.at(pos);
                if matches!(part, Cell(_) | Card(_)) && hit.is_some() {
                    self.choose()
                }
                match part {
                    Title(j) => {
                        if let Some(Title(to)) = hit {
                            if j != to {
                                let id = self.order.remove(j);
                                self.order.insert(to, id);
                                self.select((r, to), false)
                            } else {
                                self.active = j;
                                self.column(if self.sort == Some((self.order[j], false)) {
                                    "Descending"
                                } else {
                                    "Ascending"
                                })
                            }
                        }
                    }
                    Menu(j) => self.menu(j, pos),
                    Cell((_, j))
                        if hit == Some(part)
                            && self.anchor == self.cursor
                            && (start.x - pos.x).abs() < s.s1
                            && (start.y - pos.y).abs() < s.s1
                            && self.kinds[self.order[j]] == CellKind::Check =>
                    {
                        self.edit()
                    }
                    Band(i) => self.fold(i),
                    Card(row) if self.anchor.0 == self.cursor.0 => {
                        self.detail = true;
                        self.select((row, 0), false)
                    }
                    Field(j) => {
                        self.select((r, j), false);
                        self.edit()
                    }
                    ClearFilter => self.column("Clear filter"),
                    Back => self.detail = false,
                    Options if !self.order.is_empty() => self.menu(k, pos),
                    Next | Previous => {
                        let forward = part == Next;
                        if self.detail {
                            self.select(
                                (
                                    r,
                                    if forward {
                                        k + cap
                                    } else {
                                        k.saturating_sub(cap)
                                    },
                                ),
                                false,
                            )
                        } else if forward {
                            self.phone_page += 1
                        } else {
                            self.phone_page = self.phone_page.saturating_sub(1)
                        }
                    }
                    _ => {}
                }
            }
            Double(Cell(p)) => {
                self.select(p, false);
                self.edit()
            }
            Double(_) => {}
            Wheel(dx, dy, m) if !c.compact => {
                let v = &mut self.layout;
                let old = v.offset;
                v.offset.x = (old.x + dx + if m.shift { dy } else { 0. }).clamp(0., v.limit.x);
                if !m.shift {
                    v.offset.y = (old.y + dy).clamp(0., v.limit.y)
                }
                return if old == v.offset {
                    EventResponse::IGNORED
                } else {
                    EventResponse::HANDLED_REPAINT
                };
            }
            Wheel(..) => return EventResponse::IGNORED,
            Command(cmd) => self.column(cmd),
            Cancel => {}
            Submit(v, tab) => {
                self.submit(v);
                if tab {
                    let (r, k) = self.cursor;
                    self.select(
                        if k + 1 >= self.order.len() {
                            (r + 1, 0)
                        } else {
                            (r, k + 1)
                        },
                        false,
                    );
                    self.reveal = true
                }
            }
            Press(key, m) => {
                let n = self.order.len();
                if n == 0 {
                    return EventResponse::IGNORED;
                }
                let next = match key {
                    Key::ArrowDown if m.alt => {
                        self.menu(
                            k,
                            self.hits
                                .rect(Menu(k))
                                .or_else(|| self.hits.rect(Options))
                                .unwrap_or(self.hits.bounds)
                                .center(),
                        );
                        return feedback();
                    }
                    Key::ArrowLeft | Key::ArrowRight if m.alt => {
                        let right = key == Key::ArrowRight;
                        if m.shift {
                            self.resize(
                                k,
                                self.widths[self.order[k]] + if right { s.s4 } else { -s.s4 },
                                c,
                            );
                            return feedback();
                        }
                        let to = if right {
                            (k + 1).min(n - 1)
                        } else {
                            k.saturating_sub(1)
                        };
                        self.order.swap(k, to);
                        (r, to)
                    }
                    Key::ArrowLeft => (r, k.saturating_sub(1)),
                    Key::ArrowRight => (r, k + 1),
                    Key::ArrowUp => (r.saturating_sub(1), k),
                    Key::ArrowDown => (r + 1, k),
                    Key::Home => (r, 0),
                    Key::End => (r, n - 1),
                    Key::PageDown => (r + cap, k),
                    Key::PageUp => (r.saturating_sub(cap), k),
                    Key::Enter => {
                        if self.lines.is_empty() && self.filter.is_some() {
                            self.column("Clear filter")
                        } else if c.compact && !self.detail {
                            self.detail = !self.visible.is_empty()
                        } else {
                            self.edit()
                        }
                        return feedback();
                    }
                    Key::Escape => {
                        self.detail = false;
                        return feedback();
                    }
                    Key::Character('c') if m.primary() => {
                        let _ = SystemClipboard::new().write_text(&self.tsv());
                        return feedback();
                    }
                    Key::Character('z') if m.primary() => {
                        if let Some((at, v)) = self.undo.pop() {
                            self.write(at, v, false)
                        }
                        return feedback();
                    }
                    Key::Character(' ') if self.group.is_some() => {
                        let entry = self
                            .lines
                            .iter()
                            .position(|l| matches!(l,Line::Row(row) if *row==r))
                            .unwrap_or(self.lines.len());
                        if let Some(i) = self.lines[..entry]
                            .iter()
                            .rposition(|l| matches!(l, Line::Group(..)))
                        {
                            self.fold(i)
                        }
                        return feedback();
                    }
                    _ => return EventResponse::IGNORED,
                };
                self.select(next, m.shift);
                self.choose();
                self.reveal = true;
                if c.compact && !self.detail {
                    self.phone_page = self.cursor.0 / cap
                }
            }
        }
        feedback()
    }
    fn submit(&mut self, v: String) {
        if self.filtering {
            self.filter = (!v.is_empty()).then(|| (self.order[self.active], v.to_lowercase()));
            self.filtering = false;
            self.rebuild()
        } else {
            self.write(
                (self.visible[self.cursor.0], self.order[self.cursor.1]),
                v,
                true,
            )
        }
    }
}
