//! Interactive & headless `TextBox` widget showcase.
//!
//! - Local macOS interactive window:
//!   `./scripts/dev.sh preview textbox`
//! - Headless 2x PNG snapshot (works on Linux build host & macOS):
//!   `./scripts/dev.sh snapshot textbox -- --snapshot .private/evidence/textbox-dark.png`
//!   `./scripts/dev.sh snapshot textbox -- --snapshot .private/evidence/textbox-light.png --light`

use std::env;
use std::process;

use rusty_gui::font::{self, FontWeight};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::{
    Canvas, Constraints, CornerRadii, Event, EventResponse, Insets, Key, LayoutNode, MouseButton,
    Point, Rect, Size, TextBox, Theme, ThemeMode, UiContext, Widget, WidgetId, WidgetRole,
    WindowConfig, run_window,
};

struct FieldRow {
    label_id: WidgetId,
    label: &'static str,
    helper_id: Option<WidgetId>,
    helper: Option<&'static str>,
    textbox: TextBox,
    label_rect: Rect,
    helper_rect: Option<Rect>,
}

impl FieldRow {
    fn new(label: &'static str, helper: Option<&'static str>, textbox: TextBox) -> Self {
        Self {
            label_id: WidgetId::next(),
            label,
            helper_id: helper.map(|_| WidgetId::next()),
            helper,
            textbox,
            label_rect: Rect::ZERO,
            helper_rect: None,
        }
    }
}

struct TextBoxShowcase {
    id: WidgetId,
    title_id: WidgetId,
    subtitle_id: WidgetId,
    bounds: Rect,
    title_rect: Rect,
    subtitle_rect: Rect,
    fields: Vec<FieldRow>,
    focused_child: Option<WidgetId>,
}

impl TextBoxShowcase {
    fn new() -> Self {
        let mut name_box = TextBox::new()
            .with_label("full_name")
            .with_value("Ada Lovelace")
            .with_placeholder("Enter your full name");
        name_box.select_all();
        let initial_focus = name_box.id();

        let email_box = TextBox::new()
            .with_label("email")
            .with_placeholder("ada@example.com");

        let mut url_box = TextBox::new()
            .with_label("workspace_url")
            .with_value(
                "https://workspace.example.com/organizations/acme/projects/rusty-gui/design-system/tokens/v1",
            )
            .with_placeholder("https://example.com");
        url_box.set_caret(0);

        let api_key_box = TextBox::new()
            .with_label("api_key")
            .with_value("invalid-token")
            .with_error(true);

        let org_box = TextBox::new()
            .with_label("organization")
            .with_value("Acme")
            .with_disabled(true);

        Self {
            id: WidgetId::next(),
            title_id: WidgetId::next(),
            subtitle_id: WidgetId::next(),
            bounds: Rect::ZERO,
            title_rect: Rect::ZERO,
            subtitle_rect: Rect::ZERO,
            fields: vec![
                FieldRow::new("Full name", None, name_box),
                FieldRow::new("Email address", None, email_box),
                FieldRow::new("Workspace URL (clipped long value)", None, url_box),
                FieldRow::new(
                    "API key",
                    Some("Key must start with rg_live_ followed by 24 characters."),
                    api_key_box,
                ),
                FieldRow::new("Organization (disabled)", None, org_box),
            ],
            focused_child: Some(initial_focus),
        }
    }

    fn child_context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: self.focused_child,
            ..*ctx
        }
    }

    fn cycle_focus(&mut self, reverse: bool) {
        let enabled_ids: Vec<WidgetId> = self
            .fields
            .iter()
            .filter(|f| !f.textbox.is_disabled())
            .map(|f| f.textbox.id())
            .collect();
        if enabled_ids.is_empty() {
            self.focused_child = None;
            return;
        }
        let next = match self
            .focused_child
            .and_then(|cur| enabled_ids.iter().position(|&id| id == cur))
        {
            Some(idx) if reverse => {
                if idx == 0 {
                    enabled_ids[enabled_ids.len() - 1]
                } else {
                    enabled_ids[idx - 1]
                }
            }
            Some(idx) => enabled_ids[(idx + 1) % enabled_ids.len()],
            None => enabled_ids[0],
        };
        self.focused_child = Some(next);
    }
}

