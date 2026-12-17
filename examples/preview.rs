//! Interactive & headless theme/foundation preview.
//!
//! - Local macOS interactive window: `cargo run --example preview`
//! - Headless PNG snapshot (works on Linux dev server & macOS):
//!   `cargo run --example preview -- --snapshot .private/evidence/preview.png`

use std::env;
use std::process;

use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::{
    Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight, Insets, LayoutNode, Point,
    Rect, Size, Theme, ThemeMode, UiContext, Widget, WidgetId, WidgetRole, WindowConfig,
    run_window,
};

struct ThemeSwatchBoard {
    id: WidgetId,
    bounds: Rect,
}

impl ThemeSwatchBoard {
    fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
        }
    }
}

impl Widget for ThemeSwatchBoard {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, constraints: Constraints, _ctx: &UiContext<'_>) -> Size {
        constraints.constrain(Size::new(560.0, 260.0))
    }

    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        let pad = Insets::all(ctx.theme.spacing.s5);
        LayoutNode::new(self.id, "ThemeSwatchBoard", WidgetRole::Surface, bounds)
            .with_padding(pad)
            .with_content_bounds(bounds.inset(pad))
            .with_interactive(false)
            .with_contrast(ctx.theme.palette.text, ctx.theme.palette.surface, false)
    }

    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let card_r = CornerRadii::all(t.radii.xl);

        canvas.draw_elevation_shadow(self.bounds, card_r, 2, t.mode);
        canvas.fill_rounded_rect(self.bounds, card_r, p.surface);
        canvas.stroke_rounded_rect(self.bounds, card_r, 1.0, p.border);

        let inner = self.bounds.inset(Insets::all(t.spacing.s5));
        canvas.draw_text(
            "rusty-gui foundation",
            Point::new(inner.x, inner.y),
            t.type_scale.heading,
            FontWeight::SemiBold,
            p.text,
        );
        canvas.draw_text(
            "Pure Rust, zero dependencies, OKLCH 12-step theme tokens.",
            Point::new(inner.x, inner.y + 32.0),
            t.type_scale.copy,
            FontWeight::Regular,
            p.muted,
        );

        // Render the 12-step neutral & accent scales.
        let gap = t.spacing.s1_5;
        let swatch_w = ((inner.width - gap * 11.0) / 12.0).max(16.0);
        let swatch_h = 32.0;
        let row1_y = inner.y + 72.0;
        let row2_y = row1_y + swatch_h + t.spacing.s3;
        let swatch_r = CornerRadii::all(t.radii.sm);

        for i in 0..12 {
            let x = inner.x + (i as f32) * (swatch_w + gap);
            let nr = Rect::new(x, row1_y, swatch_w, swatch_h);
            canvas.fill_rounded_rect(nr, swatch_r, p.neutral_scale.step(i + 1));
            canvas.stroke_rounded_rect(nr, swatch_r, 1.0, p.border_subtle);

            let ar = Rect::new(x, row2_y, swatch_w, swatch_h);
            canvas.fill_rounded_rect(ar, swatch_r, p.accent_scale.step(i + 1));
            canvas.stroke_rounded_rect(ar, swatch_r, 1.0, p.border_subtle);
        }

        // Accent pill demonstrating contrast-verified accent_text on accent.
        let label = "Ready for widgets";
        let text_size = rusty_gui::font::measure_text(label, t.type_scale.copy, FontWeight::Medium);
        let pill_w = text_size.width + t.spacing.s4 * 2.0;
        let pill_h = t.control_heights.md;
        let pill_rect = Rect::new(inner.x, row2_y + swatch_h + t.spacing.s5, pill_w, pill_h);
        let pill_r = CornerRadii::all(t.radii.md);
        canvas.fill_rounded_rect(pill_rect, pill_r, p.accent);
        canvas.draw_text(
            label,
            Point::new(
                pill_rect.x + (pill_rect.width - text_size.width) * 0.5,
                pill_rect.y + (pill_rect.height - text_size.height) * 0.5,
            ),
            t.type_scale.copy,
            FontWeight::Medium,
            p.accent_text,
        );
    }

    fn handle_event(&mut self, _event: &Event, _ctx: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mode = if args.iter().any(|a| a == "--light") {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    let theme = match mode {
        ThemeMode::Dark => Theme::default_dark(),
        ThemeMode::Light => Theme::default_light(),
    };

    if let Some(pos) = args.iter().position(|a| a == "--snapshot") {
        let Some(out_path) = args.get(pos + 1) else {
            eprintln!("usage: preview --snapshot <output.png> [--light]");
            process::exit(2);
        };
        let mut host = HeadlessHost::new(ThemeSwatchBoard::new(), theme, 640, 320, 2.0, false);
        let findings = host.audit();
        if !findings.is_empty() {
            eprintln!("probe findings: {findings:#?}");
            process::exit(1);
        }
        if let Err(err) = host.render_to_png(out_path) {
            eprintln!("failed to write snapshot: {err}");
            process::exit(1);
        }
        println!("wrote {out_path}");
        return;
    }

    let config = WindowConfig::desktop("rusty-gui preview", 640, 320, theme);
    if let Err(err) = run_window(config, ThemeSwatchBoard::new()) {
        eprintln!("{err}");
        process::exit(1);
    }
}
