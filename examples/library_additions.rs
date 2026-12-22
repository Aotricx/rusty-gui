//! Showcase of the drawing and container additions: backdrop blur and frosted surfaces,
//! offscreen layers (rotated drag preview, entrance fade), dashed rounded outlines, wrapped
//! centered text, the new icons, a frameless embedded `TextEditor`, heading-size `RichText`,
//! `CodeBlock::height` and the reusable `Router` that drives the interactive children.
//!
//! - Live window: `./scripts/dev.sh preview library_additions`
//! - Headless 2x snapshots:
//!   `./scripts/dev.sh snapshot library_additions -- --snapshot .private/evidence/library-additions-dark.png`
//!   `./scripts/dev.sh snapshot library_additions -- --snapshot .private/evidence/library-additions-light.png --light`
//!   Options: `--size <w>x<h>` (default 1280x800), `--compact` touch sizing.

use std::env;
use std::process;

use rusty_gui::font::{self, FontWeight};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::{WindowConfig, data_color, run_window};

const NEW_ICONS: [(IconName, &str); 15] = [
    (IconName::Link, "Link"),
    (IconName::Diagram, "Diagram"),
    (IconName::Branch, "Branch"),
    (IconName::Star, "Star"),
    (IconName::Reply, "Reply"),
    (IconName::Code, "Code"),
    (IconName::Maximize, "Maximize"),
    (IconName::Minimize, "Minimize"),
    (IconName::CheckCircle, "Done"),
    (IconName::CrossCircle, "Failed"),
    (IconName::Clock, "Pending"),
    (IconName::Circle, "Idle"),
    (IconName::ExternalLink, "External link"),
    (IconName::Columns, "Columns"),
    (IconName::Archive, "Archive"),
];

const SNIPPET: &str = "canvas.draw_frosted(rect, radii, 12.0, scrim);\ncanvas.stroke_dashed_rounded_rect(rect, radii, 1.5, ink, 6.0, 4.0);\ncanvas.draw_rotated(bounds, pivot, 0.12, 0.8, |c| card.paint(c, ctx));";

/// Keys the router uses for the interactive children.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Heading,
    Editor,
    Code,
}

