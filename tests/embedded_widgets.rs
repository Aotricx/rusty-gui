//! Frameless `TextEditor`, `set_placeholder`, `RichText` font size and scale,
//! `CodeBlock::height`, and the new icons; four-mode probe audits.

use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::widgets::draw_icon;

const NEW: [IconName; 38] = [
    IconName::Link,
    IconName::Book,
    IconName::Diagram,
    IconName::Branch,
    IconName::Star,
    IconName::Reply,
    IconName::Code,
    IconName::Maximize,
    IconName::Minimize,
    IconName::CheckCircle,
    IconName::CrossCircle,
    IconName::Clock,
    IconName::Circle,
    IconName::ExternalLink,
    IconName::Columns,
    IconName::Archive,
    IconName::Home,
    IconName::Mail,
    IconName::Inbox,
    IconName::Send,
    IconName::Attachment,
    IconName::Bell,
    IconName::BellOff,
    IconName::Pin,
    IconName::Flag,
    IconName::Person,
    IconName::People,
    IconName::Smile,
    IconName::Note,
    IconName::Grid,
    IconName::Download,
    IconName::Eye,
    IconName::EyeOff,
    IconName::Lock,
    IconName::Undo,
    IconName::Redo,
    IconName::ReplyAll,
    IconName::Forward,
];

fn ctx(theme: &Theme, compact: bool) -> UiContext<'_> {
    UiContext {
        theme,
        focused: None,
        scale_factor: 2.0,
        compact,
        focus_visible: false,
    }
}

fn click(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

#[test]
fn every_new_icon_draws_distinct_ink_inside_its_box() {
    let mut seen: Vec<Vec<u8>> = Vec::new();
    for name in NEW {
        let mut p = Pixmap::new(48, 48, 2.0);
        draw_icon(
            &mut p.canvas(),
            Rect::new(12.0, 12.0, 24.0, 24.0),
            name,
            1.5,
            Color::rgb(255, 255, 255),
        );
        let inked: Vec<(u32, u32)> = (0..p.height)
            .flat_map(|y| (0..p.width).map(move |x| (x, y)))
            .filter(|&(x, y)| p.pixel(x, y).a > 0)
            .collect();
        assert!(inked.len() > 40, "{name:?} should draw");
        // Everything stays inside the 24px box (plus stroke antialiasing).
        assert!(
            inked
                .iter()
                .all(|&(x, y)| (22..74).contains(&x) && (22..74).contains(&y)),
            "{name:?}"
        );
        assert!(!seen.contains(&p.data), "{name:?} duplicates another icon");
        seen.push(p.data);
    }
}

#[test]
fn work_icons_have_accessible_names_and_balanced_ink() {
    let theme = Theme::default_light();
    for (name, label) in [
        (IconName::ExternalLink, "ExternalLink"),
        (IconName::Columns, "Columns"),
        (IconName::Archive, "Archive"),
    ] {
        let mut icon = Icon::new(name);
        let node = icon.layout(Rect::new(0.0, 0.0, 24.0, 24.0), &ctx(&theme, false));
        assert_eq!(node.label, label);
        // Ink spans most of the 24 grid in both axes (not clipped, not tiny).
        let mut p = Pixmap::new(48, 48, 2.0);
        draw_icon(
            &mut p.canvas(),
            Rect::new(12.0, 12.0, 24.0, 24.0),
            name,
            1.5,
            Color::rgb(0, 0, 0),
        );
        let xs: Vec<u32> = (0..96)
            .filter(|&x| (0..96).any(|y| p.pixel(x, y).a > 0))
            .collect();
        let ys: Vec<u32> = (0..96)
            .filter(|&y| (0..96).any(|x| p.pixel(x, y).a > 0))
            .collect();
        assert!(
            xs.last().unwrap_or(&0) - xs.first().unwrap_or(&0) >= 30,
            "{label} width"
        );
        assert!(
            ys.last().unwrap_or(&0) - ys.first().unwrap_or(&0) >= 30,
            "{label} height"
        );
    }
}

#[test]
fn icons_pass_four_mode_probes() {
    struct Grid(Vec<Icon>);
    impl Widget for Grid {
        fn id(&self) -> WidgetId {
            WidgetId::from_raw(9_000)
        }
        fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
            c.constrain(Size::new(400.0, 200.0))
        }
        fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
            let kids = self
                .0
                .iter_mut()
                .enumerate()
                .map(|(i, icon)| {
                    let at = Rect::new(r.x + i as f32 * 32.0, r.y, 24.0, 24.0);
                    icon.layout(at, ctx)
                })
                .collect();
            LayoutNode::new(self.id(), "Grid", WidgetRole::Container, r).with_children(kids)
        }
        fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
            for i in &self.0 {
                i.paint(c, ctx);
            }
        }
        fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
            EventResponse::IGNORED
        }
    }
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let grid = Grid(NEW.iter().map(|&n| Icon::new(n)).collect());
            let mut host = HeadlessHost::new(grid, theme.clone(), 1_300, 120, 2.0, compact);
            assert!(host.audit().is_empty(), "compact={compact}");
        }
    }
}

