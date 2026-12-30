use super::*;
use Action::*;
impl Widget for JsonInspector {
    input_methods!();
    fn measure(&self, l: Constraints, c: &UiContext) -> Size {
        l.constrain(Size::new(
            c.theme.spacing.s8 * 30.,
            c.control_height() * 16.,
        ))
    }
    fn layout(&mut self, r: R, c: &UiContext) -> LayoutNode {
        let r = self.hits.begin(r, c);
        let t = c.theme;
        let s = t.spacing;
        let h = c.control_height();
        let step = h + s.touch_gap;
        let tools = if r.width < step * 8. { 3 } else { 4 };
        self.search = R::new(r.x, r.y, (r.width - tools as f32 * step).max(h), h);
        self.hits.add(Search, self.search, "Search JSON");
        for (i, (k, label)) in [
            (More, "Tree actions"),
            (After, "Next match"),
            (Before, "Previous match"),
            (Copy, "Copy value"),
        ]
        .into_iter()
        .take(tools)
        .enumerate()
        {
            self.hits
                .add(k, R::new(r.right() - h - i as f32 * step, r.y, h, h), label)
        }
        let top = r.y + step * 2.;
        let row = if c.compact {
            step
        } else {
            t.control_heights.xs + s.s1
        };
        self.capacity = ((r.bottom() - top) / row).floor().max(1.) as usize;
        self.first = self
            .first
            .min(self.shown.len().saturating_sub(self.capacity));
        let paging = self.shown.len() > self.capacity;
        let mut end = r.right();
        if paging {
            for (k, name) in [(Forward, "Next page"), (Back, "Previous page")] {
                self.hits.add(k, R::new(end - h, r.y + step, h, h), name);
                end -= step
            }
        }
        let path = self.ancestors(self.selected);
        let count = path
            .len()
            .min(((end - r.x) / (h + 2. * s.s3)).floor().max(1.) as usize);
        let max = (end - r.x + s.touch_gap) / count as f32 - s.touch_gap;
        let mut x = r.x;
        for &i in path
            .iter()
            .take(1)
            .chain(path.iter().skip(path.len() + 1 - count))
        {
            let name = &self.nodes[i].key;
            let w = (width(name, t.type_scale.copy) + s.s8).min(max).max(h);
            self.hits.add(Crumb(i), R::new(x, r.y + step, w, h), name);
            x += w + s.touch_gap
        }
        for (j, &i) in self
            .shown
            .iter()
            .skip(self.first)
            .take(self.capacity)
            .enumerate()
        {
            let n = &self.nodes[i];
            let state = if n.end == i + 1 {
                ""
            } else if n.expanded {
                "Collapse "
            } else {
                "Expand "
            };
            self.hits.add(
                Line(i),
                R::new(
                    r.x,
                    top + j as f32 * row,
                    r.width,
                    if c.compact { h } else { row },
                ),
                format!("{state}{} · {}", n.key, n.value),
            )
        }
        let mut root = self.hits.finish("JSON document", c, Some(self.search));
        if let Some(info) = root.semantics.as_mut() {
            info.role = Some(AccessRole::Tree)
        }
        if self.hits.menu.is_none() && self.hits.editor.is_none() && !self.hits.loading {
            for (hit, node) in self.hits.items.iter().zip(&mut root.children) {
                let Some(info) = node.semantics.as_mut() else {
                    continue;
                };
                if let Line(i) = hit.key {
                    let item = &self.nodes[i];
                    info.role = Some(AccessRole::TreeItem);
                    info.level = Some(item.level + 1);
                    info.states.expanded = (item.end > i + 1).then_some(item.expanded);
                    info.states.selected = Some(self.range().contains(&i));
                    if item.changed {
                        info.description = Some(item.change_label())
                    }
                }
            }
        }
        root
    }
    fn paint(&self, a: &mut Canvas, c: &UiContext) {
        let t = c.theme;
        let p = &t.palette;
        let s = t.spacing;
        let f = t.type_scale;
        let r = self.hits.bounds;
        self.hits.start_frame(a, t);
        if self.hits.loading {
            empty(a, r, t, true, "");
            self.hits.end_frame(a, t);
            return;
        }
        for hit in &self.hits.items {
            let b = hit.rect;
            self.hits.tint(a, hit, t);
            match hit.key {
                Search => {
                    round(a, b, t.radii.md, p.hover);
                    glyph(a, R::new(b.x, b.y, s.s8, b.height), I::Search, t, p.muted);
                    let caption = if self.query.is_empty() {
                        "Find in document"
                    } else {
                        &self.query
                    };
                    let reserve = if self.query.is_empty() {
                        0.
                    } else {
                        let index = self
                            .matches
                            .binary_search(&self.selected)
                            .map_or(0, |j| j + 1);
                        let text = format!("{} / {}", index, self.matches.len());
                        right(a, pad(b, s.s2), &text, f.label, p.muted);
                        width(&text, f.label) + s.s3
                    };
                    line_label(
                        a,
                        R::new(
                            b.x + s.s8,
                            b.y,
                            (b.width - s.s8 - s.s2 - reserve).max(0.),
                            b.height,
                        ),
                        caption,
                        f.copy,
                        Regular,
                        if self.query.is_empty() {
                            p.muted
                        } else {
                            p.text
                        },
                        false,
                    )
                }
                Crumb(i) => {
                    let selected = i == self.selected;
                    line_label(
                        a,
                        R::new(b.x + s.s1, b.y, b.width - s.s5, b.height),
                        &self.nodes[i].key,
                        f.copy,
                        if selected { SemiBold } else { Regular },
                        p.text,
                        false,
                    );
                    if !selected {
                        glyph(
                            a,
                            R::new(b.right() - s.s4, b.y, s.s4, b.height),
                            I::ChevronRight,
                            t,
                            p.muted,
                        )
                    }
                }
                Line(i) => self.draw_line(i, b, a, c),
                key => glyph(
                    a,
                    b,
                    match key {
                        More => I::MoreHorizontal,
                        Copy => I::Copy,
                        Before => I::ChevronUp,
                        After => I::ChevronDown,
                        Back => I::ChevronLeft,
                        _ => I::ChevronRight,
                    },
                    t,
                    p.text,
                ),
            }
        }
        self.hits.overlay(a, c);
        self.hits.end_frame(a, t)
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext) -> EventResponse {
        self.event(e, c)
    }
}
impl JsonInspector {
    fn draw_line(&self, i: usize, b: R, a: &mut Canvas, c: &UiContext) {
        let n = &self.nodes[i];
        let t = c.theme;
        let f = t.type_scale;
        let s = t.spacing;
        let p = &t.palette;
        let chosen = self.range().contains(&i);
        if chosen || n.changed {
            a.fill_rect(
                b,
                if chosen {
                    p.selected
                } else {
                    p.surface.mix(data_color(t, 4), 0.13)
                },
            );
        }
        if self.selected == i {
            a.fill_rect(R::new(b.x, b.y, s.s0_5, b.height), p.accent);
            if c.is_focus_visible(self.id()) {
                outline(a, b, t)
            }
        }
        let gutter = (width(&self.nodes.len().to_string(), f.label) + s.s5).max(s.s8);
        right(
            a,
            R::new(b.x, b.y, gutter - s.s2, b.height),
            &(i + 1).to_string(),
            f.label,
            p.muted,
        );
        let indent = if c.compact { s.s4 } else { s.s5 };
        let depth = n.level.min((b.width * 0.34 / indent) as usize);
        for j in 0..depth {
            a.fill_rect(
                R::new(
                    b.x + gutter + indent * (j as f32 + 0.5),
                    b.y,
                    t.border_width(),
                    b.height,
                ),
                p.border_subtle,
            )
        }
        let mut x = b.x + gutter + indent * depth as f32;
        if n.end > i + 1 {
            glyph(
                a,
                R::new(x, b.y, indent, b.height),
                if n.expanded {
                    I::ChevronDown
                } else {
                    I::ChevronRight
                },
                t,
                p.text,
            )
        }
        x += indent + s.s1;
        let key = if n.parent.is_some_and(|idx| self.nodes[idx].kind == 1) && !n.chunk {
            format!("[{}]", n.key)
        } else {
            n.key.clone()
        };
        let size = f.copy;
        let suffix = if n.kind <= 1 { "" } else { ":" };
        let name = format!("{key}{suffix}");
        let available = (b.right() - x - s.s2).max(0.);
        let note = n.changed.then(|| n.change_label());
        let available = available
            - note.as_ref().map_or(0., |text| {
                (width(text, f.label) + s.s4).min(available * 0.35)
            });
        let w = (width(&name, size) + s.s1).min(if n.chunk { available } else { available * 0.55 });
        let mark = self.matches.binary_search(&i).is_ok();
        let highlight = p.surface.mix(data_color(t, 4), 0.27);
        for (text, col, space) in [
            (&name, if n.level == 0 { p.text } else { ink(t, 0) }, w),
            (
                &n.value,
                if n.kind < 2 { p.muted } else { ink(t, n.kind) },
                (available - w - s.s1)
                    .max(0.)
                    .min(width(&n.value, size) + s.s1),
            ),
        ] {
            let part = R::new(x, b.y, space, b.height);
            if mark && text.to_lowercase().contains(&self.query) {
                round(
                    a,
                    R::new(
                        x,
                        b.center().y - s.s3,
                        (width(text, size) + s.s1).min(space),
                        s.s6,
                    ),
                    t.radii.sm,
                    highlight,
                )
            }
            line_label(a, part, text, size, Medium, col, false);
            x += space + s.s1
        }
        if let Some(note) = note {
            x += s.s2;
            line_label(
                a,
                R::new(x, b.y, (b.right() - x - s.s1).max(0.), b.height),
                &note,
                f.label,
                Regular,
                p.muted,
                false,
            )
        }
    }
}