struct Showcase {
    id: WidgetId,
    bounds: Rect,
    panels: [Rect; 5],
    icons: Vec<(Rect, &'static str, Icon)>,
    card: Card,
    heading: RichText,
    editor: TextEditor,
    code: CodeBlock,
    heading_rect: Rect,
    composer: Rect,
    editor_rect: Rect,
    code_rect: Rect,
    router: Router<Part>,
}

impl Showcase {
    fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            panels: [Rect::ZERO; 5],
            icons: NEW_ICONS
                .iter()
                .map(|&(name, label)| (Rect::ZERO, label, Icon::new(name)))
                .collect(),
            card: Card::new()
                .with_title("Drag preview")
                .with_subtitle("Painted once, rotated")
                .with_footer_text("render_widget + draw_layer"),
            heading: RichText::new([
                TextSpan::new("Selectable heading with ").weight(FontWeight::SemiBold),
                TextSpan::new("a link").link(1).weight(FontWeight::SemiBold),
            ]),
            editor: TextEditor::new()
                .with_label("Reply")
                .with_frameless(true)
                .with_placeholder("Write a reply")
                .with_value(
                    "A frameless editor sits inside the surface it is embedded in, so the host owns the border, fill and focus treatment.",
                ),
            code: CodeBlock::new(Language::Rust, SNIPPET),
            heading_rect: Rect::ZERO,
            composer: Rect::ZERO,
            editor_rect: Rect::ZERO,
            code_rect: Rect::ZERO,
            router: Router::new(),
        }
    }

    fn focused_child(&self) -> Option<WidgetId> {
        match self.router.focused()? {
            Part::Heading => Some(self.heading.id()),
            Part::Editor => Some(self.editor.id()),
            Part::Code => Some(self.code.id()),
        }
    }

    fn child_ctx<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        self.router.paint_ctx(self.id, self.focused_child(), ctx)
    }

    /// Body of panel `i`: the panel inset by padding and below its title band.
    fn body(panel: Rect, ctx: &UiContext<'_>) -> Rect {
        let t = ctx.theme;
        let title = font::line_height(t.type_scale.label) + t.spacing.s3;
        Rect::new(
            panel.x + t.spacing.s4,
            panel.y + t.spacing.s4 + title,
            (panel.width - t.spacing.s4 * 2.0).max(0.0),
            (panel.height - t.spacing.s4 * 2.0 - title).max(0.0),
        )
    }

    fn card_rect(&self, ctx: &UiContext<'_>) -> Rect {
        let b = Self::body(self.panels[1], ctx);
        Rect::new(b.x, b.y, b.width * 0.56, b.height * 0.5)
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
        let t = ctx.theme;
        let gap = t.spacing.s4;
        let pw = (r.width - gap * 2.0) / 3.0;
        let ph = (r.height - gap) / 2.0;
        let col = |i: usize| r.x + i as f32 * (pw + gap);
        for (i, panel) in self.panels.iter_mut().take(3).enumerate() {
            *panel = Rect::new(col(i), r.y, pw, ph);
        }
        self.panels[3] = Rect::new(col(0), r.y + ph + gap, pw, ph);
        self.panels[4] = Rect::new(col(1), r.y + ph + gap, pw * 2.0 + gap, ph);
        let child = self.child_ctx(ctx);
        let mut nodes = Vec::new();

        // Icons: four columns of 24px symbols with labels underneath.
        let body = Self::body(self.panels[3], ctx);
        let cell_w = body.width / 4.0;
        let rows = self.icons.len().div_ceil(4).max(1) as f32;
        let cell_h = (body.height / rows).min(96.0);
        let icon = t.control_heights.xs;
        for (i, (rect, _, widget)) in self.icons.iter_mut().enumerate() {
            let (cx, cy) = ((i % 4) as f32, (i / 4) as f32);
            *rect = Rect::new(body.x + cx * cell_w, body.y + cy * cell_h, cell_w, cell_h);
            let at = Rect::new(
                rect.center().x - icon * 0.5,
                rect.y + t.spacing.s2,
                icon,
                icon,
            );
            nodes.push(widget.layout(at, &child));
        }

        // Layers panel: the live card is laid out in its slot; previews are painted copies.
        let card = self.card_rect(ctx);
        nodes.push(self.card.layout(card, &child));

        // Embedded panel: heading, framed composer around a frameless editor, code block.
        let body = Self::body(self.panels[4], ctx);
        let heading = self.heading.measure(
            Constraints::loose(Size::new(body.width, body.height)),
            &child,
        );
        self.heading_rect = Rect::new(body.x, body.y, body.width, heading.height);
        let inset = t.spacing.s3;
        let mut y = self.heading_rect.bottom() + t.spacing.s3;
        let editor_w = body.width - inset * 2.0;
        let editor_h = self
            .editor
            .measure(Constraints::loose(Size::new(editor_w, body.height)), &child)
            .height;
        self.composer = Rect::new(body.x, y, body.width, editor_h + inset * 2.0);
        self.editor_rect = Rect::new(body.x + inset, y + inset, editor_w, editor_h);
        y = self.composer.bottom() + t.spacing.s3;
        let code_h = self.code.height(&child).min((body.bottom() - y).max(0.0));
        self.code_rect = Rect::new(body.x, y, body.width, code_h);
        nodes.push(self.heading.layout(self.heading_rect, &child));
        nodes.push(self.editor.layout(self.editor_rect, &child));
        nodes.push(self.code.layout(self.code_rect, &child));
        LayoutNode::new(self.id, "LibraryAdditions", WidgetRole::Container, r).with_children(nodes)
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let titles = [
            "Backdrop blur",
            "Offscreen layers",
            "Dashed outline and wrapped text",
            "New icons",
            "Embedded editing",
        ];
        let xl = CornerRadii::all(t.radii.xl);
        for (panel, title) in self.panels.iter().zip(titles) {
            c.fill_rounded_rect(*panel, xl, p.surface);
            c.stroke_rounded_rect(*panel, xl, 1.0, p.border_subtle);
            c.draw_text(
                title,
                Point::new(panel.x + t.spacing.s4, panel.y + t.spacing.s4),
                t.type_scale.label,
                FontWeight::Medium,
                p.muted,
            );
        }
        let child = self.child_ctx(ctx);

        // 1. Backdrop blur: colorful art under a frosted, rounded surface.
        let body = Self::body(self.panels[0], ctx);
        let md = CornerRadii::all(t.radii.lg);
        c.push_clip(body);
        c.fill_rounded_rect(body, md, p.surface_sunken);
        for i in 0..8usize {
            let w = body.width / 8.0;
            let rect = Rect::new(body.x + i as f32 * w, body.y, w + 1.0, body.height);
            c.fill_rect(rect, data_color(t, i));
        }
        for i in 0..5usize {
            let f = i as f32;
            c.fill_circle(
                Point::new(
                    body.x + body.width * (0.12 + 0.2 * f),
                    body.y + body.height * (0.25 + 0.5 * (f % 2.0)),
                ),
                body.height * 0.16,
                data_color(t, (i + 3) % 8),
            );
        }
        c.pop_clip();
        let glass = Rect::new(
            body.x + body.width * 0.14,
            body.y + body.height * 0.22,
            body.width * 0.72,
            body.height * 0.56,
        );
        c.draw_elevation_shadow(glass, md, 3, t.mode);
        c.draw_frosted(glass, md, t.spacing.s3, p.surface_overlay.with_alpha(0.72));
        c.stroke_rounded_rect(glass, md, 1.0, p.border);
        let text_box = glass.inflate(-t.spacing.s4);
        c.draw_text_wrapped(
            "Frosted surface. The art behind it is blurred in one pass, whatever the radius.",
            text_box,
            &WrappedText::new(t.type_scale.copy, FontWeight::Medium, p.text).centered(),
        );

        // 2. Offscreen layers: live card, rotated drag preview, entrance fades.
        let body = Self::body(self.panels[1], ctx);
        let card = self.card_rect(ctx);
        self.card.paint(c, &child);
        let pivot = card.center();
        let drag = Transform2D::rotate_about(0.12, pivot)
            .then(Transform2D::translate(body.width * 0.4, body.height * 0.34));
        c.draw_layer(card.inflate(t.spacing.s1), drag, 0.85, |layer| {
            self.card.paint(layer, &child);
        });
        let chip_w = (body.width - t.spacing.s2 * 3.0) / 4.0;
        let chip_h = t.control_heights.md;
        for (i, opacity) in [0.25_f32, 0.5, 0.75, 1.0].into_iter().enumerate() {
            let rect = Rect::new(
                body.x + i as f32 * (chip_w + t.spacing.s2),
                body.bottom() - chip_h,
                chip_w,
                chip_h,
            );
            c.draw_with_opacity(rect, opacity, |layer| {
                let r = CornerRadii::all(t.radii.md);
                layer.fill_rounded_rect(rect, r, p.surface_raised);
                layer.stroke_rounded_rect(rect, r, 1.0, p.border);
                layer.draw_text_centered(
                    &format!("{:.0}%", opacity * 100.0),
                    rect,
                    t.type_scale.label,
                    FontWeight::Medium,
                    p.text,
                );
            });
        }

        // 3. Dashed outlines and wrapped, centered text.
        let body = Self::body(self.panels[2], ctx);
        let target = Rect::new(body.x, body.y, body.width, body.height * 0.62);
        c.stroke_dashed_rounded_rect(target, md, 1.5, p.border_strong, 6.0, 4.0);
        c.draw_text_centered(
            "Drop files here to attach them to this thread",
            target.inflate(-t.spacing.s6),
            t.type_scale.copy,
            FontWeight::Regular,
            p.muted,
        );
        let pill = Rect::new(
            body.x,
            target.bottom() + t.spacing.s4,
            body.width,
            t.control_heights.lg,
        );
        c.stroke_dashed_rounded_rect(
            pill,
            CornerRadii::all(t.radii.pill),
            1.5,
            p.border_strong,
            4.0,
            3.0,
        );
        c.draw_text_centered(
            "Pill-shaped target",
            pill,
            t.type_scale.label,
            FontWeight::Medium,
            p.muted,
        );

        // 4. Icons.
        for (cell, label, icon) in &self.icons {
            icon.paint(c, &child);
            let m = font::measure_text(label, t.type_scale.label, FontWeight::Regular);
            c.draw_text(
                label,
                Point::new(
                    cell.center().x - m.width * 0.5,
                    cell.y + t.spacing.s2 + t.control_heights.xs + t.spacing.s2,
                ),
                t.type_scale.label,
                FontWeight::Regular,
                p.muted,
            );
        }

        // 5. Embedded editing: the host draws the composer chrome around the bare editor.
        self.heading.paint(c, &child);
        let focused = self.router.focused() == Some(&Part::Editor) && ctx.is_focused(self.id);
        c.fill_rounded_rect(self.composer, md, p.surface_sunken);
        c.stroke_rounded_rect(
            self.composer,
            md,
            if focused { 1.5 } else { 1.0 },
            if focused { p.focus } else { p.border },
        );
        self.editor.paint(c, &child);
        self.code.paint(c, &child);
    }

    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut items = [
            RouteItem::leaf(Part::Heading, self.heading_rect, &mut self.heading),
            RouteItem::leaf(Part::Editor, self.editor_rect, &mut self.editor),
            RouteItem::leaf(Part::Code, self.code_rect, &mut self.code),
        ];
        self.router.route(self.id, &mut items, event, ctx)
    }

    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let child = self.child_ctx(ctx);
        self.editor.ime_cursor_rect(&child)
    }
}

fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1).map(String::as_str)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let (w, h) = arg_value(&args, "--size")
        .and_then(|v| v.split_once('x'))
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .unwrap_or((1280, 800));
    let compact = args.iter().any(|a| a == "--compact");

    if let Some(out) = arg_value(&args, "--snapshot") {
        let mut host = HeadlessHost::new(Showcase::new(), theme, w, h, 2.0, compact);
        let findings = host.audit();
        if !findings.is_empty() {
            eprintln!("probe findings: {findings:#?}");
            process::exit(1);
        }
        if let Err(err) = host.render_to_png(out) {
            eprintln!("failed to write snapshot: {err}");
            process::exit(1);
        }
        println!("wrote {out}");
        return;
    }

    let config = WindowConfig::desktop("rusty-gui library additions", w, h, theme);
    if let Err(err) = run_window(config, Showcase::new()) {
        eprintln!("{err}");
        process::exit(1);
    }
}
