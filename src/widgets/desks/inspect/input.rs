use super::*;
use Action::*;
impl JsonInspector {
    fn menu(&mut self, pos: P) {
        let mut tools = vec!["Copy value", "Copy pointer", "", "Find"];
        let i = self.selected;
        if self.nodes[i].end > i + 1 {
            tools.push("Expand subtree")
        }
        if self
            .nodes
            .iter()
            .enumerate()
            .any(|(j, n)| n.expanded && n.end > j + 1)
        {
            tools.push("Fold all")
        }
        self.hits.popup(pos, tools)
    }
    fn page(&mut self, next: bool) {
        self.first = if next {
            (self.first + self.capacity).min(self.shown.len().saturating_sub(self.capacity))
        } else {
            self.first.saturating_sub(self.capacity)
        };
        self.jump(self.shown[self.first])
    }
    pub(super) fn event(&mut self, e: &Event, c: &UiContext) -> EventResponse {
        use Input::*;
        let i = self.selected;
        let at = self.shown.partition_point(|&j| j < i);
        let anchor = self.anchor;
        match self.hits.input(e, c) {
            Done(res) => return res,
            Down(k, pos, button, m) => {
                if let Line(j) = k {
                    self.jump(j);
                    if m.shift {
                        self.anchor = anchor
                    }
                }
                if button == MouseButton::Right {
                    self.menu(pos)
                }
            }
            Move(pos) => {
                if let (Some((Line(_), _)), Some(Line(j))) = (self.hits.down, self.hits.at(pos)) {
                    self.selected = j
                } else {
                    return repaint();
                }
            }
            Up(k, from, pos) if self.hits.at(pos) == Some(k) => match k {
                Search => self.hits.edit("Search JSON", &self.query),
                Copy => self.copy(false),
                Before => self.cycle(false),
                After => self.cycle(true),
                More => self.menu(from),
                Back => self.page(false),
                Forward => self.page(true),
                Line(j) if j == self.anchor => self.toggle(j),
                Crumb(j) => self.jump(j),
                _ => {}
            },
            Double(Line(j)) => {
                self.jump(j);
                self.menu(self.hits.pointer)
            }
            Press(key, m) => match key {
                Key::Character('c') if m.ctrl || m.meta => self.copy(m.shift),
                Key::Character('f') if m.ctrl || m.meta => {
                    self.hits.edit("Search JSON", &self.query)
                }
                Key::Character('m') => {
                    self.menu(self.hits.rect(More).unwrap_or(self.hits.bounds).center())
                }
                Key::Character('g') => self.cycle(!m.shift),
                Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End => {
                    let next = match key {
                        Key::ArrowUp => at.saturating_sub(1),
                        Key::Home => 0,
                        Key::End => self.shown.len() - 1,
                        _ => (at + 1).min(self.shown.len() - 1),
                    };
                    self.jump(self.shown[next]);
                    if m.shift {
                        self.anchor = anchor
                    }
                }
                Key::PageDown => self.page(true),
                Key::PageUp => self.page(false),
                Key::Enter => self.toggle(i),
                Key::ArrowRight if self.nodes[i].end > i + 1 => {
                    if self.nodes[i].expanded {
                        self.jump(i + 1)
                    } else {
                        self.toggle(i)
                    }
                }
                Key::ArrowLeft => {
                    if self.nodes[i].expanded && self.nodes[i].end > i + 1 {
                        self.toggle(i)
                    } else if let Some(j) = self.nodes[i].parent {
                        self.jump(j)
                    }
                }
                Key::Escape => self.find(String::new()),
                _ => return EventResponse::IGNORED,
            },
            Command(cmd) => match cmd {
                "Find" => self.hits.edit("Search JSON", &self.query),
                "Copy value" => self.copy(false),
                "Copy pointer" => self.copy(true),
                "Expand subtree" => {
                    let end = self.nodes[i].end;
                    for n in &mut self.nodes[i..end] {
                        n.expanded = true
                    }
                    self.refresh()
                }
                "Fold all" => {
                    for n in &mut self.nodes {
                        n.expanded = false
                    }
                    self.nodes[0].expanded = true;
                    self.jump(0);
                    self.refresh()
                }
                _ => {}
            },
            Submit(q, _) => self.find(q),
            Wheel(_, dy, _) if !c.compact && dy != 0. => {
                let next = self
                    .first
                    .saturating_add_signed(dy.signum() as isize)
                    .min(self.shown.len().saturating_sub(self.capacity));
                if self.first == next {
                    return EventResponse::IGNORED;
                }
                self.first = next;
                return EventResponse::HANDLED_REPAINT;
            }
            Wheel(..) => return EventResponse::IGNORED,
            _ => {}
        }
        feedback()
    }
}
