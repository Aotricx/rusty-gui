//! Minimal, beginner-friendly starter app for `rusty-gui`.
//!
//! Run live on your desktop:
//!   cargo run --release --example hello
//!
//! Or render audited 2x PNG snapshots headlessly (works on any OS):
//!   cargo run --example hello -- --snapshot .private/evidence/hello-dark.png
//!   cargo run --example hello -- --snapshot .private/evidence/hello-light.png --light

use std::env;

use rusty_gui::font;
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;

/// A calm greeting card demonstrating layout, theme tokens, keyboard Tab navigation,
/// blinking-caret text input, and live theme switching.
pub(crate) struct HelloApp {
    id: WidgetId,
    bounds: Rect,
    theme: Theme,
    name: TextBox,
    greet: Button,
    toggle_mode: Button,
    pub(crate) badge: Badge,
    pub(crate) greeting: String,
    focused_child: Option<WidgetId>,
    card_rect: Rect,
    title_rect: Rect,
    subtitle_rect: Rect,
    status_rect: Rect,
}

impl HelloApp {
    pub(crate) fn new(theme: Theme) -> Self {
        let mode_label = if theme.mode == ThemeMode::Dark {
            "Light mode"
        } else {
            "Dark mode"
        };
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            theme,
            name: TextBox::new()
                .with_label("Your name")
                .with_placeholder("Ada Lovelace"),
            greet: Button::new("Say hello").with_variant(ButtonVariant::Primary),
            toggle_mode: Button::new(mode_label).with_variant(ButtonVariant::Secondary),
            badge: Badge::new("Zero deps").with_tone(Tone::Accent),
            greeting: "Type your name and press Say hello (or Enter).".to_string(),
            focused_child: None,
            card_rect: Rect::ZERO,
            title_rect: Rect::ZERO,
            subtitle_rect: Rect::ZERO,
            status_rect: Rect::ZERO,
        }
    }

    fn child_ctx<'a>(&'a self, host: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            theme: &self.theme,
            focused: self.focused_child,
            ..*host
        }
    }

    fn apply_greeting(&mut self) {
        let trimmed = self.name.value().trim();
        if trimmed.is_empty() {
            self.greeting = "Hello, world! Welcome to pure-Rust rusty-gui.".to_string();
        } else {
            self.greeting = format!("Hello, {trimmed}! Built with zero dependencies.");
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

    fn focus_stops(&self) -> [WidgetId; 3] {
        [self.name.id(), self.greet.id(), self.toggle_mode.id()]
    }
}

impl Widget for HelloApp {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, constraints: Constraints, _ctx: &UiContext<'_>) -> Size {
        constraints.constrain(Size::new(520.0, 260.0))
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
        let ctrl_h = ctx.control_height();

        // Center a calm card inside the viewport.
        let card_w = bounds.width.min(520.0);
        let card_h = (s.s6 * 2.0
            + font::line_height(t.type_scale.heading)
            + s.s1
            + font::line_height(t.type_scale.copy)
            + s.s5
            + ctrl_h
            + s.s4
            + font::line_height(t.type_scale.copy))
        .min(bounds.height);
        self.card_rect = Rect::new(
            bounds.center().x - card_w * 0.5,
            bounds.center().y - card_h * 0.5,
            card_w,
            card_h,
        );

        let inner = self.card_rect.inset(Insets::all(s.s6));
        let mut y = inner.y;

        // Top row: heading + right-aligned theme toggle & badge.
        let toggle_sz = self
            .toggle_mode
            .measure(Constraints::loose(inner.size()), &ctx);
        let badge_sz = self.badge.measure(Constraints::loose(inner.size()), &ctx);
        let heading_h = font::line_height(t.type_scale.heading).max(toggle_sz.height);
        let toggle_rect = Rect::new(
            inner.right() - toggle_sz.width,
            y + (heading_h - toggle_sz.height) * 0.5,
            toggle_sz.width,
            toggle_sz.height,
        );
        let badge_rect = Rect::new(
            toggle_rect.x - s.s2 - badge_sz.width,
            y + (heading_h - badge_sz.height) * 0.5,
            badge_sz.width,
            badge_sz.height,
        );
        self.title_rect = Rect::new(
            inner.x,
            y,
            (badge_rect.x - s.s2 - inner.x).max(0.0),
            heading_h,
        );
        y += heading_h + s.s1;

        self.subtitle_rect = Rect::new(
            inner.x,
            y,
            inner.width,
            font::line_height(t.type_scale.copy),
        );
        y += self.subtitle_rect.height + s.s5;

        // Input row: TextBox + primary action button.
        let greet_sz = self.greet.measure(Constraints::loose(inner.size()), &ctx);
        let input_w = (inner.width - greet_sz.width - s.s3).max(80.0);
        let input_rect = Rect::new(inner.x, y, input_w, ctrl_h);
        let greet_rect = Rect::new(input_rect.right() + s.s3, y, greet_sz.width, ctrl_h);
        y += ctrl_h + s.s4;

        self.status_rect = Rect::new(
            inner.x,
            y,
            inner.width,
            font::line_height(t.type_scale.copy),
        );

        let children = vec![
            LayoutNode::new(self.id, "Heading", WidgetRole::Text, self.title_rect)
                .with_contrast(p.text, p.surface, false),
            LayoutNode::new(self.id, "Subtitle", WidgetRole::Text, self.subtitle_rect)
                .with_contrast(p.muted, p.surface, false),
            self.badge.layout(badge_rect, &ctx),
            self.toggle_mode.layout(toggle_rect, &ctx),
            self.name.layout(input_rect, &ctx),
            self.greet.layout(greet_rect, &ctx),
            LayoutNode::new(self.id, "Status", WidgetRole::Text, self.status_rect)
                .with_contrast(p.muted, p.surface, false),
        ];

        LayoutNode::new(self.id, "HelloCard", WidgetRole::Surface, self.card_rect)
            .with_padding(Insets::all(s.s6))
            .with_children(children)
    }

    fn paint(&self, canvas: &mut Canvas<'_>, host: &UiContext<'_>) {
        let ctx = self.child_ctx(host);
        let t = ctx.theme;
        let p = &t.palette;
        let card_radii = CornerRadii::all(t.radii.xl);

        // Fill window backdrop using our active theme (supports live Dark/Light switching).
        canvas.fill_rect(self.bounds.inflate(t.spacing.s8 * 2.0), p.bg);

        // Elevated rounded card surface.
        canvas.draw_elevation_shadow(self.card_rect, card_radii, 1, t.mode);
        canvas.fill_rounded_rect(self.card_rect, card_radii, p.surface);
        canvas.stroke_rounded_rect(self.card_rect, card_radii, 1.0, p.border);

        let title_h = font::line_height(t.type_scale.heading);
        canvas.draw_text(
            "Hello, rusty-gui",
            Point::new(
                self.title_rect.x,
                self.title_rect.center().y - title_h * 0.5,
            ),
            t.type_scale.heading,
            FontWeight::SemiBold,
            p.text,
        );
        canvas.draw_text(
            "Pure Rust. Zero third-party dependencies. Built for humans & AI.",
            Point::new(self.subtitle_rect.x, self.subtitle_rect.y),
            t.type_scale.copy,
            FontWeight::Regular,
            p.muted,
        );

        self.badge.paint(canvas, &ctx);
        self.toggle_mode.paint(canvas, &ctx);
        self.name.paint(canvas, &ctx);
        self.greet.paint(canvas, &ctx);

        canvas.draw_text(
            &self.greeting,
            Point::new(self.status_rect.x, self.status_rect.y),
            t.type_scale.copy,
            FontWeight::Medium,
            p.accent_ink,
        );
    }

    fn ime_cursor_rect(&self, host: &UiContext<'_>) -> Option<Rect> {
        self.name.ime_cursor_rect(&self.child_ctx(host))
    }

    fn handle_event(&mut self, event: &Event, host: &UiContext<'_>) -> EventResponse {
        // Tab cycles focus cleanly across interactive controls.
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = event
        {
            let stops = self.focus_stops();
            let current = self
                .focused_child
                .and_then(|id| stops.iter().position(|&s| s == id));
            let next = if modifiers.shift {
                match current {
                    Some(0) | None => stops.len() - 1,
                    Some(i) => i - 1,
                }
            } else {
                match current {
                    Some(i) => (i + 1) % stops.len(),
                    None => 0,
                }
            };
            self.focused_child = Some(stops[next]);
            let gained_ctx = UiContext {
                theme: &self.theme,
                focused: self.focused_child,
                ..*host
            };
            let gained = if stops[next] == self.name.id() {
                self.name.handle_event(&Event::FocusGained, &gained_ctx)
            } else {
                EventResponse::IGNORED
            };
            return EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT.merge(gained)
            };
        }

        // Pressing Enter inside the TextBox triggers the primary greeting action.
        if matches!(
            event,
            Event::KeyDown {
                key: Key::Enter,
                ..
            }
        ) && self.focused_child == Some(self.name.id())
        {
            self.apply_greeting();
            return EventResponse::HANDLED_REPAINT;
        }

        let ctx = UiContext {
            theme: &self.theme,
            focused: self.focused_child,
            ..*host
        };
        let mut combined = EventResponse::IGNORED;
        let mut next_focus = self.focused_child;

        for (id, resp) in [
            (self.name.id(), self.name.handle_event(event, &ctx)),
            (self.greet.id(), self.greet.handle_event(event, &ctx)),
            (
                self.toggle_mode.id(),
                self.toggle_mode.handle_event(event, &ctx),
            ),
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

        if self.greet.was_clicked() {
            self.apply_greeting();
            combined.needs_repaint = true;
        }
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
            .unwrap_or(".private/evidence/hello.png");
        let mut host = HeadlessHost::new(HelloApp::new(theme.clone()), theme, 600, 320, 2.0, false);
        let findings = host.audit();
        assert!(findings.is_empty(), "probe audit failed: {findings:#?}");
        if let Err(err) = host.render_to_png(out) {
            eprintln!("Failed to save hello snapshot: {err}");
            std::process::exit(1);
        }
        println!("Saved audited 2x snapshot to {out}");
        return;
    }

    let config = WindowConfig::desktop("Hello — rusty-gui", 600, 320, theme.clone());
    if let Err(err) = run_window(config, HelloApp::new(theme)) {
        eprintln!("{err}");
    }
}
