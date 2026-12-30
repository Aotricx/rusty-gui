use super::*;
use Action::*;
impl PivotTable {
    fn back(&mut self) {
        self.drill.clear();
        self.focus = More;
        self.first = (0, 0)
    }
    fn menu(&mut self, p: P) {
        let mut tools = vec!["Sum", "Average", "Count", "", "Filter records"];
        if !self.filter.is_empty() {
            tools.push("Clear filter")
        }
        tools.extend(["", "Bars or heat"]);
        if !self.axes[1].is_empty() {
            tools.push(if self.totals {
                "Hide row totals"
            } else {
                "Show row totals"
            })
        }
        self.hits.popup(p, tools)
    }
    fn lane(&self, k: Action) -> Option<usize> {
        match k {
            Lane(i) | Cycle(i) => Some(i),
            Chip(f) => self.axes.iter().position(|v| v.contains(&f)),
            _ => None,
        }
    }
    fn activate(&mut self, k: Action, p: P) {
        if let (Some(field), Some(lane)) = (self.chip, self.lane(k)) {
            self.assign(field, lane);
            return;
        }
        match k {
            Chip(f) => self.chip = Some(f),
            Lane(i) | Cycle(i) => {
                if !self.axes[i].is_empty() {
                    self.field_offset[i] = (self.field_offset[i] + 1) % self.axes[i].len()
                }
            }
            Fields => self.fields = !self.fields,
            Back => self.back(),
            Row(i) if i != 0 => {
                self.groups[i].fold = !self.groups[i].fold;
                self.arrange()
            }
            Cell(pos) => self.open(pos),
            Header(j) => {
                self.sort = Some((j, self.sort != Some((j, true))));
                self.first.0 = 0;
                self.arrange()
            }
            More => self.menu(p),
            Above => self.first.0 = self.first.0.saturating_sub(self.room.0),
            Below => self.first.0 += self.room.0,
            Left => self.first.1 = self.first.1.saturating_sub(self.room.1),
            Right => self.first.1 += self.room.1,
            _ => {}
        }
    }
    fn navigate(&mut self, key: Key) {
        let pos = self
            .hits
            .items
            .iter()
            .position(|h| h.key == self.focus)
            .unwrap_or_default();
        let active = self
            .hits
            .items
            .get(pos)
            .map(|h| h.rect.center())
            .unwrap_or_default();
        let mut score = f32::INFINITY;
        let mut next = None;
        for h in &self.hits.items {
            let at = h.rect.center();
            let dx = at.x - active.x;
            let dy = at.y - active.y;
            let (a, b) = match key {
                Key::ArrowLeft => (-dx, dy),
                Key::ArrowRight => (dx, dy),
                Key::ArrowUp => (-dy, dx),
                _ => (dy, dx),
            };
            if a > 0. && a + b.abs() * 2. < score {
                next = Some(h.key);
                score = a + b.abs() * 2.
            }
        }
        if let Some(k) = next {
            self.focus = k
        }
    }
    pub(super) fn event(&mut self, e: &Event, c: &UiContext) -> EventResponse {
        use Input::*;
        match self.hits.input(e, c) {
            Done(res) => return res,
            Down(k, pos, b, _) => {
                self.focus = k;
                if b == MouseButton::Right {
                    self.menu(pos)
                }
            }
            Move(_) => {
                if !matches!(self.hits.down, Some((Chip(_), _))) {
                    return repaint();
                }
            }
            Up(k, _, pos) => {
                let to = self.hits.at(pos);
                if let Chip(field) = k {
                    if let Some(lane) = to.filter(|&v| v != k).and_then(|v| self.lane(v)) {
                        self.assign(field, lane);
                        return feedback();
                    }
                }
                if to == Some(k) {
                    self.activate(k, pos)
                }
            }
            Submit(text, _) => {
                self.filter = text.trim().to_lowercase();
                self.focus = More;
                self.rebuild()
            }
            Command(cmd) => match cmd {
                "Filter records" => self.hits.edit("Filter records", &self.filter),
                "Bars or heat" => self.bars = !self.bars,
                _ => {
                    match cmd {
                        "Hide row totals" | "Show row totals" => self.totals = !self.totals,
                        "Clear filter" => self.filter.clear(),
                        "Average" => self.stat = 1,
                        "Count" => self.stat = 2,
                        _ => self.stat = 0,
                    }
                    self.focus = More;
                    self.rebuild()
                }
            },
            Wheel(_, dy, _) if !c.compact && dy != 0. => {
                let rows = if self.drill.is_empty() {
                    self.shown.len()
                } else {
                    self.drill.len()
                };
                let next = self
                    .first
                    .0
                    .saturating_add_signed(dy.signum() as isize)
                    .min(rows.saturating_sub(self.room.0));
                if next == self.first.0 {
                    return EventResponse::IGNORED;
                }
                self.first.0 = next;
                return EventResponse::HANDLED_REPAINT;
            }
            Wheel(..) => return EventResponse::IGNORED,
            Press(key, m) => match key {
                Key::Escape => {
                    self.chip = None;
                    self.hits.down = None;
                    if !self.drill.is_empty() {
                        self.back()
                    }
                }
                Key::Enter | Key::Character(' ') => self.activate(
                    self.focus,
                    self.hits.rect(self.focus).unwrap_or(self.title).center(),
                ),
                Key::PageUp | Key::PageDown => self.activate(
                    match (key, m.shift) {
                        (Key::PageUp, true) => Left,
                        (Key::PageUp, false) => Above,
                        (_, true) => Right,
                        _ => Below,
                    },
                    self.hits.rect(More).unwrap_or(self.hits.bounds).center(),
                ),
                Key::Character('f') if m.ctrl || m.meta => {
                    self.hits.edit("Filter records", &self.filter)
                }
                Key::Character('m') => self.menu(self.title.center()),
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => {
                    self.navigate(key)
                }
                _ => return EventResponse::IGNORED,
            },
            _ => {}
        }
        feedback()
    }
}