#[test]
fn frameless_editor_has_no_chrome_and_still_edits() {
    let theme = Theme::default_dark();
    let make = |frameless| {
        let mut e = TextEditor::new()
            .with_frameless(frameless)
            .with_value("hello");
        let c = ctx(&theme, false);
        e.layout(Rect::new(10.0, 10.0, 200.0, 60.0), &c);
        let mut p = Pixmap::new(220, 80, 2.0);
        p.canvas().clear(theme.palette.surface);
        e.paint(&mut p.canvas(), &c);
        (e, p)
    };
    let (framed, framed_px) = make(false);
    let (bare, bare_px) = make(true);
    assert!(!framed.is_frameless() && bare.is_frameless());
    // Framed: the box corner differs from the surface; frameless: the whole box is surface
    // except glyph ink.
    let corner = |p: &Pixmap| p.pixel(100, 60);
    assert_ne!(corner(&framed_px), theme.palette.surface);
    assert_eq!(corner(&bare_px), theme.palette.surface);
    assert_eq!(bare_px.pixel(100, 120), theme.palette.surface);
    // Padding is gone: text starts at the bounds edge.
    let first_ink = |p: &Pixmap| {
        (0..p.width).find(|&x| (0..p.height).any(|y| p.pixel(x, y) != theme.palette.surface))
    };
    assert!(
        first_ink(&bare_px) <= Some(26),
        "text starts at the bounds edge"
    );

    let mut host = HeadlessHost::new(
        TextEditor::new()
            .with_label("Session notes")
            .with_frameless(true)
            .with_clipboard(MemoryClipboard::new()),
        Theme::default_dark(),
        300,
        120,
        2.0,
        false,
    )
    .with_padding(Insets::all(8.0));
    let node = host.layout();
    assert!(host.dispatch(&click(node.bounds.center())).request_focus);
    host.dispatch(&Event::TextInput("typed".into()));
    assert_eq!(host.widget.value(), "typed");
    assert!(host.audit().is_empty());
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let e = TextEditor::new()
                .with_label("Session notes")
                .with_frameless(true)
                .with_value("hi");
            let mut h = HeadlessHost::new(e, theme.clone(), 300, 120, 2.0, compact);
            let f = h.audit();
            assert!(f.is_empty(), "{f:#?}");
        }
    }
}

