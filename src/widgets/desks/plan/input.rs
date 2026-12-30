use super::*;
use Target::*;
impl GanttPlanner {
    fn zoom(&mut self, ratio: f32, center: f32, c: &UiContext) {
        let anchor = self.scroll + center / self.unit;
        self.unit = (self.unit * ratio).clamp(c.theme.spacing.s1 / 4., c.theme.spacing.s8 * 3.);
        self.scroll = (anchor - center / self.unit).max(0.)
    }
    fn move_page(&mut self, n: i32) {
        self.first = self
            .first
            .saturating_add_signed(n as isize * self.capacity as isize)
            .min(self.tasks.len().saturating_sub(1));
        self.selected = self.first
    }
    fn undo(&mut self) {
        if let Some(v) = self.history.pop() {
            self.record(&v);
            self.tasks = v;
            let _ = self.resolve();
        }
    }
    fn tools(&mut self, p: P) {
        if self.tasks.is_empty() {
            return;
        }
        let mut tools = vec!["Rename task"];
        if self.tasks.len() > 1 {
            tools.push("Link successor")
        }
        if !self.history.is_empty() {
            tools.push("Undo change")
        }
        tools.extend([
            "",
            if self.show_path {
                "Hide critical path"
            } else {
                "Show critical path"
            },
        ]);
        if self.first > 0 {
            tools.extend(["", "Earlier tasks"])
        }
        if self.first + self.capacity < self.tasks.len() {
            tools.push("Later tasks")
        }
        self.hits.popup(p, tools)
    }
    fn rename(&mut self) {
        if let Some(t) = self.tasks.get(self.selected) {
            self.hits.edit("Task name", &t.name)
        }
    }
    pub(super) fn event(&mut self, e: &Event, c: &UiContext) -> EventResponse {
        use Input::*;
        if let Event::Magnify { pos, delta } = *e {
            if self.chart.contains_half_open(pos) {
                self.zoom(1. + delta, pos.x - self.chart.x, c);
                return EventResponse::HANDLED_REPAINT;
            }
        }
        let i = self.selected;
        let step = self.chart.width / self.unit * 0.7;
        match self.hits.input(e, c) {
            Done(r) => return r,
            Down(target, pos, button, _) => {
                if let Name(j) | Bar(j) | Start(j) | Finish(j) | Link(j) = target {
                    self.selected = j;
                    if button == MouseButton::Right {
                        self.tools(pos);
                        return feedback();
                    }
                    if let Some(from) = self.link.take() {
                        self.connect(from, j);
                        return feedback();
                    }
                    if target != Name(j) {
                        let bar = self.bar(j, c);
                        let handle = match target {
                            Start(_) => Handle::Start,
                            Finish(_) => Handle::Finish,
                            Link(_) => Handle::Connect,
                            _ if bar.width >= c.theme.spacing.s8 * 2.
                                && pos.x < bar.x + c.theme.spacing.s2 =>
                            {
                                Handle::Start
                            }
                            _ if bar.width >= c.theme.spacing.s8 * 2.
                                && pos.x > bar.right() - c.theme.spacing.s2 =>
                            {
                                Handle::Finish
                            }
                            _ => Handle::Move,
                        };
                        self.gesture = Some(Gesture {
                            task: j,
                            handle,
                            origin: pos,
                            base: self.tasks.clone(),
                        })
                    }
                }
            }
            Move(pos) => {
                if let Some(g) = &self.gesture {
                    let (task, handle, delta) = (
                        g.task,
                        g.handle,
                        ((pos.x - g.origin.x) / self.unit).round() as i32,
                    );
                    if !matches!(handle, Handle::Connect) {
                        self.tasks.clone_from(&g.base);
                        self.apply(task, handle, delta);
                        if let Err(reason) = self.resolve() {
                            self.warning = reason.into();
                            if let Some(g) = &self.gesture {
                                self.tasks.clone_from(&g.base)
                            }
                        }
                    }
                } else {
                    return repaint();
                }
            }
            Up(part, _, pos) => {
                if let Some(g) = self.gesture.take() {
                    if matches!(g.handle, Handle::Connect) {
                        if let Some(Bar(j) | Start(j) | Finish(j) | Name(j)) = self.hits.at(pos) {
                            self.connect(g.task, j)
                        } else {
                            self.link = Some(g.task)
                        }
                    } else if self.tasks[g.task].start != g.base[g.task].start
                        || self.tasks[g.task].days != g.base[g.task].days
                    {
                        self.save(g.base)
                    }
                } else {
                    match part {
                        ZoomIn | ZoomOut => self.zoom(
                            if part == ZoomIn { 1.5 } else { 1. / 1.5 },
                            self.chart.width / 2.,
                            c,
                        ),
                        Left => self.scroll = (self.scroll - step).max(0.),
                        Right => self.scroll += step,
                        More => self.tools(pos),
                        _ => {}
                    }
                }
            }
            Double(Name(j) | Bar(j)) => {
                self.selected = j;
                self.rename()
            }
            Double(_) => {}
            Wheel(dx, dy, m) => {
                if m.ctrl || m.meta {
                    self.zoom((-dy * 0.01).exp(), self.chart.width / 2., c)
                } else if dx != 0. || m.shift {
                    self.scroll = (self.scroll + (dx + dy) / self.unit).max(0.)
                } else if !c.compact && self.tasks.len() > self.capacity {
                    self.first = self
                        .first
                        .saturating_add_signed(dy.signum() as isize)
                        .min(self.tasks.len() - self.capacity)
                } else {
                    return EventResponse::IGNORED;
                }
                return EventResponse::HANDLED_REPAINT;
            }
            Command(cmd) => match cmd {
                "Rename task" => self.rename(),
                "Link successor" if !self.tasks.is_empty() => self.link = Some(i),
                "Hide critical path" | "Show critical path" => self.show_path = !self.show_path,
                "Undo change" => self.undo(),
                "Earlier tasks" => self.move_page(-1),
                "Later tasks" => self.move_page(1),
                _ => {}
            },
            Press(key, m) => match key {
                Key::Escape => {
                    if let Some(g) = self.gesture.take() {
                        self.tasks = g.base;
                        let _ = self.resolve();
                    }
                    self.link = None;
                    self.hits.down = None
                }
                Key::Character('z') if m.ctrl || m.meta => self.undo(),
                Key::Character('+' | '=' | '-') => self.zoom(
                    if key == Key::Character('-') {
                        0.75
                    } else {
                        1.5
                    },
                    self.chart.width / 2.,
                    c,
                ),
                Key::Character('m') => {
                    self.tools(self.hits.rect(More).unwrap_or(self.hits.bounds).center())
                }
                Key::Character('l') if !self.tasks.is_empty() => self.link = Some(i),
                Key::Enter => {
                    if let Some(from) = self.link.take() {
                        self.connect(from, i)
                    } else {
                        self.rename()
                    }
                }
                Key::PageDown => self.move_page(1),
                Key::PageUp => self.move_page(-1),
                Key::ArrowDown | Key::ArrowUp if !self.tasks.is_empty() => {
                    self.selected = if key == Key::ArrowUp {
                        i.saturating_sub(1)
                    } else {
                        (i + 1).min(self.tasks.len() - 1)
                    };
                    self.first = self
                        .first
                        .min(self.selected)
                        .max((self.selected + 1).saturating_sub(self.capacity));
                    let task = &self.tasks[self.selected];
                    self.scroll = self
                        .scroll
                        .min(task.start as f32)
                        .max(task.end() as f32 - self.chart.width / self.unit)
                        .max(0.);
                }
                Key::ArrowLeft | Key::ArrowRight if !self.tasks.is_empty() => {
                    let delta = if key == Key::ArrowRight { 1 } else { -1 };
                    let base = self.tasks.clone();
                    self.apply(
                        i,
                        if m.shift {
                            Handle::Finish
                        } else if m.alt {
                            Handle::Start
                        } else {
                            Handle::Move
                        },
                        delta,
                    );
                    self.save(base)
                }
                _ => return EventResponse::IGNORED,
            },
            Submit(text, _) => {
                if !text.trim().is_empty() {
                    self.history.push(self.tasks.clone());
                    self.edits = vec![i];
                    self.tasks[i].name = text
                }
            }
            Cancel => {}
        }
        feedback()
    }
}
