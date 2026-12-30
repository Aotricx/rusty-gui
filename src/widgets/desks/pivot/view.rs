use super::*;
use Action::*;
impl Widget for PivotTable {
    input_methods!();
    fn measure(&self, l: Constraints, c: &UiContext) -> Size {
        let s = c.theme.spacing;
        let h = c.control_height();
        let step = h + s.touch_gap;
        let inset = if c.compact { s.s2 } else { s.s4 };
        let stack = c.compact || l.max_width - 2. * inset < s.s8 * 23.;
        let fields = if self.fields && self.drill.is_empty() {
            if stack {
                step * 4. + s.s2
            } else {
                (step * 2. + s.s2) * 4.
            }
        } else {
            0.
        };
        let rows = if self.drill.is_empty() {
            self.shown.len()
        } else {
            self.drill.len()
        };
        let row_h = if c.compact { step } else { step + s.s1 };
        let table = step * 2. + row_h * rows.max(3) as f32;
        let height = step
            + 2. * inset
            + if stack {
                fields + table
            } else {
                fields.max(table)
            };
        l.constrain(Size::new(
            s.s8 * 38.,
            height.min(h * if c.compact { 16. } else { 19. }),
        ))
    }
    fn layout(&mut self, r: R, c: &UiContext) -> LayoutNode {
        let r = self.hits.begin(r, c);
        let t = c.theme;
        let s = t.spacing;
        let h = c.control_height();
        let gap = s.touch_gap;
        let step = h + gap;
        let drill = !self.drill.is_empty();
        let left = if drill { Back } else { Fields };
        self.hits.add(
            left,
            R::new(r.x, r.y, h, h),
            if drill {
                "Back to summary"
            } else {
                "Toggle fields"
            },
        );
        self.hits
            .add(More, R::new(r.right() - h, r.y, h, h), "Pivot settings");
        self.title = if self.hits.loading {
            R::new(r.x, r.y, r.width, h)
        } else {
            R::new(r.x + step, r.y, r.width - 2. * step, h)
        };
        self.editor = self.title;
        let mut x = r.x;
        let mut y = r.y + step;
        self.shelf = R::ZERO;
        if self.fields && !drill {
            let stack = c.compact || r.width < s.s8 * 23.;
            self.shelf = R::new(
                x,
                y,
                if stack {
                    r.width
                } else {
                    (r.width * 0.3).min(s.s8 * 11.)
                },
                if stack {
                    step * 4.
                } else {
                    (r.bottom() - y).min((step * 2. + s.s2) * 4.)
                },
            );
            if stack {
                y += self.shelf.height + s.s2
            } else {
                x += self.shelf.width + s.s4
            }
            let lane_h = if stack {
                step
            } else {
                (self.shelf.height / 4.).min(step * 3.)
            };
            for (i, name) in LANES.iter().enumerate() {
                let rect = R::new(
                    self.shelf.x,
                    self.shelf.y + lane_h * i as f32,
                    if stack {
                        s.s8 * 2. + s.s6
                    } else {
                        self.shelf.width
                    },
                    h,
                );
                self.hits.add(Lane(i), rect, *name);
                let start = if stack { rect.right() + gap } else { rect.x };
                let mut x = start;
                let cy = if stack { rect.y } else { rect.y + step };
                let fields = &self.axes[i];
                let count = fields.len();
                let end = self.shelf.right();
                let fit = ((end - start + gap) / (h * 2. + gap)).floor().max(1.) as usize;
                let overflow = count > fit;
                let n = if overflow {
                    fit.saturating_sub(1).max(1)
                } else {
                    fit
                }
                .min(count);
                let free = end - start - if overflow { step } else { 0. };
                let w = (free + gap) / n.max(1) as f32 - gap;
                for j in 0..n {
                    let field = fields[(self.field_offset[i] + j) % count];
                    self.hits.add(
                        Chip(field),
                        R::new(x, cy, w, h),
                        format!("Field {}", self.names[field]),
                    );
                    x += w + gap
                }
                if overflow {
                    self.hits
                        .add(Cycle(i), R::new(end - h, cy, h, h), format!("More {name}"))
                }
            }
        }
        let height = if c.compact { step } else { step + s.s1 };
        let body = R::new(x, y, r.right() - x, (r.bottom() - y - step).max(0.));
        self.body = body;
        let gutter = (body.width * if c.compact { 0.39 } else { 0.3 }).min(s.s8 * 9.);
        let cols = if drill {
            self.names.len()
        } else {
            self.columns.len() * self.measures()
        };
        let rows = if drill {
            self.drill.len()
        } else {
            self.shown.len()
        };
        let min = if c.compact || drill || self.measures() > 1 {
            s.s8 * 3.
        } else {
            s.s8 * 2. + s.s3
        };
        self.room = (
            ((body.height - step) / height).floor().max(1.) as usize,
            ((body.width - gutter) / min).floor().max(1.) as usize,
        );
        self.room.1 = self.room.1.min(cols.max(1));
        self.first.0 = self.first.0.min(rows.saturating_sub(self.room.0));
        self.first.1 = self.first.1.min(cols.saturating_sub(self.room.1));
        let w = (body.width - gutter) / self.room.1 as f32;
        let mut end = r.right();
        for (key, name, show) in [
            (Right, "Next columns", cols > self.room.1),
            (Left, "Previous columns", cols > self.room.1),
            (Below, "Next rows", rows > self.room.0),
            (Above, "Previous rows", rows > self.room.0),
        ] {
            if show {
                self.hits
                    .add(key, R::new(end - h, r.bottom() - h, h, h), name);
                end -= step
            }
        }
        if !drill {
            for k in self.first.1..(self.first.1 + self.room.1).min(cols) {
                self.hits.add(
                    Header(k),
                    R::new(x + gutter + (k - self.first.1) as f32 * w, y, w - gap, h),
                    format!("Sort {}", self.heading(k)),
                )
            }
            for j in self.first.0..(self.first.0 + self.room.0).min(rows) {
                let i = self.shown[j];
                let name = &self.groups[i].label;
                let y = y + step + (j - self.first.0) as f32 * height;
                let prefix = if i == 0 || self.groups[i].children.is_empty() {
                    ""
                } else if self.groups[i].fold {
                    "Expand "
                } else {
                    "Fold "
                };
                self.hits.add(
                    Row(i),
                    R::new(x, y, gutter - gap, h),
                    format!("{prefix}{name}"),
                );
                for k in self.first.1..(self.first.1 + self.room.1).min(cols) {
                    let text = self
                        .read((i, k))
                        .map_or_else(|| "—".into(), |n| self.number(n));
                    self.hits.add(
                        Cell((i, k)),
                        R::new(x + gutter + (k - self.first.1) as f32 * w, y, w - gap, h),
                        format!("{name} · {} · {text}", self.heading(k)),
                    )
                }
            }
        }
        if self.hits.rect(self.focus).is_none() {
            self.focus = if drill { Back } else { More }
        }
        let mut root = self.hits.finish("Pivot analysis", c, Some(self.editor));
        if self.hits.menu.is_none() && self.hits.editor.is_none() && !self.hits.loading {
            for (hit, node) in self.hits.items.iter().zip(&mut root.children) {
                let Some(info) = node.semantics.as_mut() else {
                    continue;
                };
                match hit.key {
                    Cell(_) => info.role = Some(AccessRole::Cell),
                    Chip(k) => {
                        node.grip = Some(hit.rect);
                        info.states.selected = Some(self.chip == Some(k))
                    }
                    Header(_) => info.role = Some(AccessRole::ColumnHeader),
                    Row(i) if i > 0 && !self.groups[i].children.is_empty() => {
                        info.states.expanded = Some(!self.groups[i].fold)
                    }
                    _ => {}
                }
            }
        }
        if drill && self.hits.menu.is_none() && self.hits.editor.is_none() && !self.hits.loading {
            for (offset, &id) in self
                .drill
                .iter()
                .skip(self.first.0)
                .take(self.room.0)
                .enumerate()
            {
                let name = self
                    .names
                    .iter()
                    .zip(&self.data[id])
                    .map(|(k, v)| format!("{k} {v}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let b = R::new(
                    self.body.x,
                    self.body.y + (offset + 1) as f32 * step,
                    self.body.width,
                    h,
                );
                root.children.push(
                    LayoutNode::new(WidgetId::next(), &name, WidgetRole::Text, b)
                        .with_semantics(Semantics::new(AccessRole::Row).named(name)),
                )
            }
        }
        root
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext) -> EventResponse {
        self.event(e, c)
    }
    fn paint(&self, a: &mut Canvas, c: &UiContext) {
        let t = c.theme;
        let p = &t.palette;
        let f = t.type_scale;
        let s = t.spacing;
        let r = self.hits.bounds;
        self.hits.start_frame(a, t);
        let drill = !self.drill.is_empty();
        let stat = ["Sum", "Average", "Count"][self.stat];
        let title = if drill {
            format!("{} source records", self.drill.len())
        } else if !self.filter.is_empty() {
            format!("Filtered by “{}”", self.filter)
        } else if self.chip.is_some() {
            "Choose destination".into()
        } else {
            let fields = self.axes[2]
                .iter()
                .map(|&k| self.names[k].as_str())
                .collect::<Vec<_>>()
                .join(", ");
            if fields.is_empty() {
                "Choose a value field".into()
            } else {
                format!("{stat} of {fields}")
            }
        };
        line_label(
            a,
            self.title,
            &title,
            if c.compact { f.copy_lg } else { f.heading },
            SemiBold,
            p.text,
            false,
        );
        if self.hits.loading {
            let y = self.title.bottom() + s.touch_gap;
            empty(
                a,
                R::new(r.x, y, r.width, (r.bottom() - y).max(0.)),
                t,
                true,
                "",
            );
            self.hits.end_frame(a, t);
            return;
        }
        if drill {
            self.source_rows(a, c)
        } else if self.shown.is_empty() {
            empty(
                a,
                self.body,
                t,
                false,
                if self.filter.is_empty() {
                    "No records yet"
                } else {
                    "No matching records"
                },
            )
        } else if self.axes[2].is_empty() {
            empty(a, self.body, t, false, "Move a field to Values")
        } else {
            let header = R::new(
                self.body.x,
                self.body.y,
                self.body.width,
                c.control_height(),
            );
            let label = self.axes[0]
                .iter()
                .map(|&i| self.names[i].as_str())
                .collect::<Vec<_>>()
                .join(" / ");
            let edge = self
                .hits
                .rect(Header(self.first.1))
                .map_or(header.right(), |b| b.x);
            line_label(
                a,
                R::new(header.x, header.y, edge - header.x, header.height),
                &label,
                f.label,
                Medium,
                p.muted,
                false,
            );
            rule(a, header, t);
            if let Some(total) = self.hits.rect(Row(0)) {
                a.fill_rect(
                    R::new(total.x, total.y, self.body.width, total.height),
                    p.hover,
                )
            }
        }
        let dragged = self.hits.down.and_then(|(key, origin)| {
            if let Chip(field) = key {
                ((origin.x - self.hits.pointer.x).abs() + (origin.y - self.hits.pointer.y).abs()
                    > s.s2)
                    .then_some(field)
            } else {
                None
            }
        });
        for hit in &self.hits.items {
            let b = hit.rect;
            self.hits.tint(a, hit, t);
            match hit.key {
                Chip(field) => {
                    let lane = self
                        .axes
                        .iter()
                        .position(|v| v.contains(&field))
                        .unwrap_or_default();
                    let bg = if self.chip == Some(field) {
                        p.selected
                    } else if self.hits.hover == Some(hit.key) {
                        p.press
                    } else {
                        p.hover
                    };
                    round(a, b, t.radii.md, bg);
                    a.fill_circle(P::new(b.x + s.s3, b.center().y), s.s1, data_color(t, lane));
                    line_label(
                        a,
                        R::new(b.x + s.s5, b.y, b.width - s.s6, b.height),
                        &self.names[field],
                        f.copy,
                        Medium,
                        p.text,
                        false,
                    )
                }
                Lane(i) => {
                    if dragged.is_some() || self.chip.is_some() {
                        if self.hits.hover == Some(hit.key) {
                            round(a, b, t.radii.md, p.selected)
                        } else {
                            outline(a, b, t)
                        }
                    }
                    line_label(a, pad(b, s.s1), LANES[i], f.label, SemiBold, p.muted, false);
                    rule(a, b, t)
                }
                Header(k) => {
                    let sorting = self.sort.filter(|&(j, _)| j == k);
                    let label = R::new(b.x, b.y, b.width - s.s4, b.height);
                    right(a, label, &self.heading(k), f.label, p.text);
                    glyph(
                        a,
                        R::new(label.right(), b.y, s.s4, b.height),
                        match sorting {
                            Some((_, true)) => I::ArrowDown,
                            Some(_) => I::ArrowUp,
                            None => I::ChevronDown,
                        },
                        t,
                        p.muted,
                    )
                }
                Row(i) => {
                    let group = &self.groups[i];
                    let indent = (group.depth as f32 * s.s4).min(b.width * 0.4);
                    let title = R::new(b.x + indent, b.y, b.width - indent, b.height);
                    if i > 0 && !group.children.is_empty() {
                        glyph(
                            a,
                            R::new(title.x, b.y, s.s5, b.height),
                            if group.fold {
                                I::ChevronRight
                            } else {
                                I::ChevronDown
                            },
                            t,
                            p.text,
                        )
                    }
                    let offset = if i == 0 { s.s2 } else { s.s5 };
                    line_label(
                        a,
                        R::new(title.x + offset, b.y, title.width - offset, b.height),
                        &group.label,
                        f.copy,
                        if group.children.is_empty() {
                            Regular
                        } else {
                            SemiBold
                        },
                        p.text,
                        false,
                    );
                    if group.depth == 0 {
                        rule(a, R::new(b.x, b.y, self.body.width, b.height + s.s1), t)
                    }
                }
                Cell((i, k)) => {
                    if let Some(n) = self.read((i, k)) {
                        let total = i == 0 || self.is_total(k);
                        if !total {
                            let col = data_color(t, k % self.measures());
                            let value = (n.abs()
                                / self.scale[k % self.measures()].max(f64::MIN_POSITIVE))
                                as f32;
                            if self.bars {
                                let track = R::new(b.x, b.bottom() - s.s1, b.width, s.s1);
                                round(a, track, t.radii.sm, p.border_subtle);
                                let w = value * b.width;
                                round(
                                    a,
                                    R::new(
                                        if n < 0. { track.right() - w } else { track.x },
                                        track.y,
                                        w,
                                        track.height,
                                    ),
                                    t.radii.sm,
                                    col,
                                )
                            } else {
                                round(a, b, t.radii.sm, p.surface.mix(col, value * 0.26))
                            }
                        }
                        weighted_right(
                            a,
                            pad(b, s.s1),
                            &self.number(n),
                            f.copy,
                            if total { SemiBold } else { Medium },
                            p.text,
                        )
                    } else {
                        right(a, pad(b, s.s1), "—", f.copy, p.muted)
                    }
                }
                key => glyph(
                    a,
                    b,
                    match key {
                        Back | Left => I::ChevronLeft,
                        Right | Cycle(_) => I::ChevronRight,
                        Above => I::ChevronUp,
                        Below => I::ChevronDown,
                        Fields => I::Columns,
                        _ => I::MoreHorizontal,
                    },
                    t,
                    p.text,
                ),
            }
            if self.focus == hit.key && c.is_focus_visible(self.id()) {
                outline(a, b, t)
            }
        }
        if let Some(field) = dragged {
            let w = s.s8 * 4.;
            let pos = self.hits.pointer;
            let b = R::new(
                (pos.x - w / 2.).clamp(r.x, (r.right() - w).max(r.x)),
                (pos.y - c.control_height() - s.s2).max(r.y),
                w,
                c.control_height(),
            );
            round(a, b, t.radii.md, p.surface);
            outline(a, b, t);
            line_label(
                a,
                pad(b, s.s2),
                &self.names[field],
                f.copy,
                Medium,
                p.text,
                false,
            )
        }
        self.hits.overlay(a, c);
        self.hits.end_frame(a, t)
    }
}
impl PivotTable {
    fn source_rows(&self, a: &mut Canvas, c: &UiContext) {
        let t = c.theme;
        let p = &t.palette;
        let s = t.spacing;
        let h = c.control_height();
        let step = h + s.touch_gap;
        let b = self.body;
        let width = (b.width - (b.width * if c.compact { 0.39 } else { 0.3 }).min(s.s8 * 9.))
            / self.room.1 as f32;
        let gutter = b.width - self.room.1 as f32 * width;
        for j in 0..=self.room.0.min(self.drill.len() - self.first.0) {
            let y = b.y + j as f32 * step;
            let id = if j == 0 {
                None
            } else {
                Some(self.drill[self.first.0 + j - 1])
            };
            let label = id.map_or_else(|| "Source".into(), |v| format!("#{}", v + 1));
            line_label(
                a,
                R::new(b.x, y, gutter, h),
                &label,
                t.type_scale.label,
                Medium,
                p.muted,
                false,
            );
            for k in self.first.1..self.first.1 + self.room.1 {
                let text = if let Some(i) = id {
                    self.data[i].get(k).map_or("", String::as_str)
                } else {
                    &self.names[k]
                };
                line_label(
                    a,
                    pad(
                        R::new(
                            b.x + gutter + (k - self.first.1) as f32 * width,
                            y,
                            width,
                            h,
                        ),
                        s.s2,
                    ),
                    text,
                    t.type_scale.copy,
                    if j == 0 { SemiBold } else { Regular },
                    p.text,
                    false,
                )
            }
            rule(a, R::new(b.x, y, b.width, h), t)
        }
    }
}
