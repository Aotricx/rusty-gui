//! Realistic multi-panel desktop dashboard demonstrating how to compose KPI tiles,
//! live data visualizations, agent activity, and syntax-highlighted Markdown in pure Rust.
//!
//! Run live on your desktop:
//!   cargo run --release --example dashboard
//!
//! Or render audited 2x PNG snapshots headlessly:
//!   cargo run --example dashboard -- --snapshot .private/evidence/dashboard-dark.png
//!   cargo run --example dashboard -- --snapshot .private/evidence/dashboard-light.png --light

use std::env;

use rusty_gui::font;
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;

pub(crate) struct DashboardApp {
    id: WidgetId,
    bounds: Rect,
    pub(crate) theme: Theme,
    toggle_mode: Button,
    status_pill: StatusPill,
    pub(crate) kpi_throughput: StatTile,
    pub(crate) kpi_latency: StatTile,
    kpi_uptime: StatTile,
    pub(crate) sparkline: Sparkline,
    pub(crate) meter_cpu: Meter,
    pub(crate) meter_mem: Meter,
    pub(crate) ring: RingGauge,
    pub(crate) agent_card: AgentCard,
    rail: ActivityRail,
    pub(crate) notes: MarkdownView,
    focused_child: Option<WidgetId>,
    header_rect: Rect,
    left_card: Rect,
    right_card: Rect,
}

impl DashboardApp {
    pub(crate) fn new(theme: Theme) -> Self {
        let mode_label = if theme.mode == ThemeMode::Dark {
            "Light mode"
        } else {
            "Dark mode"
        };
        let markdown = "## Build Summary\n\n\
            All **399 tests** passed with zero third-party crates.\n\n\
            ```rust\n\
            use rusty_gui::prelude::*;\n\
            let theme = Theme::default_dark();\n\
            ```\n\n\
            - [x] Zero-dependency check\n\
            - [x] WCAG 2.2 AA contrast audit\n\
            - [ ] Publish v0.1.0 release";

        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            theme,
            toggle_mode: Button::new(mode_label).with_variant(ButtonVariant::Secondary),
            status_pill: StatusPill::new(ActivityState::Working),
            kpi_throughput: StatTile::new("Requests / sec", "14.8k").with_delta(12.4),
            kpi_latency: StatTile::new("P95 Latency", "18 ms").with_delta(-4.1),
            kpi_uptime: StatTile::new("Availability", "99.98%").with_caption("30 days"),
            sparkline: Sparkline::new(vec![
                Some(32.0),
                Some(38.0),
                Some(35.0),
                Some(44.0),
                Some(49.0),
                Some(47.0),
                Some(56.0),
                Some(61.0),
                Some(59.0),
                Some(68.0),
                Some(74.0),
                Some(79.0),
            ])
            .with_goal(60.0),
            meter_cpu: Meter::new(0.58)
                .with_label("CPU utilization")
                .with_value("58%"),
            meter_mem: Meter::new(0.42)
                .with_label("Memory budget")
                .with_value("42%"),
            ring: RingGauge::new(0.86).with_readout("86%"),
            agent_card: AgentCard::new("Release verifier", ActivityState::Working)
                .with_activity("Auditing snapshots & probe trees")
                .with_elapsed("42s"),
            rail: ActivityRail::new(vec![
                ActivityStep::new(1, "Run", "clippy -D warnings", ActivityState::Done),
                ActivityStep::new(2, "Execute", "399 unit & GPU tests", ActivityState::Done),
                ActivityStep::new(
                    3,
                    "Inspect",
                    "2x dark & light renders",
                    ActivityState::Working,
                ),
            ])
            .with_footer("42s", 3240, "$0.04"),
            notes: MarkdownView::new(markdown),
            focused_child: None,
            header_rect: Rect::ZERO,
            left_card: Rect::ZERO,
            right_card: Rect::ZERO,
        }
    }

    fn child_ctx<'a>(&'a self, host: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            theme: &self.theme,
            focused: self.focused_child,
            ..*host
        }
    }

    fn toggle_theme(&mut self) {
        let next = if self.theme.mode == ThemeMode::Dark {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        self.theme = if next == ThemeMode::Dark {
            Theme::default_dark()
        } else {
            Theme::default_light()
        };
        self.toggle_mode = Button::new(if next == ThemeMode::Dark {
            "Light mode"
        } else {
            "Dark mode"
        })
        .with_variant(ButtonVariant::Secondary);
    }
}