impl Widget for TextBoxShowcase {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, constraints: Constraints, _ctx: &UiContext<'_>) -> Size {
        constraints.constrain(Size::new(552.0, 496.0))
    }

    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        let t = ctx.theme;
        let s = &t.spacing;
        let p = &t.palette;
        let pad = Insets::all(s.s5);
        let inner = bounds.inset(pad);
        let child_ctx = self.child_context(ctx);

        let title = "TextBox";
        let subtitle = "Drag to select text. Try copying, pasting and undoing your edits.";
        let title_size = font::measure_text(title, t.type_scale.heading, FontWeight::SemiBold);
        let sub_size = font::measure_text(subtitle, t.type_scale.copy, FontWeight::Regular);

        let mut y = inner.y;
        self.title_rect = Rect::new(inner.x, y, inner.width, title_size.height);
        y += title_size.height + s.s1;
        self.subtitle_rect = Rect::new(inner.x, y, inner.width, sub_size.height);
        y += sub_size.height + s.s5;

        let mut children = vec![
            LayoutNode::new(self.title_id, "Heading", WidgetRole::Text, self.title_rect)
                .with_interactive(false)
                .with_contrast(p.text, p.surface, false),
            LayoutNode::new(
                self.subtitle_id,
                "Subtitle",
                WidgetRole::Text,
                self.subtitle_rect,
            )
            .with_interactive(false)
            .with_contrast(p.muted, p.surface, false),
        ];

        let label_h = font::line_height(t.type_scale.label);
        let box_constraints = Constraints::loose(Size::new(inner.width, inner.height));

        for (idx, field) in self.fields.iter_mut().enumerate() {
            if idx > 0 {
                y += s.s4;
            }
            field.label_rect = Rect::new(inner.x, y, inner.width, label_h);
            children.push(
                LayoutNode::new(
                    field.label_id,
                    format!("Label({})", field.label),
                    WidgetRole::Text,
                    field.label_rect,
                )
                .with_interactive(false)
                .with_contrast(p.text, p.surface, false),
            );
            y += label_h + s.s2;

            let measured = field.textbox.measure(box_constraints, &child_ctx);
            let field_rect = Rect::new(inner.x, y, inner.width, measured.height);
            children.push(field.textbox.layout(field_rect, &child_ctx));
            y += measured.height;

            if let (Some(helper_id), Some(helper_text)) = (field.helper_id, field.helper) {
                y += s.s1_5;
                let h_rect = Rect::new(inner.x, y, inner.width, label_h);
                field.helper_rect = Some(h_rect);
                children.push(
                    LayoutNode::new(
                        helper_id,
                        format!("Helper({helper_text})"),
                        WidgetRole::Text,
                        h_rect,
                    )
                    .with_interactive(false)
                    .with_contrast(p.muted, p.surface, false),
                );
                y += label_h;
            }
        }

        LayoutNode::new(self.id, "TextBoxShowcase", WidgetRole::Surface, bounds)
            .with_padding(pad)
            .with_interactive(false)
            .with_contrast(p.text, p.surface, false)
            .with_children(children)
    }

    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let card_r = CornerRadii::all(t.radii.xl);

        canvas.draw_elevation_shadow(self.bounds, card_r, 2, t.mode);
        canvas.fill_rounded_rect(self.bounds, card_r, p.surface);
        canvas.stroke_rounded_rect(self.bounds, card_r, 1.0, p.border);

        canvas.draw_text(
            "TextBox",
            Point::new(self.title_rect.x, self.title_rect.y),
            t.type_scale.heading,
            FontWeight::SemiBold,
            p.text,
        );
        canvas.draw_text(
            "Drag to select text. Try copying, pasting and undoing your edits.",
            Point::new(self.subtitle_rect.x, self.subtitle_rect.y),
            t.type_scale.copy,
            FontWeight::Regular,
            p.muted,
        );

        let child_ctx = self.child_context(ctx);
        for field in &self.fields {
            let label_color = if field.textbox.is_disabled() {
                p.muted
            } else {
                p.text
            };
            canvas.draw_text(
                field.label,
                Point::new(field.label_rect.x, field.label_rect.y),
                t.type_scale.label,
                FontWeight::Medium,
                label_color,
            );
            field.textbox.paint(canvas, &child_ctx);
            if let (Some(helper), Some(h_rect)) = (field.helper, field.helper_rect) {
                canvas.draw_text(
                    helper,
                    Point::new(h_rect.x, h_rect.y),
                    t.type_scale.label,
                    FontWeight::Regular,
                    p.muted,
                );
            }
        }
    }

    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.fields
            .iter()
            .find_map(|field| field.textbox.ime_cursor_rect(&self.child_context(ctx)))
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = event
        {
            let child_ctx = self.child_context(ctx);
            for field in &mut self.fields {
                if child_ctx.is_focused(field.textbox.id()) {
                    field.textbox.handle_event(&Event::FocusLost, &child_ctx);
                }
            }
            self.cycle_focus(modifiers.shift);
            return EventResponse::HANDLED_REPAINT;
        }

        let child_ctx = self.child_context(ctx);
        let mut combined = EventResponse::IGNORED;
        let mut new_focus: Option<WidgetId> = None;
        let mut any_released = false;

        for field in &mut self.fields {
            let resp = field.textbox.handle_event(event, &child_ctx);
            if resp.request_focus {
                new_focus = Some(field.textbox.id());
            }
            if resp.release_focus {
                any_released = true;
            }
            combined = combined.merge(resp);
        }

        if let Some(target) = new_focus {
            self.focused_child = Some(target);
            combined.needs_repaint = true;
        } else if (any_released
            || matches!(
                event,
                Event::PointerDown {
                    button: MouseButton::Left,
                    ..
                }
            ))
            && self.focused_child.is_some()
        {
            self.focused_child = None;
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
    let theme = match mode {
        ThemeMode::Dark => Theme::default_dark(),
        ThemeMode::Light => Theme::default_light(),
    };

    if let Some(pos) = args.iter().position(|a| a == "--snapshot") {
        let Some(out_path) = args.get(pos + 1) else {
            eprintln!("usage: textbox --snapshot <output.png> [--light]");
            process::exit(2);
        };
        let mut host = HeadlessHost::new(TextBoxShowcase::new(), theme, 600, 544, 2.0, false);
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

    let config = WindowConfig::desktop("rusty-gui TextBox", 600, 544, theme);
    if let Err(err) = run_window(config, TextBoxShowcase::new()) {
        eprintln!("{err}");
        process::exit(1);
    }
}
