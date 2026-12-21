//! Hover/focus anchored `Tooltip` surface.
use super::{
    dialog::{Entrance, Layer, place, shifted, surface},
    label,
};
use crate::{
    AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight, Insets,
    LayerKind, LayerStack, LayoutNode, Pace, Rect, Semantics, Size, UiContext, Widget, WidgetId,
    WidgetRole, font, overlay::AnchorPlacement,
};
use std::{cell::RefCell, rc::Rc};

/// Passive desktop hint. Supply the target's rectangle to layout and forward
/// pointer moves. Focus can follow a separate control via [Self::with_target].
pub struct Tooltip {
    entrance: Entrance,
    layer: Layer,
    text: String,
    target: Option<WidgetId>,
    viewport: Option<Rect>,
    anchor: Rect,
    popup: Option<Rect>,
    hovered: bool,
}
impl Tooltip {
    /// Creates a hidden tooltip.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            layer: Layer::new(),
            text: text.into(),
            target: None,
            viewport: None,
            entrance: Entrance::settled(),
            anchor: Rect::ZERO,
            popup: None,
            hovered: false,
        }
    }
    /// Binds visibility to the focused state of this target.
    #[must_use]
    pub fn with_target(mut self, id: WidgetId) -> Self {
        self.target = Some(id);
        self
    }
    /// Registers this passive hint with the host stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.layer.bind(layers);
        self
    }
    /// Sets the window bounds used for placement.
    pub fn set_viewport(&mut self, v: Rect) {
        self.viewport = Some(v)
    }
    /// Whether the label is currently displayed.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.popup.is_some()
    }
    fn refresh(&mut self, ctx: &UiContext<'_>) {
        if ctx.compact {
            self.hovered = false
        }
        if !ctx.compact && (self.hovered || ctx.is_focus_visible(self.target.unwrap_or(self.id())))
        {
            let size = self.measure(Constraints::loose(Size::new(f32::MAX, f32::MAX)), ctx);
            let popup = place(
                self.anchor,
                size,
                self.viewport,
                AnchorPlacement::TopStart,
                ctx,
            );
            self.popup = Some(popup);
            self.layer.register(LayerKind::Passive, vec![popup], false);
        } else {
            self.popup = None;
            // A later keyboard focus can arrive through layout alone.
            self.entrance = Entrance::settled();
            self.layer.remove();
        }
    }
}
impl Widget for Tooltip {
    fn id(&self) -> WidgetId {
        self.layer.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let text = font::measure_text(&self.text, t.type_scale.label, FontWeight::Medium);
        c.constrain(Size::new(
            text.width + 2. * t.spacing.s3,
            text.height + 2. * t.spacing.s2,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.anchor = r;
        self.refresh(ctx);
        if self.is_visible() {
            self.entrance.prepare(ctx);
        }
        let p = &ctx.theme.palette;
        LayoutNode::new(
            self.id(),
            &self.text,
            WidgetRole::Overlay,
            self.popup.unwrap_or(Rect::new(r.x, r.y, 0., 0.)),
        )
        .with_passive()
        .with_semantics(Semantics::new(AccessRole::Tooltip).named(&self.text))
        .with_contrast(p.text, p.surface_overlay, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if ctx.compact {
            return;
        }
        if let Some(r) = self.popup {
            self.entrance
                .paint_popup(c, self.anchor, r, ctx, |c, delta| {
                    let r = shifted(r, delta);
                    let t = ctx.theme;
                    surface(c, r, CornerRadii::all(t.radii.md), 3, ctx);
                    label(
                        c,
                        r.inset(Insets::symmetric(t.spacing.s2, 0.)),
                        &self.text,
                        t.type_scale.label,
                        t.palette.text,
                        true,
                    )
                });
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let old = self.popup;
        match e {
            Event::PointerMove(pos) => self.hovered = self.anchor.contains_half_open(*pos),
            Event::FocusLost => self.hovered = false,
            _ => {}
        }
        if matches!(e, Event::FocusLost) {
            self.refresh(&UiContext {
                focused: None,
                ..*ctx
            })
        } else {
            self.refresh(ctx)
        }
        let mut response = EventResponse {
            needs_repaint: old != self.popup,
            ..EventResponse::IGNORED
        };
        if self.is_visible() {
            if old.is_none() {
                self.entrance = Entrance::start(Pace::Fast);
            }
            response = response.merge(self.entrance.advance(e, ctx));
        }
        response
    }
}
