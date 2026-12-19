//! SVG subset showcase: original icons tinted by theme tokens. Run with `--snapshot <path.png> [--light]`.
use rusty_gui::{
    Canvas, Constraints, Event, EventResponse, FontWeight, LayoutNode, Point, Rect, Size, Theme,
    UiContext, Widget, WidgetId, WidgetRole, WindowConfig, font,
    platform::headless::HeadlessHost,
    run_window,
    svg::SvgDocument,
    widgets::svg::{Svg, SvgTint},
};
use std::sync::Arc;

const STROKE: &str = "fill='none' stroke='currentColor' stroke-width='1.75' stroke-linecap='round' stroke-linejoin='round'";

// Original line icons on a 24-unit grid.
fn icons() -> Vec<(&'static str, String, SvgTint)> {
    let wrap = |body: &str| format!("<svg viewBox='0 0 24 24' {STROKE}>{body}</svg>");
    vec![
        ("Clock", wrap("<circle cx='12' cy='12' r='9'/><path d='M12 7v5l3.5 3'/>"), SvgTint::Text),
        ("Heart", wrap("<path d='M12 20.5C5 15.5 3 12 3 8.8A4.8 4.8 0 0 1 12 6.4a4.8 4.8 0 0 1 9 2.4c0 3.2-2 6.7-9 11.7z'/>"), SvgTint::Danger),
        ("Bell", wrap("<path d='M6 17V11a6 6 0 0 1 12 0v6l1.5 2h-15z'/><path d='M10 21h4'/>"), SvgTint::Muted),
        ("Layers", wrap("<polygon points='12,3 21,8 12,13 3,8'/><polyline points='3,12 12,17 21,12'/><polyline points='3,16 12,21 21,16'/>"), SvgTint::Text),
        ("Check", wrap("<rect x='3' y='3' width='18' height='18' rx='5'/><path d='M8 12.5l3 3 5-6'/>"), SvgTint::Success),
        ("Compass", wrap("<circle cx='12' cy='12' r='9'/><path d='M15.5 8.5l-2 5-5 2 2-5z'/>"), SvgTint::Info),
        ("Warning", wrap("<path d='M12 4l9 16H3z'/><path d='M12 10v4M12 17v.5'/>"), SvgTint::Warning),
        ("Star", "<svg viewBox='0 0 24 24' fill='currentColor'><path d='M12 2.8l2.8 5.9 6.4.8-4.7 4.4 1.2 6.4L12 17.2 6.3 20.3l1.2-6.4L2.8 9.5l6.4-.8z'/></svg>".to_string(), SvgTint::Accent),
        ("Power", wrap("<path d='M12 3v8'/><path d='M7 6.2a8 8 0 1 0 10 0'/>"), SvgTint::Text),
        ("Chevrons", wrap("<path d='M7 8l5 5 5-5'/><path d='M7 13l5 5 5-5' opacity='0.5'/>"), SvgTint::Muted),
        ("Arc", wrap("<path d='M4 18a8 8 0 0 1 16 0'/><circle cx='12' cy='18' r='1.4' fill='currentColor'/>"), SvgTint::Accent),
        ("Gear dots", "<svg viewBox='0 0 24 24'><g fill='currentColor'><circle cx='6' cy='12' r='2'/><circle cx='12' cy='12' r='2' opacity='0.66'/><circle cx='18' cy='12' r='2' opacity='0.33'/></g></svg>".to_string(), SvgTint::Text),
    ]
}

pub(crate) struct Showcase {
    id: WidgetId,
    bounds: Rect,
    items: Vec<(&'static str, Svg)>,
    large: Svg,
}

impl Showcase {
    pub(crate) fn new() -> Result<Self, String> {
        let mut items = Vec::new();
        for (name, src, tint) in icons() {
            let doc = Arc::new(SvgDocument::parse(&src).map_err(|e| e.to_string())?);
            items.push((
                name,
                Svg::new(doc, name)
                    .with_tint(tint)
                    .with_size(Size::new(32., 32.)),
            ));
        }
        let big = icons().remove(7).1;
        let doc = Arc::new(SvgDocument::parse(&big).map_err(|e| e.to_string())?);
        Ok(Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            items,
            large: Svg::new(doc, "Large star")
                .with_tint(SvgTint::Accent)
                .with_size(Size::new(96., 96.)),
        })
    }
    fn cell(&self, i: usize, t: &Theme) -> Rect {
        let s = t.spacing;
        let (cols, w, h) = (6usize, 112., 88.);
        let x = self.bounds.x + (i % cols) as f32 * w;
        let y = self.bounds.y + t.control_heights.touch + s.s3 + (i / cols) as f32 * h;
        Rect::new(x, y, w - s.s3, h - s.s3)
    }
    fn icon_rect(&self, i: usize, t: &Theme) -> Rect {
        let c = self.cell(i, t);
        Rect::new(c.center().x - 16., c.y + t.spacing.s2, 32., 32.)
    }
}

impl Widget for Showcase {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let mut node = LayoutNode::new(self.id, "SVG icons", WidgetRole::Container, r);
        for i in 0..self.items.len() {
            let rect = self.icon_rect(i, ctx.theme);
            node.children.push(self.items[i].1.layout(rect, ctx));
        }
        let big = Rect::new(
            r.x,
            self.cell(11, ctx.theme).bottom() + ctx.theme.spacing.s6,
            96.,
            96.,
        );
        node.children.push(self.large.layout(big, ctx));
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        c.draw_text(
            "SVG icons",
            Point::new(self.bounds.x, self.bounds.y),
            t.type_scale.display,
            FontWeight::SemiBold,
            t.palette.text,
        );
        for (i, (name, svg)) in self.items.iter().enumerate() {
            svg.paint(c, ctx);
            let cell = self.cell(i, t);
            let size = t.type_scale.label;
            let m = font::measure_text(name, size, FontWeight::Regular);
            c.draw_text(
                name,
                Point::new(
                    cell.center().x - m.width * 0.5,
                    self.icon_rect(i, t).bottom() + t.spacing.s2,
                ),
                size,
                FontWeight::Regular,
                t.palette.muted,
            );
        }
        self.large.paint(c, ctx);
        c.draw_text(
            "Scales from the viewBox; currentColor follows a theme token",
            Point::new(
                self.bounds.x + 96. + t.spacing.s4,
                self.cell(11, t).bottom() + t.spacing.s6 + 40.,
            ),
            t.type_scale.copy,
            FontWeight::Regular,
            t.palette.muted,
        );
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let t = if args.iter().any(|s| s == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let (w, h) = (720, 420);
    let showcase = Showcase::new()?;
    if let Some(i) = args.iter().position(|s| s == "--snapshot") {
        let path = args.get(i + 1).ok_or("Missing snapshot path")?;
        let mut host = HeadlessHost::new(showcase, t, w, h, 2., false);
        let findings = host.audit();
        if !findings.is_empty() {
            return Err(format!("{findings:?}"));
        }
        host.render_to_png(path).map_err(|e| e.to_string())?;
        Ok(())
    } else {
        run_window(WindowConfig::desktop("SVG icons", w, h, t), showcase)
    }
}
