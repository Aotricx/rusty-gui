use super::*;
use Target::*;
impl Widget for GanttPlanner {
    input_methods!();
    fn measure(&self, l: Constraints, c: &UiContext) -> Size {
        l.constrain(Size::new(
            l.max_width.min(c.theme.spacing.s8 * 48.),
            c.control_height() * 15.,
        ))
    }
    fn layout(&mut self, r: R, c: &UiContext) -> LayoutNode {
        let r = self.hits.begin(r, c);
        let t = c.theme;
        let s = t.spacing;
        let h = c.control_height();
        let gap = s.touch_gap;
        let step = h + gap;
        let label = if c.compact {
            0.
        } else {
            (r.width * 0.27).min(s.s8 * 11.)
        };
        let top = r.y + step + s.s6 * 2.;
        self.chart = R::new(
            r.x + label,
            top,
            r.width - label,
            (r.bottom() - top).max(0.),
        );
        if self.unit == 0. {
            self.unit = if c.compact { s.s4 } else { s.s8 + s.s1 }
        }
        self.row = if c.compact { step + s.s8 } else { step + s.s3 };
        self.capacity = (self.chart.height / self.row).floor().max(1.) as usize;
        self.first = self
            .first
            .min(self.tasks.len().saturating_sub(self.capacity));
        for (i, (key, name)) in [
            (More, "Plan settings"),
            (ZoomIn, "Zoom in"),
            (ZoomOut, "Zoom out"),
            (Right, "Later dates"),
            (Left, "Earlier dates"),
        ]
        .into_iter()
        .enumerate()
        {
            self.hits.add(
                key,
                R::new(r.right() - h - step * i as f32, r.y, h, h),
                name,
            )
        }
        let mut edit = None;
        for i in self.first..(self.first + self.capacity).min(self.tasks.len()) {
            let lane = self.lane(i);
            let b = self.bar(i, c);
            let name = &self.tasks[i].name;
            let title = if c.compact {
                R::new(r.x, lane.y, r.width, h)
            } else {
                R::new(r.x, lane.y, label, self.row)
            };
            if !c.compact {
                self.hits.add(Name(i), title, format!("Task {name}"))
            }
            if self.selected == i {
                edit = Some(title)
            }
            let size = if c.compact { h } else { t.control_heights.xs };
            let y = b.center().y - size / 2.;
            let mut middle = R::new(b.x, y, b.width.max(size), size);
            if b.width >= 3. * size + 2. * gap && self.tasks[i].kind == TaskKind::Work {
                self.hits.clipped(
                    Start(i),
                    R::new(b.x, y, size, size),
                    format!("Start {name}"),
                    self.chart,
                );
                self.hits.clipped(
                    Finish(i),
                    R::new(b.right() - size, y, size, size),
                    format!("Finish {name}"),
                    self.chart,
                );
                middle = pad(middle, size + gap)
            }
            self.hits
                .clipped(Bar(i), middle, format!("Move {name}"), self.chart);
            let link = R::new(middle.right().max(b.right()) + gap, y, size, size);
            self.hits
                .clipped(Link(i), link, format!("Link {name}"), self.chart)
        }
        let mut root = self.hits.finish("Project calendar", c, edit);
        if self.hits.menu.is_none() && self.hits.editor.is_none() && !self.hits.loading {
            for (hit, node) in self.hits.items.iter().zip(&mut root.children) {
                let Some(info) = node.semantics.as_mut() else {
                    continue;
                };
                if let Bar(i) = hit.key {
                    let task = &self.tasks[i];
                    let date = self.date.add_days(task.start as i32);
                    info.states.selected = Some(i == self.selected);
                    let schedule = format!(
                        "{}-{:02}-{:02}, {} days",
                        date.year, date.month, date.day, task.days
                    );
                    // A change of description alone is silent. Speak the task being
                    // moved, without reading every successor rescheduled with it.
                    if i == self.selected && c.is_focused(self.id()) && self.gesture.is_none() {
                        info.live = crate::LivePoliteness::Polite;
                        info.value = Some(crate::AccessValue::Text(format!(
                            "{}, {schedule}",
                            task.name
                        )));
                    }
                    info.description = Some(format!(
                        "{schedule}, {}% complete{}",
                        task.progress,
                        if self.critical(i) { ", critical" } else { "" }
                    ));
                }
                if matches!(hit.key, Start(_) | Finish(_) | Link(_)) {
                    node.grip = Some(hit.rect)
                }
            }
        }
        root
    }
    fn paint(&self, a: &mut Canvas, c: &UiContext) {
        let r = self.hits.bounds;
        let t = c.theme;
        let s = t.spacing;
        let p = &t.palette;
        let f = t.type_scale;
        let h = c.control_height();
        let chart = self.chart;
        self.hits.start_frame(a, t);
        let msg = if !self.warning.is_empty() {
            self.warning.as_str()
        } else if self.link.is_some() {
            "Select successor"
        } else if c.compact {
            "Plan"
        } else {
            "Project timeline"
        };
        let end = self.hits.rect(Left).map_or(r.right(), |b| b.x);
        line_label(
            a,
            R::new(r.x, r.y, end - r.x, h),
            msg,
            if c.compact { f.copy } else { f.heading },
            SemiBold,
            p.text,
            false,
        );
        for hit in &self.hits.items {
            let icon = match hit.key {
                Left => I::ChevronLeft,
                Right => I::ChevronRight,
                ZoomIn => I::Plus,
                ZoomOut => I::Minus,
                More => I::MoreHorizontal,
                _ => continue,
            };
            self.hits.tint(a, hit, t);
            glyph(a, hit.rect, icon, t, p.text)
        }
        if self.hits.loading {
            empty(
                a,
                R::new(r.x, r.y + h, r.width, (r.height - h).max(0.)),
                t,
                true,
                "",
            );
            self.hits.end_frame(a, t);
            return;
        }
        self.axis(a, c);
        if self.tasks.is_empty() {
            empty(a, chart, t, false, "No tasks scheduled");
            self.hits.end_frame(a, t);
            return;
        }
        let rows = self.first..(self.first + self.capacity).min(self.tasks.len());
        let path_color = ink(t, 0).mix(p.text, 0.18);
        for i in rows.clone() {
            let lane = self.lane(i);
            let full = R::new(r.x, lane.y, r.width, lane.height);
            if self.selected == i {
                a.fill_rect(full, p.selected.with_alpha(0.42))
            }
            rule(a, full, t);
        }
        a.push_clip(chart);
        for i in rows.clone() {
            let b = self.bar(i, c);
            // Draw critical edges last so a shared arrow stays on the highlighted path.
            for critical in [false, true] {
                for &j in &self.tasks[i].predecessors {
                    if (self.show_path && self.critical(i) && self.critical(j)) != critical {
                        continue;
                    }
                    let parent = self.bar(j, c);
                    let color = if critical { path_color } else { p.muted };
                    elbow(
                        a,
                        P::new(parent.right(), parent.center().y),
                        P::new(b.x, b.center().y),
                        t,
                        color,
                    )
                }
            }
        }
        a.pop_clip();
        for i in rows.clone() {
            let lane = self.lane(i);
            let title = if c.compact {
                R::new(r.x, lane.y, r.width, h)
            } else {
                R::new(r.x, lane.y, chart.x - r.x, lane.height)
            };
            let task = &self.tasks[i];
            if c.compact {
                // Fade the calendar and connectors gradually through the whole label band.
                let bg = if i == self.selected {
                    p.surface.mix(p.selected, 0.42)
                } else {
                    p.surface
                };
                let strips = (title.height / s.s0_5).ceil() as usize;
                for j in 0..strips {
                    let y = title.y + s.s0_5 * j as f32;
                    let distance = (y + s.s0_5 / 2. - title.center().y).abs();
                    let fade = ((title.height / 2. - distance) / s.s4).clamp(0., 1.);
                    a.fill_rect(
                        R::new(title.x, y, title.width, s.s0_5),
                        bg.with_alpha(fade * 0.74),
                    )
                }
            }
            let mark = if task.kind == TaskKind::Phase {
                I::Folder
            } else if task.kind == TaskKind::Milestone {
                I::Star
            } else if task.progress == 100 {
                I::CheckCircle
            } else {
                I::Circle
            };
            glyph(
                a,
                R::new(title.x, title.y, s.s8, title.height),
                mark,
                t,
                p.muted,
            );
            line_label(
                a,
                R::new(
                    title.x + s.s8,
                    title.y,
                    (title.width - s.s8 * 3.).max(0.),
                    title.height,
                ),
                &task.name,
                f.copy,
                if task.kind == TaskKind::Phase {
                    SemiBold
                } else {
                    Regular
                },
                p.text,
                false,
            );
            right(
                a,
                pad(title, s.s3),
                &format!("{}%", task.progress),
                f.label,
                p.muted,
            )
        }
        a.push_clip(chart);
        for i in rows {
            let task = &self.tasks[i];
            let b = self.bar(i, c);
            let x = b.x;
            let right = b.right();
            let y = b.center().y;
            let hot = self.show_path && self.critical(i);
            let col = data_color(t, [0, 2, 6][i % 3]);
            let edge = if hot { path_color } else { col };
            match task.kind {
                TaskKind::Phase => a.fill_polygon(
                    &[
                        P::new(x, y + s.s2),
                        P::new(x, y - s.s1),
                        P::new(right, y - s.s1),
                        P::new(right, y + s.s2),
                        P::new(right - s.s2, y),
                        P::new(x + s.s2, y),
                    ],
                    p.text,
                ),
                TaskKind::Milestone => {
                    a.fill_polygon(
                        &[
                            P::new(x, y),
                            P::new(b.center().x, b.y),
                            P::new(right, y),
                            P::new(b.center().x, b.bottom()),
                        ],
                        edge,
                    );
                    if hot {
                        let inner = b.inflate(-s.s1);
                        a.fill_polygon(
                            &[
                                P::new(inner.x, y),
                                P::new(inner.center().x, inner.y),
                                P::new(inner.right(), y),
                                P::new(inner.center().x, inner.bottom()),
                            ],
                            col,
                        )
                    }
                }
                TaskKind::Work => {
                    round(a, b, t.radii.sm, p.surface.mix(col, 0.22));
                    let w = b.width * task.progress as f32 / 100.;
                    if w > 0. {
                        round(
                            a,
                            R::new(x, b.y, w, b.height),
                            t.radii.sm,
                            p.surface.mix(col, 0.42),
                        )
                    }
                    a.stroke_rounded_rect(
                        b,
                        CornerRadii::all(t.radii.sm),
                        if hot { t.focus_width } else { t.border_width() },
                        edge,
                    );
                    if b.width > width(&task.name, f.label) + s.s6 {
                        line_label(
                            a,
                            pad(b, s.s3),
                            &task.name,
                            f.label,
                            SemiBold,
                            p.text,
                            false,
                        )
                    }
                    if i == self.selected && b.width > s.s8 * 2. {
                        for xx in [x + s.s1, right - s.s1] {
                            a.draw_line(
                                P::new(xx, y - s.s1),
                                P::new(xx, y + s.s1),
                                t.input_border_width(),
                                p.text,
                            )
                        }
                    }
                }
            }
            let hovered =
                matches!(self.hits.hover,Some(Bar(j)|Start(j)|Finish(j)|Link(j)|Name(j)) if i==j);
            if hovered || i == self.selected {
                if let Some(link) = self.hits.rect(Link(i)) {
                    let center = P::new(link.x + s.s1, link.center().y);
                    a.draw_line(P::new(right, y), center, t.input_border_width(), p.text);
                    a.fill_circle(center, s.s1_5, p.text);
                    a.fill_circle(
                        center,
                        s.s1,
                        if self.hits.hover == Some(Link(i)) {
                            p.accent
                        } else {
                            p.surface
                        },
                    )
                }
            }
            if i == self.selected && c.is_focus_visible(self.id()) {
                a.draw_focus_ring(
                    b,
                    CornerRadii::all(t.radii.sm),
                    t.focus_width,
                    t.focus_offset,
                    p.focus,
                )
            }
        }
        if let Some(Gesture {
            task,
            handle: Handle::Connect,
            ..
        }) = &self.gesture
        {
            let b = self.bar(*task, c);
            elbow(
                a,
                P::new(b.right(), b.center().y),
                self.hits.pointer,
                t,
                p.accent_ink,
            )
        }
        a.pop_clip();
        self.hits.overlay(a, c);
        self.hits.end_frame(a, t)
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext) -> EventResponse {
        self.event(e, c)
    }
}
impl GanttPlanner {
    fn axis(&self, a: &mut Canvas, c: &UiContext) {
        let t = c.theme;
        let f = t.type_scale;
        let s = t.spacing;
        let p = &t.palette;
        let r = self.chart;
        let y = r.y - 2. * s.s6;
        let w = t.border_width();
        let full = R::new(self.hits.bounds.x, y, self.hits.bounds.width, 2. * s.s6);
        a.fill_rect(full, p.surface_sunken);
        rule(a, full, t);
        if !c.compact {
            line_label(a, pad(full, s.s3), "Task", f.label, Medium, p.muted, false);
            a.fill_rect(R::new(r.x, y, w, r.bottom() - y), p.border)
        }
        a.push_clip(R::new(r.x, y, r.width, r.bottom() - y));
        let first = self.scroll.floor() as i32;
        let mut last = r.x - s.s8 * 4.;
        for step in 0..=(r.width / self.unit).ceil() as i32 {
            let d = first.saturating_add(step);
            let date = self.date.add_days(d);
            let x = self.x(d.max(0) as u32);
            let day = self.unit >= s.s6;
            let week = self.unit * 7. >= s.s8 * 2.;
            let monday = date.weekday() == 1;
            let mark = date.day == 1 || if day { monday } else { week && monday };
            if day && matches!(date.weekday(), 0 | 6) {
                a.fill_rect(R::new(x, r.y, self.unit, r.height), p.surface_sunken)
            }
            if mark {
                a.fill_rect(
                    R::new(x, y + s.s6, w, r.bottom() - y - s.s6),
                    p.border_subtle,
                )
            }
            if (date.day == 1 || step == 0) && x - last > s.s8 * 3. && x + s.s8 * 2. <= r.right() {
                line_label(
                    a,
                    R::new(x + s.s1, y, s.s8 * 3., s.s6),
                    &format!("{} {}", MONTHS[date.month as usize - 1], date.year),
                    f.label,
                    SemiBold,
                    p.text,
                    false,
                );
                last = x
            }
            if day && x + self.unit / 2. + s.s2 <= r.right() && x + self.unit / 2. - s.s2 >= r.x {
                line_label(
                    a,
                    R::new(x, y + s.s6, self.unit, s.s6),
                    &date.day.to_string(),
                    f.meta,
                    Medium,
                    p.muted,
                    true,
                )
            } else if !day && week && monday && x >= r.x && x + s.s8 + s.s4 <= r.right() {
                line_label(
                    a,
                    R::new(x + s.s1, y + s.s6, self.unit * 7., s.s6),
                    &format!("{} {}", date.day, MONTHS[date.month as usize - 1]),
                    f.meta,
                    Regular,
                    p.muted,
                    false,
                )
            } else if !week && date.day == 1 {
                line_label(
                    a,
                    R::new(x + s.s1, y + s.s6, self.unit * 27., s.s6),
                    MONTHS[date.month as usize - 1],
                    f.meta,
                    Medium,
                    p.muted,
                    false,
                )
            }
            if d == self.today {
                let mid = x + self.unit / 2.;
                a.fill_rect(
                    R::new(mid, r.y, t.input_border_width(), r.height),
                    p.accent_ink,
                );
                a.fill_circle(P::new(mid, r.y), s.s1, p.accent_ink)
            }
        }
        a.pop_clip()
    }
}
// Quarter turns at either end of the vertical run.
fn elbow(a: &mut Canvas, from: P, to: P, t: &Theme, col: Color) {
    let s = t.spacing;
    let w = t.input_border_width();
    let direction = (to.y - from.y).signum();
    let mid = (from.y + to.y) / 2.;
    let x = from.x + s.s3;
    let y = to.x - s.s3;
    let points = [
        from,
        P::new(x, from.y),
        P::new(x, mid),
        P::new(y, mid),
        P::new(y, to.y),
        to,
    ];
    let mut end = from;
    for group in points.windows(3) {
        let (u, v, z) = (group[0], group[1], group[2]);
        let near = |p: P| {
            let dx = p.x - v.x;
            let dy = p.y - v.y;
            let k = (s.s1 / dx.hypot(dy).max(1.)).min(0.5);
            P::new(v.x + dx * k, v.y + dy * k)
        };
        let b = near(u);
        let d = near(z);
        a.draw_line(end, b, w, col);
        end = b;
        for n in 1..=4 {
            let k = n as f32 / 4.;
            let q = 1. - k;
            let p = P::new(
                q * q * b.x + 2. * q * k * v.x + k * k * d.x,
                q * q * b.y + 2. * q * k * v.y + k * k * d.y,
            );
            a.draw_line(end, p, w, col);
            end = p
        }
    }
    a.draw_line(end, to, w, col);
    a.fill_polygon(
        &[
            to,
            P::new(to.x - s.s1_5, to.y - s.s1 * direction),
            P::new(to.x - s.s1_5, to.y + s.s1 * direction),
        ],
        col,
    )
}