#[test]
fn frameless_measure_tracks_content_with_a_target_floor() {
    let theme = Theme::default_dark();
    let one = TextEditor::new().with_frameless(true).with_value("short");
    let many = TextEditor::new()
        .with_frameless(true)
        .with_value("word ".repeat(120));
    let c = Constraints::loose(Size::new(240.0, 1000.0));
    let (a, b) = (
        one.measure(c, &ctx(&theme, false)),
        many.measure(c, &ctx(&theme, false)),
    );
    assert_eq!(a.width, 240.0);
    assert_eq!(a.height, theme.control_heights.xs);
    assert!(b.height > a.height * 3.0);
    assert_eq!(
        one.measure(c, &ctx(&theme, true)).height,
        theme.control_heights.touch
    );
    let mut laid = TextEditor::new()
        .with_frameless(true)
        .with_value("word ".repeat(120));
    laid.layout(Rect::new(0.0, 0.0, 240.0, b.height), &ctx(&theme, false));
    assert!(laid.content_height() > 0.0 && laid.content_height() <= b.height + 0.5);
}

#[test]
fn set_placeholder_replaces_and_sanitizes() {
    let mut e = TextEditor::new().with_placeholder("old");
    e.set_placeholder("new\nline");
    assert!(!e.placeholder().contains('\n') && e.placeholder().starts_with("new"));
    e.set_placeholder("");
    assert_eq!(e.placeholder(), "");
    let mut b = TextBox::new();
    b.set_placeholder("Name");
    assert_eq!(b.placeholder(), "Name");
    // set_frameless toggles at runtime.
    e.set_frameless(true);
    assert!(e.is_frameless());
}

#[test]
fn rich_text_font_size_and_scale_apply_to_layout_and_selection() {
    let theme = Theme::default_dark();
    let c = ctx(&theme, false);
    let spans = || [TextSpan::new("Heading").weight(FontWeight::SemiBold)];
    let body = RichText::new(spans());
    let heading = RichText::new(spans()).with_font_size(theme.type_scale.heading);
    let scaled = RichText::new(spans()).with_scale(2.0);
    let loose = Constraints::loose(Size::new(400.0, 400.0));
    assert_eq!(body.font_size(&c), theme.type_scale.copy);
    assert_eq!(heading.font_size(&c), theme.type_scale.heading);
    assert_eq!(scaled.font_size(&c), theme.type_scale.copy * 2.0);
    assert!(heading.measure(loose, &c).width > body.measure(loose, &c).width * 1.4);
    assert!(scaled.measure(loose, &c).height > body.measure(loose, &c).height);
    // Invalid values are ignored.
    let bad = RichText::new(spans())
        .with_font_size(f32::NAN)
        .with_scale(-1.0);
    assert_eq!(bad.font_size(&c), theme.type_scale.copy);
    // Heading text is still selectable and copyable.
    let mut host = HeadlessHost::new(
        RichText::new(spans())
            .with_font_size(theme.type_scale.heading)
            .with_clipboard(MemoryClipboard::new()),
        Theme::default_light(),
        300,
        80,
        2.0,
        true,
    );
    let node = host.layout();
    host.dispatch(&click(node.bounds.center()));
    host.dispatch(&Event::KeyDown {
        keypad: false,
        key: Key::Character('a'),
        modifiers: Modifiers {
            meta: true,
            ..Modifiers::default()
        },
    });
    assert_eq!(host.widget.selected_text(), "Heading");
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let w = RichText::new(spans()).with_font_size(theme.type_scale.heading);
            let mut h = HeadlessHost::new(w, theme.clone(), 300, 120, 2.0, compact);
            let f = h.audit();
            assert!(f.is_empty(), "{f:#?}");
        }
    }
    let text = Text::new("Title").with_font_size(26.0);
    assert!(text.measure(loose, &c).height >= font_height(26.0));
}

fn font_height(size: f32) -> f32 {
    rusty_gui::font::line_height(size)
}

#[test]
fn code_block_height_is_public_and_matches_measure() {
    let theme = Theme::default_dark();
    let one = CodeBlock::new(Language::Rust, "let a = 1;");
    let four = CodeBlock::new(Language::Rust, "a\nb\nc\nd");
    for compact in [false, true] {
        let c = ctx(&theme, compact);
        assert!(four.height(&c) > one.height(&c));
        let m = four.measure(Constraints::loose(Size::new(500.0, 2000.0)), &c);
        assert_eq!(m.height, four.height(&c));
    }
}
