use super::*;
use Part::*;
impl Widget for DataGrid {
    input_methods!();
    fn measure(&self, l: Constraints, c: &UiContext) -> Size {
        l.constrain(Size::new(
            l.max_width.min(c.theme.spacing.s8 * 48.),
            c.control_height() * 15. + c.theme.spacing.s6,
        ))
    }
    fn layout(&mut self, r: R, c: &UiContext) -> LayoutNode {
        let t = c.theme;
        let s = t.spacing;
        let ctrl = c.control_height();
        let mut h = ctrl + s.s3;
        if !c.compact {
            h = r.height / (r.height / h).floor().max(1.)
        }
        self.hits.begin(r);
        let y = r.y + h;
        let bottom = r.bottom() - h;
        let body = R::new(r.x, y, r.width, (bottom - y).max(0.));
        self.layout.body = body;
        self.layout.row = h;
        let editing = self.hits.editor.is_some();
        let mut edit = None;
        if c.compact {
            let step = ctrl + s.touch_gap;
            let per = ((body.height / step).floor() as usize).max(1);
            if self.detail {
                self.hits
                    .add(Back, R::new(r.x, r.y, ctrl, ctrl), "Back to records");
                let start = self.cursor.1 / per * per;
                for (i, k) in (start..self.order.len()).take(per).enumerate() {
                    let rect = R::new(r.x, y + step * i as f32, r.width - step, ctrl);
                    self.hits.add(
                        Menu(k),
                        R::new(r.right() - ctrl, rect.y, ctrl, ctrl),
                        format!("{} options", self.headers[self.order[k]]),
                    );
                    self.hits.add(Field(k), rect, &self.headers[self.order[k]]);
                    if k == self.cursor.1 {
                        edit = Some(rect)
                    }
                }
            } else {
                self.hits.add(
                    Options,
                    R::new(r.right() - ctrl, r.y, ctrl, ctrl),
                    "Column actions",
                );
                let stride = step + s.s6;
                self.layout.row = stride;
                let cap = (body.height / stride).floor().max(1.) as usize;
                self.phone_page = self
                    .phone_page
                    .min(self.lines.len().saturating_sub(1) / cap);
                for (i, index) in (self.phone_page * cap..self.lines.len())
                    .take(cap)
                    .enumerate()
                {
                    let rect = R::new(r.x, y + stride * i as f32, r.width, stride - s.touch_gap);
                    match &self.lines[index] {
                        Line::Row(row) if !self.order.is_empty() => {
                            self.hits
                                .add(Card(*row), rect, self.value(*row, 0).to_owned())
                        }
                        Line::Group(name, ..) => {
                            self.hits.add(Band(index), rect, format!("Fold {name}"))
                        }
                        _ => {}
                    }
                }
            }
            if !editing {
                self.hits
                    .add(Previous, R::new(r.x, bottom, ctrl, ctrl), "Previous page");
                self.hits.add(
                    Next,
                    R::new(r.right() - ctrl, bottom, ctrl, ctrl),
                    "Next page",
                );
            }
        } else {
            for (k, w) in self.widths.iter_mut().enumerate() {
                if *w == 0. {
                    *w = match self.kinds[k] {
                        CellKind::Person => s.s8 * 6.,
                        CellKind::Check => s.s8 * 5.,
                        _ if k == 0 => s.s8 * 8.,
                        _ => s.s8 * 5.,
                    }
                }
            }
            let total: f32 = self.order.iter().map(|&k| self.widths[k]).sum();
            let mut used = 0.;
            let fit = self
                .order
                .iter()
                .take_while(|&&i| {
                    if used + self.widths[i] > r.width {
                        return false;
                    }
                    used += self.widths[i];
                    true
                })
                .count();
            let extra = if self.resize == 0. && fit > 0 {
                (r.width - used) / fit as f32
            } else {
                (r.width - total).max(0.) / self.order.len().max(1) as f32
            };
            let mut x = 0.;
            let mut pin = 0.;
            let mut spans = vec![];
            for (j, &k) in self.order.iter().enumerate() {
                let w = self.widths[k] + if j < fit { extra } else { 0. };
                if j < self.pin && x + w <= r.width - s.s8 * 4. {
                    pin = x + w
                }
                spans.push((x, w));
                x += w
            }
            let v = &mut self.layout;
            v.pin = pin;
            v.limit = P::new(
                (x - r.width).max(0.),
                (h * self.lines.len() as f32 - body.height).max(0.),
            );
            if self.reveal {
                if let Some((x, w)) = spans.get(self.cursor.1) {
                    if *x >= pin {
                        v.offset.x = v.offset.x.min(x - pin).max(x + w - r.width)
                    }
                }
                if let Some(i) = self
                    .lines
                    .iter()
                    .position(|l| matches!(l,Line::Row(n) if *n==self.cursor.0))
                {
                    let top = i as f32 * h;
                    v.offset.y = v.offset.y.min(top).max(top + h - body.height)
                }
                self.reveal = false;
            }
            v.offset.x = v.offset.x.clamp(0., v.limit.x);
            v.offset.y = v.offset.y.clamp(0., v.limit.y);
            let start = (v.offset.y / h) as usize;
            let rows = start..(start + (body.height / h).ceil() as usize + 1).min(self.lines.len());
            for (k, (x, w)) in spans.into_iter().enumerate() {
                let left = if x < pin { r.x } else { r.x + pin };
                let x = r.x + x - if x < pin { 0. } else { v.offset.x };
                if x + w <= left || x >= r.right() {
                    continue;
                }
                let clip = R::new(left, r.y, r.right() - left, h);
                let g = t.control_heights.xs;
                let name = &self.headers[self.order[k]];
                self.hits.clipped(
                    Title(k),
                    R::new(x, r.y, w - g - ctrl, h),
                    format!("Sort {name}"),
                    clip,
                );
                self.hits.clipped(
                    Menu(k),
                    R::new(x + w - g - ctrl, r.y, ctrl, h),
                    format!("{name} options"),
                    clip,
                );
                self.hits.clipped(
                    Grip(k),
                    R::new(x + w - g, r.y, g, h),
                    format!("Resize {name}"),
                    clip,
                );
                let clip = R::new(left, body.y, r.right() - left, body.height);
                for i in rows.clone() {
                    if let Line::Row(row) = self.lines[i] {
                        let rect = R::new(x, y + i as f32 * h - v.offset.y, w, h);
                        if self.cursor == (row, k) {
                            edit = rect.intersection(&clip)
                        }
                        let text = self.rows[self.visible[row]]
                            .get(self.order[k])
                            .map_or("", String::as_str);
                        self.hits
                            .clipped(Cell((row, k)), rect, format!("{name} · {text}"), clip)
                    }
                }
            }
            for i in rows {
                if let Line::Group(name, ..) = &self.lines[i] {
                    self.hits.clipped(
                        Band(i),
                        R::new(r.x, y + h * i as f32 - v.offset.y, r.width, h),
                        format!("Fold {name}"),
                        body,
                    )
                }
            }
        }
        if editing {
            let row = R::new(r.x, bottom, r.width, ctrl);
            if self.filtering || edit.is_none_or(|e| e.width < ctrl || e.height < ctrl) {
                edit = Some(R::new(r.x, bottom, r.width - 2. * (ctrl + s.s2), ctrl))
            }
            self.hits.add(
                Apply,
                R::new(row.right() - ctrl, bottom, ctrl, ctrl),
                "Apply edit",
            );
            self.hits.add(
                Cancel,
                R::new(row.right() - 2. * ctrl - s.s2, bottom, ctrl, ctrl),
                "Cancel edit",
            );
        }
        let mut root = self.hits.finish(
            if self.detail {
                "Record details"
            } else {
                "Records"
            },
            c,
            edit,
        );
        if editing && !self.hits.loading {
            for hit in self
                .hits
                .items
                .iter()
                .filter(|h| matches!(h.key, Apply | Cancel))
            {
                root.children.push(
                    LayoutNode::new(hit.id, &hit.name, WidgetRole::Control, hit.rect)
                        .with_interactive(true)
                        .with_semantics(
                            Semantics::new(AccessRole::Button)
                                .named(&hit.name)
                                .with_actions(&[AccessActionKind::Press]),
                        ),
                );
            }
        }
        if self.hits.menu.is_none() && self.hits.editor.is_none() && !self.hits.loading {
            for (hit, node) in self.hits.items.iter().zip(&mut root.children) {
                let Some(info) = node.semantics.as_mut() else {
                    continue;
                };
                match hit.key {
                    Cell((i, k)) => {
                        info.role = Some(AccessRole::Cell);
                        info.states.selected =
                            Some(self.range().contains(&i) && self.col_range().contains(&k));
                        info.place = Some((i + 1, self.visible.len()));
                    }
                    Title(_) => info.role = Some(AccessRole::ColumnHeader),
                    Band(i) => {
                        if let Line::Group(name, _, _) = &self.lines[i] {
                            info.states.expanded = Some(!self.fold.contains(name))
                        }
                    }
                    Field(j) => info.description = Some(self.value(self.cursor.0, j).into()),
                    _ => {}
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
        let body = self.layout.body;
        let head = R::new(r.x, r.y, r.width, body.y - r.y);
        let footer = R::new(r.x, body.bottom(), r.width, head.height);
        a.push_clip(r);
        a.fill_rect(r, p.surface);
        a.fill_rect(head, p.surface_sunken);
        rule(a, head, t);
        if c.compact {
            line_label(
                a,
                pad(head, s.s8 * 2.),
                if self.detail {
                    "Record details"
                } else {
                    "Records"
                },
                f.copy_lg,
                SemiBold,
                p.text,
                true,
            )
        }
        if self.hits.loading || self.lines.is_empty() {
            empty(a, body, t, self.hits.loading, "No matching records")
        }
        if !self.hits.loading {
            for hit in &self.hits.items {
                let b = hit.rect;
                let inner = pad(b, s.s3);
                a.push_clip(hit.clip);
                self.hits.tint(a, hit, t);
                match hit.key {
                    Title(k) => {
                        let col = self.order[k];
                        line_label(
                            a,
                            inner,
                            &self.headers[col],
                            f.label,
                            SemiBold,
                            p.text,
                            false,
                        );
                        if let Some((_, desc)) = self.sort.filter(|(i, _)| *i == col) {
                            glyph(
                                a,
                                R::new(b.right() - s.s4, b.y, s.s4, b.height),
                                if desc { I::ArrowDown } else { I::ArrowUp },
                                t,
                                p.text,
                            )
                        }
                    }
                    Menu(_) | Options => glyph(a, b, I::MoreHorizontal, t, p.muted),
                    Grip(_) => a.fill_rect(
                        R::new(b.center().x, b.center().y - s.s2, t.border_width(), s.s4),
                        p.field_edge,
                    ),
                    Band(i) => {
                        if let Line::Group(name, n, sums) = &self.lines[i] {
                            a.fill_rect(b, p.surface_sunken);
                            let closed = self.fold.contains(name);
                            glyph(
                                a,
                                R::new(b.x, b.y, s.s8, b.height),
                                if closed {
                                    I::ChevronRight
                                } else {
                                    I::ChevronDown
                                },
                                t,
                                p.text,
                            );
                            let total = sums
                                .iter()
                                .enumerate()
                                .filter(|(k, _)| self.kinds[*k] == CellKind::Number)
                                .map(|(k, v)| format!("{}  {v}", self.headers[k]))
                                .collect::<Vec<_>>()
                                .join("     ");
                            line_label(
                                a,
                                pad(b, s.s8),
                                &format!("{name}    ·    {n}"),
                                f.copy,
                                SemiBold,
                                p.text,
                                false,
                            );
                            right(a, pad(b, s.s4), &total, f.label, p.muted);
                            rule(a, b, t)
                        }
                    }
                    Cell((row, k)) => {
                        if self.range().contains(&row) && self.col_range().contains(&k) {
                            a.fill_rect(b, p.selected)
                        }
                        self.paint_value(a, inner, row, k, t);
                        rule(a, b, t);
                        if self.cursor == (row, k) {
                            if c.is_focus_visible(self.id()) {
                                a.draw_focus_ring(
                                    b.inflate(-s.s1),
                                    CornerRadii::ZERO,
                                    t.focus_width,
                                    t.focus_offset,
                                    p.focus,
                                )
                            } else {
                                a.stroke_rounded_rect(
                                    b,
                                    CornerRadii::ZERO,
                                    t.input_border_width(),
                                    p.accent_ink,
                                )
                            }
                        }
                    }
                    Card(row) => {
                        if self.anchor.0 != self.cursor.0 && self.range().contains(&row) {
                            a.fill_rect(b, p.selected)
                        }
                        if row == self.cursor.0 && c.is_focus_visible(self.id()) {
                            a.draw_focus_ring(
                                b.inflate(-s.s1),
                                CornerRadii::all(t.radii.md),
                                t.focus_width,
                                t.focus_offset,
                                p.focus,
                            )
                        }
                        let top = R::new(inner.x, b.y, inner.width - s.s6, b.height / 2.);
                        line_label(
                            a,
                            top,
                            self.value(row, 0),
                            f.copy_lg,
                            SemiBold,
                            p.text,
                            false,
                        );
                        let summary = (1..self.order.len())
                            .take(3)
                            .map(|k| self.value(row, k))
                            .collect::<Vec<_>>()
                            .join("   ·   ");
                        line_label(
                            a,
                            R::new(top.x, top.bottom(), top.width, top.height),
                            &summary,
                            f.copy,
                            Regular,
                            p.muted,
                            false,
                        );
                        glyph(
                            a,
                            R::new(inner.right() - s.s6, b.y, s.s6, b.height),
                            I::ChevronRight,
                            t,
                            p.muted,
                        );
                        rule(a, b, t)
                    }
                    Field(k) => {
                        let w = inner.width * 0.34;
                        line_label(
                            a,
                            R::new(inner.x, b.y, w, b.height),
                            &self.headers[self.order[k]],
                            f.label,
                            Medium,
                            p.muted,
                            false,
                        );
                        self.paint_value(
                            a,
                            R::new(inner.x + w, b.y, inner.width - w, b.height),
                            self.cursor.0,
                            k,
                            t,
                        );
                        rule(a, b, t)
                    }
                    _ => glyph(
                        a,
                        b,
                        match hit.key {
                            Apply => I::Check,
                            Cancel => I::Close,
                            Next => I::ChevronRight,
                            _ => I::ChevronLeft,
                        },
                        t,
                        p.text,
                    ),
                }
                a.pop_clip()
            }
            if !c.compact && self.layout.pin > 0. && !self.lines.is_empty() {
                for i in 0..6 {
                    a.fill_rect(
                        R::new(
                            r.x + self.layout.pin + i as f32 * t.border_width(),
                            r.y,
                            t.border_width(),
                            footer.y - r.y,
                        ),
                        p.text.with_alpha(0.09 * (1. - i as f32 / 6.)),
                    )
                }
            }
            if self.layout.limit.x > 0. && !c.compact {
                let w = (r.width - self.layout.pin).max(0.);
                let scale = w / (w + self.layout.limit.x);
                round(
                    a,
                    R::new(
                        r.x + self.layout.pin + scale * self.layout.offset.x,
                        footer.y - s.s1,
                        w * scale,
                        s.s1,
                    ),
                    t.radii.pill,
                    p.field_edge,
                )
            }
            if self.hits.editor.is_none() {
                if c.compact {
                    line_label(
                        a,
                        pad(footer, s.s8 * 2.),
                        &format!("{} records", self.visible.len()),
                        f.label,
                        Medium,
                        p.muted,
                        true,
                    )
                } else {
                    line_label(
                        a,
                        pad(footer, s.s3),
                        &format!("{} records", self.visible.len()),
                        f.label,
                        Medium,
                        p.muted,
                        false,
                    );
                    let (n, sum) = self.stats;
                    if n > 0 {
                        right(
                            a,
                            pad(footer, s.s4),
                            &format!("Sum   {sum}      Average   {:.2}", sum / n as f64),
                            f.copy,
                            p.text,
                        )
                    }
                }
            }
            if let Some((Title(k), start)) = self.hits.down {
                let pos = self.hits.pointer;
                if (pos.x - start.x).abs() > s.s1 {
                    let ghost = R::new(pos.x - s.s8 * 2., head.bottom(), s.s8 * 4., head.height);
                    round(a, ghost, t.radii.md, p.surface_overlay);
                    outline(a, ghost, t);
                    line_label(
                        a,
                        ghost,
                        &self.headers[self.order[k]],
                        f.label,
                        Medium,
                        p.text,
                        true,
                    )
                }
            }
            self.hits.overlay(a, c)
        }
        a.pop_clip()
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext) -> EventResponse {
        self.event(e, c)
    }
}
impl DataGrid {
    fn paint_value(&self, a: &mut Canvas, r: R, row: usize, k: usize, t: &Theme) {
        let value = self.value(row, k);
        let f = t.type_scale;
        let p = &t.palette;
        let s = t.spacing;
        match self.kinds[self.order[k]] {
            CellKind::Number => right(a, r, value, f.copy, p.text),
            CellKind::Person => avatar(a, r, value, t),
            CellKind::Check => {
                let b = R::new(r.x, r.center().y - s.s2, s.s4, s.s4);
                a.stroke_rounded_rect(
                    b,
                    CornerRadii::all(t.radii.xs),
                    t.border_width(),
                    p.field_edge,
                );
                if value == "true" {
                    glyph(a, b, I::Check, t, p.text)
                }
            }
            CellKind::Status => {
                let index = value.bytes().map(usize::from).sum::<usize>();
                let w = (width(value, f.label) + s.s5).min(r.width);
                let b = R::new(r.x, r.center().y - s.s3, w, s.s6);
                round(
                    a,
                    b,
                    t.radii.pill,
                    p.surface.mix(data_color(t, index), 0.12),
                );
                line_label(a, b, value, f.label, Medium, ink(t, index), true)
            }
            CellKind::Progress => {
                let amount = value
                    .trim_end_matches('%')
                    .parse::<f32>()
                    .unwrap_or_default()
                    .clamp(0., 100.);
                let mut b = R::new(
                    r.x,
                    r.center().y - s.s0_5,
                    (r.width - s.s8 - s.s4).max(0.),
                    s.s1,
                );
                round(a, b, t.radii.pill, p.border);
                b.width *= amount / 100.;
                round(a, b, t.radii.pill, data_color(t, 2));
                right(a, r, &format!("{amount}%"), f.label, p.text)
            }
            CellKind::Date => {
                glyph(a, R::new(r.x, r.y, s.s4, r.height), I::Calendar, t, p.muted);
                line_label(
                    a,
                    R::new(r.x + s.s6, r.y, r.width - s.s6, r.height),
                    value,
                    f.copy,
                    Regular,
                    p.text,
                    false,
                )
            }
            CellKind::Text => line_label(
                a,
                r,
                value,
                f.copy,
                if k == 0 { Medium } else { Regular },
                p.text,
                false,
            ),
        }
    }
}
