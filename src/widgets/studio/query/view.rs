use super::*;
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, Event, EventResponse, Key, LayoutNode,
    LivePoliteness, RouteItem, Semantics, Size, UiContext, WidgetRole,
    widgets::agent::common::{Nav, metrics, para_height, text_width},
};

impl QueryBuilder {
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let id = self
            .router
            .focused()
            .and_then(|i| self.controls.get(*i))
            .map(|c| c.input.widget().id());
        self.router.paint_ctx(self.id, id, ctx)
    }
    fn plan(&self, r: Rect, ctx: &UiContext<'_>) -> (Doc, Vec<Rect>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let m = metrics(ctx);
        let gap = s.touch_gap;
        let pad = if ctx.compact { s.s2 } else { s.s3 };
        let left = r.x + pad;
        let w = (r.width - pad * 2.).max(0.);
        let tr = self.words;
        let mut d = Doc::new();
        let mut boxes = Vec::with_capacity(self.controls.len());
        let mut y = r.y + pad;
        let undo = tr("Undo");
        let undo_w = (text_width(&undo, m.copy) + s.s6).max(m.row).min(w);
        let title = tr("Match");
        let title_w = if self.undo.is_empty() {
            w
        } else {
            w - undo_w - gap
        };
        let mut undo_rect = Rect::ZERO;
        let summary = self.summary();
        // Avoid a screen of prose before the first control in a long filter.
        let long = para_height(&summary, m.copy, w) > crate::font::line_height(m.copy) * 6.;
        let mut expand = Rect::ZERO;
        if long {
            expand = Rect::new(left, y, title_w, m.row);
        } else {
            d.strong(Rect::new(left, y, title_w, m.row), &title, m.copy, p.muted);
        }
        if !self.undo.is_empty() {
            undo_rect = Rect::new(left + w - undo_w, y, undo_w, m.row);
        }
        y += m.row + s.s1;
        boxes.extend([expand, undo_rect]);
        let shown = if long && !self.expanded {
            let count = self
                .controls
                .iter()
                .filter(|c| c.part == Part::Field)
                .count();
            let status = if self.is_valid() {
                tr("conditions")
            } else {
                tr("conditions · Check rule")
            };
            format!("{count} {status}")
        } else {
            summary
        };
        y += d.para(left, y, w, &shown, m.copy, p.text) + s.s4;
        let edit = (text_width(&tr("Edit"), m.copy) + s.s6 + s.s5).max(m.row);
        let add = (text_width(&tr("Add"), m.copy) + s.s6 + s.s5).max(m.row);
        let mut rails: Vec<(usize, f32, f32)> = vec![];
        let rail = |d: &mut Doc, (_, x, start): (usize, f32, f32), end: f32| {
            d.rect(
                Rect::new(x, start, s.s0_5, (end - start).max(0.)),
                t.radii.sm,
                Some(p.border_strong),
                None,
            );
        };
        for row in self.controls[2..].chunk_by(|a, b| a.path == b.path) {
            let path = &row[0].path;
            let depth = path.len();
            let group = row[0].part == Part::Join;
            while rails.last().is_some_and(|v| v.0 >= depth) {
                if let Some(bar) = rails.pop() {
                    rail(&mut d, bar, y - gap);
                }
            }
            let indent = (rails.len() as f32 * s.s3).min(w * 0.12);
            let x = left + indent;
            let width = w - indent;
            let mut node = &self.rule;
            for &i in path {
                if let Some(child) = node.children().and_then(|v| v.get(i)) {
                    node = child;
                }
            }
            let group_start = y;
            let num = number(path);
            let num_w = if num.is_empty() {
                0.
            } else {
                text_width(&num, m.label) + gap
            };
            let controls = if group {
                row.len()
            } else {
                row.len() - usize::from(depth > 0)
            };
            let edit_w = if depth > 0 { edit + gap } else { 0. };
            let mut col = x;
            if group {
                let join = (text_width(&tr("Any"), m.copy) + s.s6 + s.s5).max(m.row);
                let split = width < num_w + join + add + gap + edit_w;
                let rows = if split { 2. } else { 1. };
                let h = rows * m.row + (rows - 1.) * gap;
                d.rect(
                    Rect::new(x, y, width, h),
                    t.radii.md,
                    Some(p.surface_sunken),
                    None,
                );
                if depth > 0 {
                    d.text_center(Rect::new(x, y, num_w, m.row), &num, m.label, p.muted);
                    col += num_w;
                }
                let available = x + width - col;
                let join_w = if split {
                    available
                } else {
                    (available - add - gap - edit_w).min(join + s.s8)
                };
                boxes.push(Rect::new(col, y, join_w, m.row));
                if split {
                    y += m.row + gap;
                }
                let menu = if split && depth > 0 {
                    (width - gap) * 0.5
                } else {
                    add.min(width)
                };
                boxes.push(Rect::new(
                    x + width
                        - menu
                        - if split && depth > 0 {
                            menu + gap
                        } else {
                            edit_w
                        },
                    y,
                    menu,
                    m.row,
                ));
                if depth > 0 {
                    let ew = if split { menu } else { edit };
                    boxes.push(Rect::new(x + width - ew, y, ew, m.row));
                    rails.push((depth, x + s.s1, group_start + h + gap));
                }
                y += m.row;
            } else {
                let date = row.iter().any(|c| matches!(c.input, Input::Date(_)));
                let extra = if date { s.s8 } else { 0. };
                let avail = width - edit_w - num_w - (controls - 1) as f32 * gap - extra;
                let stacked = ctx.compact || avail < controls as f32 * (m.copy * 6. + s.s4);
                let beside = stacked && depth > 0 && width - edit_w - num_w >= m.copy * 7. + s.s5;
                if depth > 0 {
                    d.text(
                        Rect::new(x, y, if stacked { width - edit_w } else { num_w }, m.row),
                        &num,
                        m.label,
                        p.muted,
                    );
                }
                if stacked && depth > 0 && !beside {
                    y += m.row + gap;
                } else {
                    col += num_w;
                }
                let mut bottom = y;
                for c in &row[..controls] {
                    let cell = if beside && c.part == Part::Field {
                        width - edit_w - num_w
                    } else if stacked {
                        width
                    } else {
                        avail / controls as f32
                            + if matches!(c.input, Input::Date(_)) {
                                extra
                            } else {
                                0.
                            }
                    };
                    let h = c
                        .input
                        .widget()
                        .measure(Constraints::loose(Size::new(cell, f32::INFINITY)), ctx)
                        .height
                        .max(m.row);
                    boxes.push(Rect::new(col, y, cell, h));
                    bottom = bottom.max(y + h);
                    if stacked {
                        y = bottom + gap;
                        col = x;
                    } else {
                        col += cell + gap;
                    }
                }
                if depth > 0 {
                    boxes.push(Rect::new(x + width - edit, group_start, edit, m.row));
                }
                y = bottom;
            }
            if let Some(reason) = node.issue(&self.fields) {
                if depth > 0 {
                    y += s.s1;
                    let warning = if reason == "Missing field" {
                        node.explain(&self.fields, tr)
                    } else {
                        tr(reason)
                    };
                    y += d.para(x, y, width, &warning, m.label, p.text);
                }
            }
            y += if group { gap } else { s.s3 };
        }
        for bar in rails {
            rail(&mut d, bar, y - gap);
        }

        d.height = y - r.y + pad;
        d.card_behind(Rect::new(r.x, r.y, r.width, d.height), t);
        (d, boxes)
    }
    fn route(
        &mut self,
        mut dispatch: impl FnMut(&mut Router<usize>, &mut [RouteItem<'_, usize>]) -> EventResponse,
    ) -> EventResponse {
        let draft_before = self
            .router
            .focused()
            .and_then(|&i| self.controls[i].input.draft())
            .map(|s| s.to_owned());
        let mut items = self
            .controls
            .iter_mut()
            .enumerate()
            .filter(|(_, c)| !c.rect.is_empty())
            .map(|(i, c)| RouteItem::leaf(i, c.rect, c.input.widget_mut()))
            .collect::<Vec<_>>();
        let mut response = dispatch(&mut self.router, &mut items);
        let focused = self.router.focused().copied();
        if self.typing.is_some()
            && !focused.is_some_and(|i| {
                self.controls[i].part == Part::Value
                    && Some(&self.controls[i].path) == self.typing.as_ref()
            })
        {
            self.typing = None;
        }
        for (i, c) in self.controls.iter_mut().enumerate() {
            if let Some(raw) = c.input.draft() {
                if focused != Some(i) || raw == draft_before.as_deref().unwrap_or_default() {
                    continue;
                }
            }
            let (index, draft) = match &mut c.input {
                Input::Pick(p) => match p.take_changed() {
                    Some(i) => (Some(i), None),
                    None => continue,
                },
                Input::Button(b) => {
                    if b.was_clicked() {
                        (None, None)
                    } else {
                        continue;
                    }
                }
                Input::Text(t) if focused == Some(i) => (None, Some(t.value().to_owned())),
                Input::Date(d) if focused == Some(i) => (
                    None,
                    Some(
                        d.date()
                            .map_or_else(|| d.value().to_owned(), |v| v.format_iso()),
                    ),
                ),
                _ => continue,
            };
            response.needs_repaint |= self.apply(i, index, draft);
            break;
        }
        response
    }
}
impl Widget for QueryBuilder {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let w = if c.max_width.is_finite() {
            c.max_width
        } else {
            ctx.theme.spacing.s8 * 18.
        };
        c.constrain(Size::new(
            w,
            self.plan(Rect::new(0., 0., w, 0.), ctx).0.height,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (doc, boxes) = self.plan(r, ctx);
        self.doc = doc;
        self.bounds = r;
        let child = self.child(ctx);
        let mut children = Vec::new();
        for (c, b) in self.controls.iter_mut().zip(boxes) {
            c.rect = b;
            if !b.is_empty() {
                children.push(c.input.widget_mut().layout(b, &child));
            }
        }
        LayoutNode::new(self.id, "QueryBuilder", WidgetRole::Container, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(self.summary())
                    .live(LivePoliteness::Polite),
            )
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.doc
            .paint(c, ctx, &Nav::default(), self.id, self.bounds);
        let child = self.child(ctx);
        for open in [false, true] {
            for v in &self.controls {
                if !v.rect.is_empty() && v.input.open() == open {
                    v.input.widget().paint(c, &child);
                }
            }
        }
    }
    fn wants_tick(&self) -> bool {
        self.controls.iter().any(|c| c.input.widget().wants_tick())
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.controls
            .get(*self.router.focused()?)?
            .input
            .widget()
            .ime_cursor_rect(&self.child(ctx))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let id = self.id;
        let front = self.controls.iter().position(|c| c.input.open());
        let child = self.child(ctx);
        // A closed action menu must never remove a row through type-ahead.
        let typing = match e {
            Event::TextInput(_) => true,
            Event::KeyDown {
                key: Key::Character(ch),
                ..
            } => *ch != ' ',
            _ => false,
        };
        if front.is_none()
            && typing
            && self
                .router
                .focused()
                .is_some_and(|&i| matches!(self.controls[i].part, Part::Add | Part::Edit))
        {
            return EventResponse::IGNORED;
        }
        self.route(|router, items| {
            if !matches!(e, Event::Tick { .. }) {
                if let Some(item) = items.iter_mut().find(|item| Some(item.key) == front) {
                    return item.widget.handle_event(e, &child);
                }
            }
            if matches!(e, Event::FocusGained) && router.focused().is_none() && ctx.is_focused(id) {
                router.traverse(id, items, false, ctx);
            }
            router.route(id, items, e, ctx)
        })
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let child = self.child(ctx);
        self.route(|router, items| {
            for item in items {
                let r = item.widget.handle_accessibility_action(target, a, &child);
                if r.handled || r.request_focus {
                    router.set_focused(Some(item.key));
                    return r;
                }
            }
            EventResponse::IGNORED
        })
    }
}