impl Widget for DashboardApp {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, constraints: Constraints, _ctx: &UiContext<'_>) -> Size {
        constraints.constrain(Size::new(1040.0, 680.0))
    }

    fn layout(&mut self, bounds: Rect, host: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        let ctx = UiContext {
            theme: &self.theme,
            focused: self.focused_child,
            ..*host
        };
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let mut children = Vec::new();

        // Top bar.
        let toggle_sz = self
            .toggle_mode
            .measure(Constraints::loose(bounds.size()), &ctx);
        let pill_sz = self
            .status_pill
            .measure(Constraints::loose(bounds.size()), &ctx);
        let header_h = font::line_height(t.type_scale.display).max(toggle_sz.height);
        self.header_rect = Rect::new(bounds.x, bounds.y, bounds.width, header_h);
        let toggle_rect = Rect::new(
            bounds.right() - toggle_sz.width,
            bounds.y + (header_h - toggle_sz.height) * 0.5,
            toggle_sz.width,
            toggle_sz.height,
        );
        let pill_rect = Rect::new(
            toggle_rect.x - s.s3 - pill_sz.width,
            bounds.y + (header_h - pill_sz.height) * 0.5,
            pill_sz.width,
            pill_sz.height,
        );
        children.push(
            LayoutNode::new(
                self.id,
                "DashboardTitle",
                WidgetRole::Text,
                Rect::new(
                    bounds.x,
                    bounds.y,
                    (pill_rect.x - s.s3 - bounds.x).max(0.0),
                    header_h,
                ),
            )
            .with_contrast(p.text, p.bg, false),
        );
        children.push(self.status_pill.layout(pill_rect, &ctx));
        children.push(self.toggle_mode.layout(toggle_rect, &ctx));

        let mut y = bounds.y + header_h + s.s5;

        // KPI row (3 equal StatTiles).
        let kpi_h = 84.0_f32.max(ctx.control_height() * 2.0);
        let kpi_w = (bounds.width - s.s4 * 2.0) / 3.0;
        let kpi_rects = [
            Rect::new(bounds.x, y, kpi_w, kpi_h),
            Rect::new(bounds.x + kpi_w + s.s4, y, kpi_w, kpi_h),
            Rect::new(bounds.x + (kpi_w + s.s4) * 2.0, y, kpi_w, kpi_h),
        ];
        children.push(self.kpi_throughput.layout(kpi_rects[0], &ctx));
        children.push(self.kpi_latency.layout(kpi_rects[1], &ctx));
        children.push(self.kpi_uptime.layout(kpi_rects[2], &ctx));
        y += kpi_h + s.s4;

        // Two-column main body.
        let body_h = (bounds.bottom() - y).max(200.0);
        let left_w = (bounds.width - s.s4) * 0.52;
        let right_w = bounds.width - s.s4 - left_w;
        self.left_card = Rect::new(bounds.x, y, left_w, body_h);
        self.right_card = Rect::new(bounds.x + left_w + s.s4, y, right_w, body_h);

        // Left column: Sparkline + Meters + Ring + AgentCard.
        let li = self.left_card.inset(Insets::all(s.s4));
        let mut ly = li.y;
        let spark_h = 104.0;
        children.push(
            self.sparkline
                .layout(Rect::new(li.x, ly, li.width, spark_h), &ctx),
        );
        ly += spark_h + s.s4;

        let ring_d = 88.0;
        let meters_w = (li.width - ring_d - s.s4).max(120.0);
        let m1_h = self
            .meter_cpu
            .measure(Constraints::loose(Size::new(meters_w, 60.0)), &ctx)
            .height;
        children.push(
            self.meter_cpu
                .layout(Rect::new(li.x, ly, meters_w, m1_h), &ctx),
        );
        let m2_h = self
            .meter_mem
            .measure(Constraints::loose(Size::new(meters_w, 60.0)), &ctx)
            .height;
        children.push(
            self.meter_mem
                .layout(Rect::new(li.x, ly + m1_h + s.s3, meters_w, m2_h), &ctx),
        );
        children.push(
            self.ring
                .layout(Rect::new(li.right() - ring_d, ly, ring_d, ring_d), &ctx),
        );
        ly += ring_d.max(m1_h + s.s3 + m2_h) + s.s4;

        let agent_h = self
            .agent_card
            .measure(Constraints::loose(Size::new(li.width, 120.0)), &ctx)
            .height
            .min((li.bottom() - ly).max(ctx.control_height()));
        children.push(
            self.agent_card
                .layout(Rect::new(li.x, ly, li.width, agent_h), &ctx),
        );

        // Right column: ActivityRail + MarkdownView.
        let ri = self.right_card.inset(Insets::all(s.s4));
        let rail_h = 152.0_f32.min(ri.height * 0.42);
        children.push(
            self.rail
                .layout(Rect::new(ri.x, ri.y, ri.width, rail_h), &ctx),
        );
        let notes_y = ri.y + rail_h + s.s4;
        let notes_h = (ri.bottom() - notes_y).max(120.0);
        children.push(
            self.notes
                .layout(Rect::new(ri.x, notes_y, ri.width, notes_h), &ctx),
        );

        LayoutNode::new(self.id, "Dashboard", WidgetRole::Container, bounds).with_children(children)
    }

    fn paint(&self, canvas: &mut Canvas<'_>, host: &UiContext<'_>) {
        let ctx = self.child_ctx(host);
        let t = ctx.theme;
        let p = &t.palette;
        let card_radii = CornerRadii::all(t.radii.xl);

        canvas.fill_rect(self.bounds.inflate(t.spacing.s8 * 2.0), p.bg);

        let title_h = font::line_height(t.type_scale.display);
        canvas.draw_text(
            "System Monitor",
            Point::new(
                self.header_rect.x,
                self.header_rect.center().y - title_h * 0.5,
            ),
            t.type_scale.display,
            FontWeight::SemiBold,
            p.text,
        );
        self.status_pill.paint(canvas, &ctx);
        self.toggle_mode.paint(canvas, &ctx);

        self.kpi_throughput.paint(canvas, &ctx);
        self.kpi_latency.paint(canvas, &ctx);
        self.kpi_uptime.paint(canvas, &ctx);

        for card in [self.left_card, self.right_card] {
            canvas.draw_elevation_shadow(card, card_radii, 1, t.mode);
            canvas.fill_rounded_rect(card, card_radii, p.surface);
            canvas.stroke_rounded_rect(card, card_radii, 1.0, p.border);
        }

        self.sparkline.paint(canvas, &ctx);
        self.meter_cpu.paint(canvas, &ctx);
        self.meter_mem.paint(canvas, &ctx);
        self.ring.paint(canvas, &ctx);
        self.agent_card.paint(canvas, &ctx);
        self.rail.paint(canvas, &ctx);
        self.notes.paint(canvas, &ctx);
    }

    fn handle_event(&mut self, event: &Event, host: &UiContext<'_>) -> EventResponse {
        let ctx = UiContext {
            theme: &self.theme,
            focused: self.focused_child,
            ..*host
        };
        let mut combined = EventResponse::IGNORED;
        let mut next_focus = self.focused_child;

        for (id, resp) in [
            (
                self.toggle_mode.id(),
                self.toggle_mode.handle_event(event, &ctx),
            ),
            (
                self.sparkline.id(),
                self.sparkline.handle_event(event, &ctx),
            ),
            (
                self.agent_card.id(),
                self.agent_card.handle_event(event, &ctx),
            ),
            (self.rail.id(), self.rail.handle_event(event, &ctx)),
            (self.notes.id(), self.notes.handle_event(event, &ctx)),
        ] {
            if resp.request_focus {
                next_focus = Some(id);
            } else if resp.release_focus && next_focus == Some(id) {
                next_focus = None;
            }
            combined = combined.merge(resp);
        }

        if matches!(event, Event::PointerDown { .. }) && !combined.handled {
            next_focus = None;
            combined.needs_repaint = true;
        }
        self.focused_child = next_focus;

        if self.toggle_mode.was_clicked() {
            self.toggle_theme();
            combined.needs_repaint = true;
        }

        EventResponse {
            request_focus: self.focused_child.is_some(),
            release_focus: false,
            ..combined
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mode = if args.iter().any(|a| a == "--light") {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    let theme = if mode == ThemeMode::Dark {
        Theme::default_dark()
    } else {
        Theme::default_light()
    };

    if let Some(pos) = args.iter().position(|a| a == "--snapshot") {
        let out = args
            .get(pos + 1)
            .map(String::as_str)
            .unwrap_or(".private/evidence/dashboard.png");
        let mut host = HeadlessHost::new(
            DashboardApp::new(theme.clone()),
            theme,
            1120,
            720,
            2.0,
            false,
        );
        let findings = host.audit();
        assert!(findings.is_empty(), "probe audit failed: {findings:#?}");
        if let Err(err) = host.render_to_png(out) {
            eprintln!("Failed to save dashboard snapshot: {err}");
            std::process::exit(1);
        }
        println!("Saved audited 2x snapshot to {out}");
        return;
    }

    let config = WindowConfig::desktop("System Monitor — rusty-gui", 1120, 720, theme.clone());
    if let Err(err) = run_window(config, DashboardApp::new(theme)) {
        eprintln!("{err}");
    }
}
