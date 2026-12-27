use rusty_gui::{AccessAction, prelude::*, widgets::draw_icon};

pub fn sample() -> Box<dyn Widget> {
    Box::new(Filing {
        handle: WidgetId::next(),
        id: WidgetId::next(),
        drag: DragTargets::new(),
        inside: false,
        moved: None,
        bounds: Rect::ZERO,
        rows: [Rect::ZERO; 4],
    })
}
struct Filing {
    handle: WidgetId,
    id: WidgetId,
    drag: DragTargets<&'static str>,
    inside: bool,
    moved: Option<&'static str>,
    bounds: Rect,
    rows: [Rect; 4],
}
impl Filing {
    fn names(&self) -> [&'static str; 3] {
        if self.inside {
            ["All folders", "Sketches", "Reference"]
        } else {
            ["Studio", "Library", "Archive"]
        }
    }
    fn update(&mut self) {
        if self.drag.take_open().is_some() {
            self.inside = true;
        }
        if let Some((_, name)) = self.drag.take_move() {
            self.moved = Some(name);
        }
    }
    fn source(&self) -> String {
        self.moved.map_or_else(
            || "Move two drawings".into(),
            |name| format!("Moved to {name}"),
        )
    }
    fn start(&mut self) {
        self.moved = None;
        self.drag.command(["a", "b"]);
    }
}
impl Widget for Filing {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.drag.wants_tick()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(
            ctx.theme.spacing.s8 * 12.,
            ctx.control_height() * 4. + ctx.theme.spacing.touch_gap * 3.,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let h = ctx.control_height();
        self.rows = std::array::from_fn(|i| {
            Rect::new(
                r.x,
                r.y + i as f32 * (h + ctx.theme.spacing.touch_gap),
                r.width,
                h,
            )
        });
        let names = self.names();
        let dest = names.into_iter().enumerate().map(|(i, n)| {
            let zone = DragTarget::new(n, n, self.rows[i + 1]);
            if n == "Studio" { zone.folder() } else { zone }
        });
        self.drag.set_targets(dest);
        let mut children=vec![LayoutNode::new(self.handle,self.source(),WidgetRole::Control,self.rows[0])
            .with_semantics(Semantics::new(AccessRole::Button).named(self.source()).described("Drag to a folder or press Enter, choose with arrows and confirm with Enter."))];
        children.extend(self.drag.nodes(ctx));
        LayoutNode::new(self.id, "Filing", WidgetRole::Container, r).with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let radius = CornerRadii::all(t.radii.md);
        let source = self.rows[0];
        c.fill_rounded_rect(
            source,
            radius,
            if self.drag.active() {
                p.press
            } else {
                p.surface_sunken
            },
        );
        c.draw_text_centered(
            &self.source(),
            source,
            t.type_scale.copy,
            FontWeight::SemiBold,
            p.text,
        );
        if ctx.is_focus_visible(self.id) && !self.drag.active() {
            c.draw_focus_ring(source, radius, t.focus_width, t.focus_offset, p.focus);
        }
        for (name, r) in self.names().into_iter().zip(self.rows[1..].iter().copied()) {
            let y = r.center().y;
            let icon = Rect::new(r.x + s.s3, y - s.s5 * 0.5, s.s5, s.s5);
            draw_icon(c, icon, IconName::Folder, t.input_border_width(), p.muted);
            let size = t.type_scale.copy;
            c.draw_text(
                name,
                Point::new(
                    icon.right() + s.s3,
                    y - rusty_gui::font::line_height(size) * 0.5,
                ),
                size,
                FontWeight::Medium,
                p.text,
            );
            if name == "Studio" {
                draw_icon(
                    c,
                    Rect::new(r.right() - s.s8, y - s.s2, s.s4, s.s4),
                    IconName::ChevronRight,
                    t.input_border_width(),
                    p.muted,
                );
            }
        }
        self.drag.paint(c, self.bounds, ctx);
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        if id == self.handle && *a == AccessAction::Press {
            self.start();
            return EventResponse::HANDLED_REPAINT;
        }
        let response = self.drag.action(id, a);
        self.update();
        response
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.drag.active() {
            let response = self.drag.event(e);
            self.update();
            return response;
        }
        match *e {
            Event::PointerDown { pos, .. }
            | Event::Touch {
                phase: TouchPhase::Started,
                pos,
                ..
            } if self.rows[0].contains_half_open(pos) => {
                self.moved = None;
                self.drag.begin(["a", "b"], e)
            }
            Event::KeyDown {
                key: Key::Enter | Key::Character(' '),
                ..
            } if ctx.is_focused(self.id) => {
                self.start();
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        }
    }
}
