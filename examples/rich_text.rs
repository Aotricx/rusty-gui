//! Selectable paragraphs and link activation in a small reading panel.
use rusty_gui::{
    Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight, Insets, LayoutNode, Point,
    Rect, Size, Theme, Tone, UiContext, Widget, WidgetId, WidgetRole, WindowConfig, font,
    platform::headless::HeadlessHost,
    run_window,
    widgets::rich_text::{RichText, TextSpan},
};

pub(crate) struct Guide {
    body: RichText,
    bounds: Rect,
    hint: &'static str,
}
impl Guide {
    pub(crate) fn new() -> Self {
        Self {
            body: RichText::new([
                TextSpan::new("Select any passage").weight(FontWeight::SemiBold),
                TextSpan::new(" with your mouse or use "),
                TextSpan::new("Shift + Arrow")
                    .code()
                    .weight(FontWeight::Medium),
                TextSpan::new(
                    " to extend a selection. Copying keeps the words and leaves the styling behind.\n\n",
                ),
                TextSpan::new("Try a link").weight(FontWeight::SemiBold),
                TextSpan::new(" with Tab and Enter, or click to explore the "),
                TextSpan::new("typography guide").link(1),
                TextSpan::new(" and "),
                TextSpan::new("keyboard reference").link(2),
                TextSpan::new(".\n\n"),
                TextSpan::new("Tip   ")
                    .tone(Tone::Success)
                    .weight(FontWeight::SemiBold),
                TextSpan::new("Drag across a link to select it without opening it.")
                    .tone(Tone::Neutral),
            ]),
            bounds: Rect::ZERO,
            hint: "Choose a link to see its description.",
        }
    }
}
impl Widget for Guide {
    fn id(&self) -> WidgetId {
        self.body.id()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(496., 304.))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let s = ctx.theme.spacing;
        let mut inner = r.inset(Insets::all(s.s6));
        let top = font::line_height(ctx.theme.type_scale.heading) + s.s4;
        inner.y += top;
        inner.height = (inner.height - top - s.s8).max(0.);
        let child = self.body.layout(inner, ctx);
        LayoutNode::new(self.id(), "Guide", WidgetRole::Container, r)
            .with_interactive(false)
            .with_children(vec![child])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let inner = self.bounds.inset(Insets::all(s.s6));
        c.fill_rounded_rect(self.bounds, CornerRadii::all(t.radii.xl), p.surface);
        c.push_clip(self.bounds);
        c.draw_text(
            "Working with rich text",
            Point::new(inner.x, inner.y),
            t.type_scale.heading,
            FontWeight::SemiBold,
            p.text,
        );
        self.body.paint(c, ctx);
        c.fill_rect(
            Rect::new(
                inner.x,
                inner.bottom() - s.s6,
                inner.width,
                t.focus_width * 0.5,
            ),
            p.border_subtle,
        );
        c.draw_text(
            self.hint,
            Point::new(
                inner.x,
                inner.bottom() - font::line_height(t.type_scale.label),
            ),
            t.type_scale.label,
            FontWeight::Medium,
            p.muted,
        );
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let response = self.body.handle_event(e, ctx);
        if let Some(id) = self.body.take_activated() {
            self.hint = if id == 1 {
                "Typography guide  /  Use weight for emphasis and underlines for links."
            } else {
                "Keyboard reference  /  Use Shift + Tab to visit the previous link."
            };
        }
        response
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let guide = Guide::new();
    if let Some(i) = args.iter().position(|s| s == "--snapshot") {
        let path = args.get(i + 1).ok_or("missing snapshot path")?;
        let mut h = HeadlessHost::new(guide, theme, 560, 364, 2., false);
        let findings = h.audit();
        assert!(findings.is_empty(), "{findings:#?}");
        h.render_to_png(path)?;
    } else {
        run_window(WindowConfig::desktop("Rich text", 560, 364, theme), guide)?;
    }
    Ok(())
}
