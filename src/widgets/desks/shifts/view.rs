use super::*;
use Action::*;
impl Widget for ShiftBoard {
    input_methods!();
    fn measure(&self, l: Constraints, c: &UiContext) -> Size {
        l.constrain(Size::new(
            c.theme.spacing.s8 * 40.,
            c.control_height() * 17.,
        ))
    }
    fn layout(&mut self, r: R, c: &UiContext) -> LayoutNode {
        let r = self.hits.begin(r, c);
        let t = c.theme;
        let s = t.spacing;
        let h = c.control_height();
        let gap = s.touch_gap;
        let step = h + gap;
        let y = r.y + step * 2.;
        let label = (r.width * if c.compact { 0.40 } else { 0.21 }).min(s.s8 * 7.);
        let min = width("00:00–00:00", t.type_scale.label).ceil() + s.s1 + s.s4;
        let label = if c.compact || self.one {
            label
        } else {
            label.min((r.width - self.days.len().clamp(1, 7) as f32 * min).max(s.s8 * 4.))
        };
        self.area = R::new(r.x + label, y, r.width - label, (r.bottom() - y).max(0.));
        let rows = ((self.area.height / self.height(c)).floor() as usize)
            .saturating_sub(1)
            .max(1);
        let cols = if c.compact || self.one {
            1
        } else {
            ((self.area.width / min).floor() as usize)
                .clamp(1, 7)
                .min(self.days.len().max(1))
        };
        self.room = (rows, cols);
        self.first.0 = self.first.0.min(self.people.len().saturating_sub(rows));
        self.first.1 = self.first.1.min(self.days.len().saturating_sub(cols));
        let edit_week = self.hits.editor.is_some() && cols > 1;
        let mut x = r.right();
        for (key, name, show) in [
            (More, "Shift actions", !self.days.is_empty()),
            (Next, "Next dates", !self.days.is_empty()),
            (Prev, "Previous dates", !self.days.is_empty()),
            (View, "Week or day", !c.compact && !self.days.is_empty()),
            (Later, "More people", self.people.len() > rows),
            (Earlier, "Previous people", self.people.len() > rows),
        ] {
            if show && !edit_week {
                self.hits.add(key, R::new(x - h, r.y, h, h), name);
                x -= step
            }
        }
        let d = if c.compact { h } else { t.control_heights.xs };
        for k in self.first.1..(self.first.1 + cols).min(self.days.len()) {
            let b = self.slot((0, k), c);
            self.hits.add(
                Day(k),
                R::new(b.x, r.y + step, b.width, h),
                self.days[k].clone(),
            );
            for i in std::iter::once(0)
                .chain((self.first.0 + 1)..=(self.first.0 + rows).min(self.people.len()))
            {
                let at = (i, k);
                let b = self.slot(at, c);
                let mut hit = b;
                let job = Job::parse(self.get(at));
                let role = job.map_or(
                    if self.get(at).is_empty() {
                        "Free"
                    } else {
                        "Invalid time"
                    },
                    |v| v.role,
                );
                let title = format!("{} · {} · {role}", self.person(i), self.days[k]);
                if job.is_some() {
                    hit.width -= d + gap;
                    self.hits.add(
                        Extend(at),
                        R::new(b.right() - d, b.y, d, b.height),
                        format!("Extend {} {}", self.person(i), self.days[k]),
                    )
                }
                self.hits.add(Slot(at), hit, title)
            }
        }
        // In week view an inline editor could cover the next day's hours.
        self.edit = if edit_week {
            R::new(self.area.x, r.y, self.area.width.min(s.s8 * 12.), h)
        } else {
            let b = self.hits.rect(Slot(self.cursor)).unwrap_or(self.area);
            R::new(self.area.x, b.center().y - h / 2., self.area.width, h)
        };
        let mut root = self.hits.finish("Shift schedule", c, Some(self.edit));
        if self.hits.menu.is_none() && self.hits.editor.is_none() && !self.hits.loading {
            for (hit, node) in self.hits.items.iter().zip(&mut root.children) {
                let Some(info) = node.semantics.as_mut() else {
                    continue;
                };
                match hit.key {
                    Slot((i, k)) => {
                        info.states.selected = Some(self.cursor == (i, k));
                        if let Some(job) = Job::parse(self.get((i, k))) {
                            let mut label = job.time();
                            if i > 0 {
                                if let Some(w) = self.warning(i - 1, k) {
                                    label.push_str(", ");
                                    label.push_str(w)
                                }
                            }
                            info.description = Some(label)
                        }
                    }
                    Extend(_) => node.grip = Some(hit.rect),
                    _ => {}
                }
            }
        }
        root
    }
    fn paint(&self, a: &mut Canvas, c: &UiContext) {
        let t = c.theme;
        let s = t.spacing;
        let f = t.type_scale;
        let p = &t.palette;
        let h = c.control_height();
        let r = self.hits.bounds;
        self.hits.start_frame(a, t);
        let mut end = r.right();
        for hit in &self.hits.items {
            let b = hit.rect;
            let icon = match hit.key {
                Day(day) => {
                    self.hits.tint(a, hit, t);
                    line_label(a, b, &self.days[day], f.copy, SemiBold, p.text, true);
                    continue;
                }
                Prev => I::ChevronLeft,
                Next => I::ChevronRight,
                More => I::MoreHorizontal,
                View => {
                    if self.one {
                        I::Grid
                    } else {
                        I::Calendar
                    }
                }
                Earlier => I::ChevronUp,
                Later => I::ChevronDown,
                _ => continue,
            };
            self.hits.tint(a, hit, t);
            glyph(a, b, icon, t, p.text);
            end = end.min(b.x)
        }
        let edit_week = self.hits.editor.is_some() && self.room.1 > 1;
        if edit_week {
            end = self.edit.x - s.touch_gap
        }
        let subject;
        let title = if !self.notice.is_empty() {
            &self.notice
        } else if edit_week {
            subject = format!(
                "{} · {}",
                self.person(self.cursor.0),
                self.days[self.cursor.1]
            );
            &subject
        } else if self.grab.is_some() {
            "Place shift"
        } else if self.days.is_empty() {
            "Schedule"
        } else if self.room.1 == 1 {
            "Day schedule"
        } else {
            "Weekly schedule"
        };
        line_label(
            a,
            R::new(r.x, r.y, end - r.x, h),
            title,
            if c.compact || edit_week {
                f.copy
            } else {
                f.heading
            },
            SemiBold,
            if self.notice.is_empty() {
                p.text
            } else {
                ink(t, 7)
            },
            false,
        );
        let heading = R::new(r.x, r.y + h + s.touch_gap, self.area.x - r.x, h);
        if !self.days.is_empty() {
            line_label(a, heading, "Team", f.label, Medium, p.muted, false);
        }
        if self.hits.loading
            || self.days.is_empty()
            || self.people.is_empty() && self.open.iter().all(String::is_empty)
        {
            empty(
                a,
                R::new(r.x, self.area.y, r.width, self.area.height),
                t,
                self.hits.loading,
                "No shifts scheduled",
            );
            self.hits.end_frame(a, t);
            return;
        }
        for hit in &self.hits.items {
            let Slot(at) = hit.key else { continue };
            let (i, k) = at;
            let b = self.slot(at, c);
            if k == self.first.1 {
                let label = R::new(r.x, b.y, self.area.x - r.x - s.s2, b.height);
                if i == 0 {
                    glyph(
                        a,
                        R::new(label.x, label.y, s.s6, label.height),
                        I::Inbox,
                        t,
                        p.muted,
                    );
                    line_label(
                        a,
                        R::new(label.x + s.s8, b.y, label.width - s.s8, b.height),
                        "Open",
                        f.copy,
                        Medium,
                        p.text,
                        false,
                    )
                } else {
                    let top = R::new(label.x, label.y + s.s1, label.width, s.s6);
                    avatar(a, top, self.person(i), t);
                    let actual = self.hours(i - 1);
                    let target = self.target[i - 1];
                    let info = R::new(label.x + s.s8, top.bottom(), label.width - s.s8, s.s5);
                    line_label(
                        a,
                        info,
                        &format!("{actual} / {target} h"),
                        f.label,
                        Medium,
                        if actual > target { ink(t, 7) } else { p.muted },
                        false,
                    );
                    let track = R::new(info.x, info.bottom() + s.s1, info.width, s.s1);
                    round(a, track, t.radii.sm, p.border_subtle);
                    round(
                        a,
                        R::new(
                            track.x,
                            track.y,
                            track.width * (actual / target.max(1.)).min(1.),
                            track.height,
                        ),
                        t.radii.sm,
                        if actual > target {
                            data_color(t, 7)
                        } else {
                            p.muted
                        },
                    )
                }
                rule(a, R::new(r.x, b.y, r.width, b.height + s.touch_gap / 2.), t)
            }
            let over = self
                .drag
                .as_ref()
                .is_some_and(|d| !d.resizing && d.over == Some(at) && at != d.from);
            let resizing = self
                .drag
                .as_ref()
                .filter(|d| d.from == at && d.resizing)
                .and_then(|d| d.proposed.as_deref());
            let text = resizing.unwrap_or_else(|| self.get(at));
            let hovered = self.hits.hover == Some(Slot(at)) || self.hits.hover == Some(Extend(at));
            if self.hits.editor.is_some() && self.cursor == at && !edit_week {
                continue;
            }
            if over {
                let free = text.is_empty();
                round(
                    a,
                    b,
                    t.radii.md,
                    if free {
                        p.selected
                    } else {
                        p.surface.mix(data_color(t, 7), 0.2)
                    },
                );
                line_label(
                    a,
                    b,
                    if free { "Drop here" } else { "Occupied" },
                    f.copy,
                    SemiBold,
                    p.text,
                    true,
                )
            } else if !text.is_empty() {
                self.block(
                    a,
                    b,
                    text,
                    if i > 0 { self.warning(i - 1, k) } else { None },
                    t,
                );
            } else if hovered && !edit_week || self.grab.is_some() || self.drag.is_some() {
                round(a, b, t.radii.md, p.hover);
                glyph(a, b, I::Plus, t, p.muted)
            }
            if self.cursor == at && (edit_week || c.is_focus_visible(self.id()))
                || self.grab == Some(at)
                || self.drag.as_ref().is_some_and(|d| d.from == at)
                || over
            {
                outline(a, b, t)
            }
        }
        if let Some(d) = &self.drag {
            let pos = self.hits.pointer;
            if !d.resizing && ((pos.x - d.origin.x).abs() + (pos.y - d.origin.y).abs() > s.s2) {
                let src = self.slot(d.from, c);
                // Leave the drop label legible even near the lower edge of a slot.
                let y = d
                    .over
                    .map_or(pos.y, |at| pos.y.min(self.slot(at, c).center().y));
                let b = R::new(
                    (pos.x - src.width / 2.).clamp(r.x, (r.right() - src.width).max(r.x)),
                    if y - src.height - s.s4 < r.y {
                        pos.y + s.s4
                    } else {
                        y - src.height - s.s4
                    },
                    src.width,
                    src.height,
                );
                round(a, b, t.radii.md, p.surface);
                self.block(a, b, self.get(d.from), None, t);
                outline(a, b, t)
            }
        }
        if self.hits.editor.is_some() {
            round(a, self.edit, t.radii.md, p.surface)
        }
        self.hits.overlay(a, c);
        self.hits.end_frame(a, t)
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext) -> EventResponse {
        self.event(e, c)
    }
}
impl ShiftBoard {
    fn height(&self, c: &UiContext) -> f32 {
        let s = c.theme.spacing;
        s.s8 * 2. + s.touch_gap + s.s1
    }
    fn slot(&self, (i, k): Pos, c: &UiContext) -> R {
        let gap = if c.compact {
            c.theme.spacing.touch_gap
        } else {
            c.theme.spacing.s1
        };
        let row = i.saturating_sub(self.first.0);
        let w = self.area.width / self.room.1 as f32;
        let h = self.height(c);
        R::new(
            self.area.x + (k - self.first.1) as f32 * w + gap / 2.,
            self.area.y + row as f32 * h,
            w - gap,
            h - c.theme.spacing.touch_gap,
        )
    }
    fn block(&self, a: &mut Canvas, b: R, text: &str, warning: Option<&str>, t: &Theme) {
        let s = t.spacing;
        let f = t.type_scale;
        let p = &t.palette;
        let Some(job) = Job::parse(text) else {
            line_label(a, b, "Check time", f.label, Medium, ink(t, 7), true);
            return;
        };
        let id = self.roles.slot(job.role);
        let color = data_color(t, id);
        round(a, b, t.radii.md, p.surface.mix(color, 0.16));
        round(
            a,
            R::new(b.x, b.y + s.s2, s.s1, b.height - s.s4),
            t.radii.sm,
            color,
        );
        let y = b.center().y - if warning.is_some() { 1.5 * s.s5 } else { s.s5 };
        let name = R::new(b.x + s.s2, y, b.width - s.s4, s.s5);
        line_label(a, name, job.role, f.copy, SemiBold, p.text, false);
        let time = R::new(name.x, name.bottom(), name.width, s.s5);
        line_label(a, time, &job.time(), f.label, Medium, p.text, false);
        if let Some(reason) = warning {
            line_label(
                a,
                R::new(name.x, time.bottom(), time.width, s.s5),
                reason,
                f.label,
                SemiBold,
                ink(t, 7),
                false,
            )
        }
        round(
            a,
            R::new(b.right() - s.s1 - s.s0_5, b.center().y - s.s2, s.s0_5, s.s4),
            t.radii.pill,
            ink(t, id),
        )
    }
}
