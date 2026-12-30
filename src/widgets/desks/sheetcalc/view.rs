use super::*;
use Action::*;
impl Widget for FormulaSheet {
    input_methods!();
    fn measure(&self, l: Constraints, c: &UiContext) -> Size {
        l.constrain(Size::new(
            c.theme.spacing.s8 * 36.,
            c.control_height() * 16.,
        ))
    }
    fn layout(&mut self, r: R, c: &UiContext) -> LayoutNode {
        let r = self.hits.begin(r, c);
        let t = c.theme;
        let s = t.spacing;
        let gap = s.touch_gap;
        let h = c.control_height();
        let step = h + gap;
        let gutter = if c.compact { s.s8 } else { s.s8 + s.s2 };
        let bar_x = r.x + gutter + s.s8;
        self.bar = R::new(bar_x, r.y, (r.right() - bar_x - step * 2.).max(h), h);
        self.hits.add(Formula, self.bar, "Formula bar");
        self.hits
            .add(More, R::new(r.right() - h, r.y, h, h), "Number format");
        if !self.history.is_empty() {
            self.hits
                .add(Undo, R::new(r.right() - h - step, r.y, h, h), "Undo");
        }
        self.completion = R::new(bar_x, r.y + step, self.bar.width.min(s.s8 * 7.), h);
        let height = if c.compact { step } else { h };
        let y = r.y + step + t.control_heights.sm;
        self.body = R::new(
            r.x + gutter,
            y,
            (r.width - gutter).max(0.),
            (r.bottom() - y - step).max(0.),
        );
        let min = if c.compact {
            h * 2. + gap * 2.
        } else {
            s.s8 * 4.
        };
        self.room = (
            (self.body.height / height).floor().max(1.) as usize,
            (self.body.width / min).floor().max(1.) as usize,
        );
        self.first.0 = self
            .first
            .0
            .min(self.data.raw.len().saturating_sub(self.room.0));
        self.first.1 = self
            .first
            .1
            .min(self.data.width.saturating_sub(self.room.1));
        let mut x = r.right();
        for (key, name, visible) in [
            (Right, "Next columns", self.data.width > self.room.1),
            (Left, "Previous columns", self.data.width > self.room.1),
            (DownPage, "Next rows", self.rows().len() > self.room.0),
            (UpPage, "Previous rows", self.rows().len() > self.room.0),
        ] {
            if visible {
                self.hits
                    .add(key, R::new(x - h, r.bottom() - h, h, h), name);
                x -= step
            }
        }
        let corner = range(self.cursor, self.anchor).1;
        let inset = if c.compact { gap } else { 0. };
        for i in self.first.0..self.first.0 + self.room.0 {
            for k in self.first.1..self.first.1 + self.room.1 {
                let at = (i, k);
                let b = self.box_at(at, c);
                let mut target = R::new(b.x, b.y, b.width - inset, b.height - inset);
                let val = self.result(i, k);
                if at == corner && !self.data.raw.is_empty() {
                    let d = if c.compact { h } else { t.control_heights.xs };
                    let grip = R::new(target.right() - d, target.bottom() - d, d, d);
                    target.width -= d + inset;
                    self.hits.add(Fill, grip, "Fill selection")
                }
                self.hits.add(
                    Cell(at),
                    target,
                    format!(
                        "{} · {}",
                        address(at),
                        if val.is_empty() { "Blank" } else { &val }
                    ),
                )
            }
        }
        let mut root = self.hits.finish("Worksheet", c, Some(self.bar));
        if self.hits.menu.is_none() && self.hits.editor.is_none() && !self.hits.loading {
            for (hit, node) in self.hits.items.iter().zip(&mut root.children) {
                let Some(info) = node.semantics.as_mut() else {
                    continue;
                };
                if let Cell(at) = hit.key {
                    let (lo, hi) = range(self.cursor, self.anchor);
                    info.role = Some(AccessRole::Cell);
                    info.states.selected =
                        Some((lo.0..=hi.0).contains(&at.0) && (lo.1..=hi.1).contains(&at.1));
                } else if hit.key == Fill {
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
        let f = t.type_scale;
        let p = &t.palette;
        let h = c.control_height();
        self.hits.start_frame(a, t);
        if self.hits.loading {
            empty(a, r, t, true, "");
            self.hits.end_frame(a, t);
            return;
        }
        let name = R::new(r.x, r.y, self.body.x - r.x, h);
        line_label(
            a,
            name,
            &address(self.cursor),
            f.copy,
            SemiBold,
            p.text,
            true,
        );
        line_label(
            a,
            R::new(name.right(), r.y, s.s8, h),
            "ƒx",
            f.copy,
            Medium,
            p.muted,
            true,
        );
        round(a, self.bar, t.radii.sm, p.hover);
        if self.history.is_empty() {
            glyph(
                a,
                R::new(r.right() - 2. * h - s.touch_gap, r.y, h, h),
                I::Undo,
                t,
                p.field_edge,
            )
        }
        let raw = self.data.raw(self.cursor);
        line_label(a, pad(self.bar, s.s2), raw, f.copy, Regular, p.text, false);
        let header = R::new(
            r.x,
            self.body.y - t.control_heights.sm,
            r.width,
            t.control_heights.sm,
        );
        a.fill_rect(header, p.hover);
        rule(a, header, t);
        let mut end = r.right();
        let (lo, hi) = range(self.cursor, self.anchor);
        let mut selection = None::<R>;
        for hit in &self.hits.items {
            let at = match hit.key {
                Cell(at) => at,
                Fill | Formula => continue,
                key => {
                    self.hits.tint(a, hit, t);
                    if hit.rect.y > self.body.y {
                        end = end.min(hit.rect.x)
                    }
                    glyph(
                        a,
                        hit.rect,
                        match key {
                            Undo => I::Undo,
                            More => I::Sliders,
                            Left => I::ChevronLeft,
                            Right => I::ChevronRight,
                            UpPage => I::ChevronUp,
                            _ => I::ChevronDown,
                        },
                        t,
                        p.text,
                    );
                    continue;
                }
            };
            let b = self.box_at(at, c);
            let (i, k) = at;
            let row = (lo.0..=hi.0).contains(&i);
            let col = (lo.1..=hi.1).contains(&k);
            if k == self.first.1 {
                let num = R::new(r.x, b.y, self.body.x - r.x, b.height);
                a.fill_rect(num, if row { p.selected } else { p.hover });
                line_label(a, num, &(i + 1).to_string(), f.label, Medium, p.text, true);
                rule(a, num, t)
            }
            if i == self.first.0 {
                let letter = R::new(b.x, header.y, b.width, header.height);
                if col {
                    a.fill_rect(letter, p.selected)
                }
                line_label(a, letter, &column(k), f.label, SemiBold, p.text, true)
            }
            if row && col {
                a.fill_rect(b, p.surface.mix(p.selected, 0.55));
                selection = Some(if let Some(v) = selection {
                    R::new(v.x, v.y, b.right().max(v.right()) - v.x, b.bottom() - v.y)
                } else {
                    b
                });
            } else if self.hits.hover == Some(hit.key) {
                a.fill_rect(b, p.hover)
            }
            if let Some(to) = self.fill {
                let (start, finish) = range(hi, to);
                if (start.0..=finish.0).contains(&i) && (start.1..=finish.1).contains(&k) {
                    a.fill_rect(b, p.selected)
                }
            }
            rule(a, b, t);
            a.fill_rect(
                R::new(
                    b.right() - t.border_width(),
                    b.y,
                    t.border_width(),
                    b.height,
                ),
                p.border_subtle,
            );
            let text = self.result(i, k);
            let error = text.starts_with('#') && self.data.raw(at).starts_with('=');
            let bold = self.styled.contains_key(&i);
            if self.styled.get(&i) == Some(&true) {
                a.fill_rect(
                    R::new(b.x, b.y, b.width, t.input_border_width()),
                    p.field_edge,
                )
            }
            let box_text = pad(b, s.s2);
            if error {
                a.fill_polygon(
                    &[
                        P::new(b.right() - s.s2, b.y),
                        P::new(b.right(), b.y),
                        P::new(b.right(), b.y + s.s2),
                    ],
                    data_color(t, 7),
                )
            }
            if self.data.raw(at).parse::<f64>().is_ok()
                || self.data.raw(at).starts_with('=') && !error
            {
                weighted_right(
                    a,
                    box_text,
                    &text,
                    f.copy,
                    if bold { SemiBold } else { Medium },
                    p.text,
                )
            } else {
                line_label(
                    a,
                    box_text,
                    &text,
                    f.copy,
                    if bold { SemiBold } else { Regular },
                    if error { ink(t, 7) } else { p.text },
                    false,
                )
            }
        }
        if let Some(b) = selection {
            a.stroke_rounded_rect(
                b,
                CornerRadii::all(0.),
                if c.is_focus_visible(self.id()) {
                    t.focus_width
                } else {
                    t.input_border_width()
                },
                p.focus,
            );
            if self.hits.rect(Fill).is_some() {
                let d = if c.compact { s.s3 } else { s.s2 };
                a.fill_rect(R::new(b.right() - d, b.bottom() - d, d, d), p.accent)
            }
        }
        let footer = R::new(r.x, r.bottom() - h, end - r.x, h);
        let value = self.result(self.cursor.0, self.cursor.1);
        let tip = match value.as_str() {
            "#DIV/0" => "Cannot divide by zero or average an empty range",
            "#REF" => "Reference outside this sheet",
            "#CYCLE" => "Circular reference",
            "#NAME" => "Unknown function",
            "#VALUE" => "Expected a number",
            "#SYNTAX" => "Check operators, ranges and parentheses",
            "#DEPTH" => "Formula too deeply nested",
            "#NUM" => "Number out of range",
            _ => "",
        };
        let summary = if !tip.is_empty() {
            tip.into()
        } else if self.anchor != self.cursor {
            format!(
                "{} : {}    ·    {} cells",
                address(lo),
                address(hi),
                (hi.0 - lo.0 + 1) * (hi.1 - lo.1 + 1)
            )
        } else {
            format!(
                "{} rows    ·    {} columns",
                self.rows().len(),
                self.data.width
            )
        };
        line_label(
            a,
            pad(footer, s.s2),
            &summary,
            f.label,
            Medium,
            if tip.is_empty() { p.muted } else { ink(t, 7) },
            false,
        );
        self.hits.overlay(a, c);
        if let Some(edit) = &self.hits.editor {
            let text = edit.value();
            if text.starts_with('=') {
                for (j, (start, token, at)) in self.data.references(text).enumerate() {
                    let col = ink(t, j);
                    if at.0 >= self.first.0
                        && at.0 - self.first.0 < self.room.0
                        && at.1 >= self.first.1
                        && at.1 - self.first.1 < self.room.1
                    {
                        a.stroke_rounded_rect(
                            self.box_at(at, c),
                            CornerRadii::all(0.),
                            t.focus_width,
                            col,
                        )
                    }
                    let x = self.bar.x + s.s3 + width(&text[..start], f.copy);
                    if x >= self.bar.right() {
                        break;
                    }
                    a.fill_rect(
                        R::new(
                            x,
                            self.bar.bottom() - s.s1,
                            width(token, f.copy).min(self.bar.right() - x),
                            s.s0_5,
                        ),
                        col,
                    )
                }
            }
            if let Some(v) = self.suggestion() {
                round(a, self.completion, t.radii.sm, p.selected);
                line_label(
                    a,
                    pad(self.completion, s.s2),
                    &format!("{v}    Tab"),
                    f.copy,
                    Medium,
                    p.text,
                    false,
                )
            }
        }
        self.hits.end_frame(a, t)
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext) -> EventResponse {
        self.event(e, c)
    }
}
impl FormulaSheet {
    fn box_at(&self, (i, k): Pos, c: &UiContext) -> R {
        let w = self.body.width / self.room.1 as f32;
        let h = c.control_height()
            + if c.compact {
                c.theme.spacing.touch_gap
            } else {
                0.
            };
        R::new(
            self.body.x + (k - self.first.1) as f32 * w,
            self.body.y + (i - self.first.0) as f32 * h,
            w,
            h,
        )
    }
}
