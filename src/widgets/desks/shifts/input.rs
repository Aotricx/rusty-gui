use super::*;
use Action::*;
impl ShiftBoard {
    fn edit_shift(&mut self) {
        if self.days.is_empty() {
            return;
        }
        let text = self.get(self.cursor).to_owned();
        self.grab = None;
        self.drag = None;
        self.hits.edit(
            "Hours and role",
            if text.is_empty() {
                "09:00-17:00 Shift"
            } else {
                &text
            },
        )
    }
    fn tools(&mut self, at: P) {
        self.drag = None;
        if self.days.is_empty() {
            return;
        }
        let occupied = !self.get(self.cursor).is_empty();
        let mut tools = vec!["Edit shift"];
        if occupied {
            tools.push("Move shift")
        }
        if !self.history.is_empty() {
            tools.extend(["", "Undo change"])
        }
        if occupied {
            tools.extend(["", "Clear shift"])
        }
        self.hits.popup(at, tools)
    }
    fn take(&mut self, at: Pos) {
        if let Some(p) = self.grab.take() {
            self.apply(at, self.get(p).into(), Some(p))
        } else if !self.get(at).is_empty() {
            self.grab = Some(at)
        } else {
            self.edit_shift()
        }
    }
    fn resize(&self, p: Pos, steps: i32) -> Option<String> {
        let mut job = Job::parse(self.get(p))?;
        job.end = (job.end + steps * 30).clamp(job.start + 30, job.start + 1410);
        Some(format!("{} {}", job.time().replace('–', "-"), job.role))
    }
    fn change_day(&mut self, forward: bool) {
        let n = self.room.1;
        let k = if forward {
            self.first.1 + n
        } else {
            self.first.1.saturating_sub(n)
        };
        self.first.1 = k.min(self.days.len().saturating_sub(n));
        self.cursor.1 = self.first.1
    }
    fn people_page(&mut self, next: bool) {
        let n = self.room.0;
        self.first.0 = if next {
            (self.first.0 + n).min(self.people.len().saturating_sub(n))
        } else {
            self.first.0.saturating_sub(n)
        };
        self.cursor.0 = (self.first.0 + 1).min(self.people.len())
    }
    pub(super) fn event(&mut self, e: &Event, c: &UiContext) -> EventResponse {
        use Input::*;
        let at = self.cursor;
        match self.hits.input(e, c) {
            Done(res) => return res,
            Down(k, pos, b, _) => {
                self.notice.clear();
                if let Slot(p) | Extend(p) = k {
                    self.select(p);
                    if b == MouseButton::Right {
                        self.tools(pos)
                    } else if !self.get(p).is_empty() && self.grab.is_none() {
                        self.drag = Some(Drag {
                            from: p,
                            resizing: k == Extend(p),
                            origin: pos,
                            proposed: None,
                            over: None,
                        })
                    }
                }
            }
            Move(p) => {
                if let Some(d) = self.drag.as_ref() {
                    let text = if d.resizing {
                        self.resize(
                            d.from,
                            ((p.x - d.origin.x) / c.theme.spacing.s3).round() as i32,
                        )
                    } else {
                        None
                    };
                    if let Some(d) = &mut self.drag {
                        d.proposed = text;
                        d.over = match self.hits.at(p) {
                            Some(Slot(to) | Extend(to)) => Some(to),
                            _ => None,
                        }
                    }
                } else {
                    return repaint();
                }
            }
            Up(k, _, p) => {
                if let Some(d) = self.drag.take() {
                    if d.resizing {
                        if let Some(text) = d.proposed {
                            self.apply(d.from, text, None)
                        }
                    } else if let Some(Slot(to) | Extend(to)) = self.hits.at(p) {
                        if to == d.from {
                            self.take(to)
                        } else {
                            self.apply(to, self.get(d.from).into(), Some(d.from))
                        }
                    }
                } else if self.hits.at(p) == Some(k) {
                    match k {
                        Slot(to) | Extend(to) => self.take(to),
                        More => self.tools(p),
                        Prev | Next => self.change_day(k == Next),
                        Earlier | Later => self.people_page(k == Later),
                        Day(j) => {
                            self.cursor.1 = j;
                            if !c.compact {
                                self.one = !self.one
                            }
                            self.first.1 = j
                        }
                        View => {
                            self.one = !self.one;
                            self.first.1 = self.cursor.1
                        }
                    }
                }
            }
            Double(Slot(p) | Extend(p)) => {
                self.select(p);
                self.edit_shift()
            }
            Submit(text, _) => {
                if !text.trim().is_empty() && Job::parse(&text).is_none() {
                    self.notice = "Check time".into();
                    self.hits.edit("HH:MM-HH:MM Role", &text)
                } else {
                    self.apply(at, text.trim().to_owned(), None)
                }
            }
            Command(cmd) => match cmd {
                "Edit shift" => self.edit_shift(),
                "Move shift" => self.take(at),
                "Clear shift" => self.apply(at, String::new(), None),
                _ => self.undo(),
            },
            Wheel(_, dy, _) if !c.compact && dy != 0. && self.people.len() > self.room.0 => {
                self.first.0 = self
                    .first
                    .0
                    .saturating_add_signed(dy.signum() as isize)
                    .min(self.people.len() - self.room.0);
                return EventResponse::HANDLED_REPAINT;
            }
            Wheel(..) => return EventResponse::IGNORED,
            Press(key, m) => match key {
                Key::Escape => {
                    self.drag = None;
                    self.hits.down = None;
                    self.grab = None;
                    self.notice.clear()
                }
                Key::Character('z') if m.ctrl || m.meta => self.undo(),
                Key::Character('m') => {
                    self.tools(self.hits.rect(More).unwrap_or(self.hits.bounds).center())
                }
                Key::Character('d') => {
                    self.one = !self.one;
                    self.first.1 = at.1
                }
                Key::Enter => self.take(at),
                Key::Character('e') => self.edit_shift(),
                Key::Delete => self.apply(at, String::new(), None),
                Key::PageDown | Key::PageUp => self.people_page(key == Key::PageDown),
                Key::ArrowDown => self.select((at.0 + 1, at.1)),
                Key::ArrowUp => self.select((at.0.saturating_sub(1), at.1)),
                Key::ArrowLeft | Key::ArrowRight if m.shift => {
                    if let Some(text) = self.resize(at, if key == Key::ArrowRight { 1 } else { -1 })
                    {
                        self.apply(at, text, None)
                    }
                }
                Key::ArrowLeft => self.select((at.0, at.1.saturating_sub(1))),
                Key::ArrowRight => self.select((at.0, at.1 + 1)),
                _ => return EventResponse::IGNORED,
            },
            _ => {}
        }
        feedback()
    }
}
