//! Portable host protocol and real gallery parity.
#[allow(dead_code)]
#[path = "../examples/gallery.rs"]
mod gallery;
use rusty_gui::{
    font::{FontRole, FontStyle},
    platform::portable::PortableHost,
    *,
};

#[test]
fn portable_gallery_handles_input_and_sleeps_when_idle() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for (width, compact) in [(390., true), (1200., false)] {
            let gallery = gallery::GalleryApp::new("controls", mode);
            let theme = gallery.active_theme.clone();
            let mut app = PortableHost::new(gallery, theme);
            app.resize(width, 844., 2., compact);
            assert!(app.frame() & 2 != 0);
            assert!(app.host.audit().is_empty(), "{:?}", app.host.audit());
            let bytes = app.data();
            let mut i = 4;
            while i < bytes.len() {
                let word = |n: usize| {
                    u32::from_le_bytes(bytes[i + n * 4..i + n * 4 + 4].try_into().unwrap())
                };
                assert!((1..=7).contains(&word(0)));
                assert!(word(1) >= 96 && word(1) % 4 == 0);
                i += word(1) as usize;
            }
            assert_eq!(i, bytes.len());
            assert_eq!(app.frame() & 6, 0);
            let tree = app.host.accessibility_tree();
            let b = tree
                .find_by_name(if mode == ThemeMode::Dark {
                    "Light mode"
                } else {
                    "Dark mode"
                })
                .unwrap();
            let p = b.bounds.center();
            for k in [2, 3] {
                app.event(k, p.x, p.y, 0., 0., 0);
            }
            assert_ne!(app.host.widget.active_theme.mode, mode);
            app.frame();
            let json = ipc::parse_json(std::str::from_utf8(app.access()).unwrap()).unwrap();
            assert!(json.as_array().unwrap().len() > 10);
            app.buffer(3).copy_from_slice(b"Tab");
            assert_ne!(app.event(7, 0., 0., 0., 0., 0) & 1, 0);
            assert!(app.host.focused.is_some());
            assert!(app.host.audit().is_empty());
        }
    }
}

#[test]
fn keyboard_reveals_the_whole_focused_field_and_restores_scroll_range() {
    let app = gallery::GalleryApp::new("controls", ThemeMode::Light);
    let mut h = PortableHost::new(app, Theme::default_light());
    h.resize(390., 844., 2., true);
    h.frame();
    let r = h
        .host
        .accessibility_tree()
        .find_by_name("Title")
        .unwrap()
        .bounds;
    let p = r.center();
    assert!(p.y < 844.);
    for k in [2, 3] {
        h.event(k, p.x, p.y, 0., 0., 0);
    }
    h.frame();
    assert!(h.caret().is_some());
    h.resize(390., p.y - 42., 2., true);
    h.frame();
    let new = h
        .host
        .accessibility_tree()
        .find_by_name("Title")
        .unwrap()
        .bounds;
    assert!(
        new.bottom() + 4. < h.host.height as f32,
        "{new:?} {:?}",
        h.host.height
    );
    h.resize(390., 844., 2., true);
    h.frame();
    let found = h.host.audit();
    assert!(found.is_empty(), "{found:?}");
}
#[test]
fn resident_images_do_not_cross_the_bridge_on_repaint() {
    use std::sync::Arc;
    let image = Arc::new(scene::ImageData::from_solid(1024, 1024, Color::TRANSPARENT));
    let id = image.texture_id().0 as u32;
    let mut app = PortableHost::new(Image::new(image.clone()), Theme::default_dark());
    app.resize(400., 400., 2., false);
    app.frame();
    let rev = app.access_revision();
    assert!(app.data().len() < 1024);
    assert_eq!(
        app.texture(id).map(|d| d.as_ptr()),
        Some(image.rgba().as_ptr())
    );
    assert!(app.texture(0).is_none());
    app.resize(400., 400., 2., false);
    app.frame();
    assert_eq!(rev, app.access_revision());
}

#[test]
fn portable_input_exposes_only_the_focused_committed_document() {
    let field = TextBox::new().with_value("a🦀b");
    let mut h = PortableHost::new(field, Theme::default_light());
    h.resize(400., 44., 2., true);
    h.frame();
    assert_eq!(h.document(), None);
    h.event(2, 72., 20., 0., 0., 0);
    h.event(3, 72., 20., 0., 0., 0);
    h.buffer(1).copy_from_slice(b"a");
    h.event(7, 0., 0., 0., 0., 2);
    h.frame();
    assert_eq!(h.document(), Some(("a🦀b", 0..4)));
    h.event(14, 0., 0., 0., 0., 0);
    h.frame();
    assert_eq!(h.document(), None);
}

#[test]
fn compact_tabs_fit_two_documents_with_wide_system_metrics() {
    use rusty_gui::platform::portable::set_measure;
    set_measure(Some(|text, _, _| text.chars().count() as f32 * 10.));
    let tabs = DocumentTabs::new(vec![
        DocumentTab::new("a", "Notes").with_dirty(true),
        DocumentTab::new("b", "Plan"),
        DocumentTab::new("c", "Draft"),
    ]);
    let mut app = PortableHost::new(tabs, Theme::default_light());
    app.resize(360., 44., 2., true);
    app.frame();
    let width = app.host.widget.tab_bounds(1).width;
    set_measure(None);
    assert!(
        width >= 70.,
        "second tab missing at wide system text width: {width}"
    );
    assert!(app.host.audit().is_empty());
}

#[test]
fn portable_motion_merges_app_and_system_reductions_and_rearms() {
    for app_quiet in [false, true] {
        let mut theme = Theme::default_light();
        theme.motion.reduced = app_quiet;
        theme.motion.lively = true;
        let mut app = PortableHost::new(Skeleton::new(), theme);
        app.event(20, 0., 0., 0., 0., 0);
        app.resize(240., 48., 2., false);
        assert_eq!(app.frame() & 4 != 0, !app_quiet);
        assert_eq!(app.event(20, 0., 0., 1., 0., 0) & 4, 0);
        assert_eq!(app.frame() & 4, 0);
        assert_eq!(app.event(20, 0., 0., 0., 0., 0) & 4 != 0, !app_quiet);
        assert_eq!(app.host.theme.motion.reduced, app_quiet);
    }
}

#[test]
fn agent_status_reaches_portable_accessibility_clients() {
    let app = gallery::GalleryApp::new("runs", ThemeMode::Light);
    let mut host = PortableHost::new(app, Theme::default_light());
    host.resize(390., 844., 2., true);
    host.frame();
    let json = ipc::parse_json(std::str::from_utf8(host.access()).unwrap()).unwrap();
    let research = json
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n.get("label").and_then(|s| s.as_str()) == Some("Research"))
        .unwrap();
    let description = research
        .get("description")
        .and_then(|s| s.as_str())
        .unwrap_or_default();
    assert!(
        description.contains("Running")
            && description.contains("Verify dates")
            && description.contains("00:04"),
        "{description:?}"
    );
}

/// A text that only repeats what is in it is passed over. One with more to say is not.
#[test]
fn a_sentence_with_a_link_in_it_is_told_to_a_screen_reader() {
    struct Page([WidgetId; 4]);
    impl Widget for Page {
        fn id(&self) -> WidgetId {
            self.0[0]
        }
        fn measure(&self, c: rusty_gui::Constraints, _: &UiContext<'_>) -> Size {
            c.constrain(Size::new(200., 100.))
        }
        fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
            let link = |id| {
                LayoutNode::new(id, "the notes", WidgetRole::Text, r)
                    .with_semantics(Semantics::new(AccessRole::Link))
            };
            let text = |id, words: &str| LayoutNode::new(id, words, WidgetRole::Text, r);
            let told =
                text(self.0[1], "See the notes, please.").with_children(vec![link(self.0[2])]);
            LayoutNode::new(self.0[0], "", WidgetRole::Container, r).with_children(vec![told])
        }
        fn paint(&self, _: &mut rusty_gui::Canvas<'_>, _: &UiContext<'_>) {}
        fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
            EventResponse::IGNORED
        }
    }
    let ids = std::array::from_fn(|_| WidgetId::next());
    let mut host = PortableHost::new(Page(ids), Theme::default_light());
    host.resize(200., 100., 1., true);
    host.frame();
    let json = ipc::parse_json(std::str::from_utf8(host.access()).unwrap()).unwrap();
    let told = json.as_array().unwrap().iter();
    let mut told =
        told.filter(|n| n.get("label").and_then(|s| s.as_str()) == Some("See the notes, please."));
    assert!(told.next().unwrap().get("hush").is_none());
}

/// A card draws its facts and has a button. A frame repeats what is in it.
#[test]
fn a_group_is_told_when_its_name_says_more_than_what_is_in_it() {
    struct Page([WidgetId; 5]);
    impl Widget for Page {
        fn id(&self) -> WidgetId {
            self.0[0]
        }
        fn measure(&self, c: rusty_gui::Constraints, _: &UiContext<'_>) -> Size {
            c.constrain(Size::new(200., 100.))
        }
        fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
            let [root, card, off, list, go] = self.0;
            let button = |id, name: &str| LayoutNode::new(id, name, WidgetRole::Control, r);
            let named = |id, name: &str| {
                LayoutNode::new(id, "", WidgetRole::Container, r)
                    .with_semantics(Semantics::new(AccessRole::Group).named(name))
            };
            LayoutNode::new(root, "", WidgetRole::Container, r).with_children(vec![
                named(card, "Dining table, 75%").with_children(vec![button(off, "Turn off")]),
                named(list, "Go on").with_children(vec![button(go, "Go on to the next")]),
            ])
        }
        fn paint(&self, _: &mut rusty_gui::Canvas<'_>, _: &UiContext<'_>) {}
        fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
            EventResponse::IGNORED
        }
    }
    let ids = std::array::from_fn(|_| WidgetId::next());
    let mut host = PortableHost::new(Page(ids), Theme::default_light());
    host.resize(200., 100., 1., true);
    host.frame();
    let json = ipc::parse_json(std::str::from_utf8(host.access()).unwrap()).unwrap();
    let hushed = |label: &str| {
        let mut all = json.as_array().unwrap().iter();
        let found = all.find(|n| n.get("label").and_then(|s| s.as_str()) == Some(label));
        found.unwrap().get("hush").is_some()
    };
    assert!(!hushed("Dining table, 75%"));
    assert!(hushed("Go on"));
}

fn press_key(app: &mut PortableHost<Terminal>, kind: i32, name: &[u8], mods: i32) -> i32 {
    app.buffer(name.len()).copy_from_slice(name);
    app.event(kind, 0., 0., 0., 0., mods)
}

fn focused_terminal() -> PortableHost<Terminal> {
    // Clipboard events carry their own text, so the machine's clipboard is never reached.
    let mut app = PortableHost::new(Terminal::new(), Theme::default_dark());
    app.resize(640., 400., 1., false);
    app.frame();
    for kind in [2, 3] {
        app.event(kind, 40., 40., 0., 0., 0);
    }
    app.host.widget.take_input();
    app
}

#[test]
fn a_copy_command_never_interrupts_the_terminal_program() {
    let mut app = focused_terminal();
    // A menu, Cmd or Meta copy or cut with nothing selected.
    for kind in [24, 25] {
        app.event(kind, 0., 0., 0., 0., 0);
        assert!(app.host.widget.take_input().is_empty());
        assert!(app.copied().is_empty());
    }
    // Ctrl+C and Ctrl+X typed on a host that reports them as clipboard events.
    app.event(24, 0., 0., 0., 0., 2);
    assert_eq!(app.host.widget.take_input(), [3]);
    app.event(25, 0., 0., 0., 0., 2);
    assert_eq!(app.host.widget.take_input(), [24]);
    // Ctrl+C and Ctrl+V typed where the browser leaves them alone.
    press_key(&mut app, 7, b"c", 2);
    assert_eq!(app.host.widget.take_input(), [3]);
    press_key(&mut app, 7, b"v", 2);
    assert_eq!(app.host.widget.take_input(), [22]);
    // With words marked, a host that copies before it cuts keeps its clipboard, and the program
    // still gets its key.
    app.host.widget.feed_bytes(b"words");
    app.host.widget.select_all();
    app.event(24, 0., 0., 1., 0., 0);
    assert!(app.copied().is_empty() && app.host.widget.take_input().is_empty());
    app.event(25, 0., 0., 0., 0., 2);
    assert_eq!(app.host.widget.take_input(), [24]);
    app.host.widget.select_all();
    // On a Mac, Cmd copies, and Control always belongs to the program.
    let copy = if cfg!(target_os = "macos") { 0 } else { 2 };
    app.event(24, 0., 0., 0., 0., copy);
    assert!(app.copied().starts_with(b"words"));
    // Paste still pastes.
    app.buffer(2).copy_from_slice(b"ls");
    app.event(23, 0., 0., 0., 0., 0);
    assert_eq!(app.host.widget.take_input(), b"ls");
}

#[test]
fn a_copy_button_press_hands_the_text_to_the_host() {
    let block = CodeBlock::new(markdown::Language::Rust, "let a = 1;");
    let mut app = PortableHost::new(block, Theme::default_light());
    app.resize(480., 200., 1., false);
    app.frame();
    let p = app.host.widget.copy_bounds().center();
    let down = app.event(2, p.x, p.y, 0., 0., 0);
    let up = app.event(3, p.x, p.y, 0., 0., 0);
    assert!((down | up) & 16 != 0);
    assert_eq!(app.copied(), b"let a = 1;");
    assert!(app.host.widget.copied());
    // Moving the pointer afterwards asks for no further write.
    assert_eq!(app.event(1, 1., 1., 0., 0., 0) & 16, 0);
}

/// A program that sets the clipboard with OSC 52 while the person is pressing.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
struct Chatty(Terminal);

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
impl Widget for Chatty {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size {
        self.0.measure(constraints, ctx)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.0.layout(bounds, ctx)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.paint(canvas, ctx);
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if matches!(event, Event::PointerDown { .. }) {
            self.0.feed_bytes(b"\x1b]52;c;aGk=\x07");
        }
        self.0.handle_event(event, ctx)
    }
}

// Skipped where `SystemClipboard` would reach the machine's real clipboard.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
#[test]
fn a_program_cannot_borrow_the_gesture_to_write_the_clipboard() {
    let terminal =
        Terminal::new().with_clipboard_access(rusty_gui::terminal::ClipboardAccess::WriteOnly);
    let mut app = PortableHost::new(Chatty(terminal), Theme::default_dark());
    app.resize(640., 400., 1., false);
    app.frame();
    assert_eq!(app.event(2, 40., 40., 0., 0., 0) & 16, 0);
    assert!(app.copied().is_empty());
}

/// Copies a secret on press and rich text on release.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
struct Copier(Button);

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
impl Widget for Copier {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size {
        self.0.measure(constraints, ctx)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.0.layout(bounds, ctx)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.paint(canvas, ctx);
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        use rusty_gui::clipboard::{Clipboard, SystemClipboard};
        let mut clipboard = SystemClipboard::new();
        match event {
            Event::PointerDown { .. } => {
                assert!(clipboard.write_secret("fixture-secret").is_ok());
            }
            Event::PointerUp { .. } => assert!(clipboard.write_rich("rich", "<b>rich</b>").is_ok()),
            _ => {}
        }
        self.0.handle_event(event, ctx)
    }
}

// Skipped where `SystemClipboard` would reach the machine's real clipboard.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
#[test]
fn a_secret_and_rich_text_copied_in_a_gesture_reach_the_host() {
    let mut app = PortableHost::new(Copier(Button::new("Copy")), Theme::default_dark());
    app.resize(200., 80., 1., false);
    app.frame();
    assert_ne!(app.event(2, 20., 20., 0., 0., 0) & 16, 0);
    assert_eq!(app.copied(), b"fixture-secret");
    assert_ne!(app.event(3, 20., 20., 0., 0., 0) & 16, 0);
    assert_eq!(app.copied(), b"rich");
}

#[test]
fn a_large_paste_arrives_whole_and_an_oversized_one_is_refused() {
    let mut app = focused_terminal();
    let piece = vec![b'a'; 1 << 20];
    app.buffer(piece.len()).copy_from_slice(&piece);
    app.event(29, 0., 0., 0., 0., 0);
    assert!(app.host.widget.take_input().is_empty());
    app.buffer(1).copy_from_slice(b"b");
    app.event(23, 0., 0., 0., 0., 0);
    let pasted = app.host.widget.take_input();
    assert_eq!(pasted.len(), (1 << 20) + 1);
    assert_eq!(pasted.last(), Some(&b'b'));
    for _ in 0..17 {
        app.buffer(piece.len()).copy_from_slice(&piece);
        app.event(29, 0., 0., 0., 0., 0);
    }
    app.buffer(1).copy_from_slice(b"b");
    app.event(23, 0., 0., 0., 0., 0);
    assert!(app.host.widget.take_input().is_empty());
}

#[test]
fn accessibility_reports_mixed_checks_and_slider_ranges() {
    fn node<W: Widget>(widget: W, role: &str) -> ipc::JsonValue {
        let mut app = PortableHost::new(widget, Theme::default_light());
        app.resize(320., 48., 1., false);
        app.frame();
        let json = ipc::parse_json(std::str::from_utf8(app.access()).unwrap()).unwrap();
        json.as_array()
            .unwrap()
            .iter()
            .find(|n| n.get("role").and_then(|s| s.as_str()) == Some(role))
            .cloned()
            .unwrap()
    }
    let check = node(Checkbox::new("All").with_indeterminate(true), "Checkbox");
    assert_eq!(check.get("checked").and_then(|v| v.as_str()), Some("mixed"));
    let slider = node(Slider::new(0., 80., 20.).with_label("Volume"), "Slider");
    for (key, value) in [("min", 0.), ("max", 80.), ("now", 20.)] {
        assert_eq!(slider.get(key).and_then(|v| v.as_f64()), Some(value));
    }
}

/// Mono or italic text in one widget: a plain run and every styled one, all of one size and weight.
struct Faces {
    id: WidgetId,
    measured: std::cell::RefCell<Vec<f32>>,
}

const FACES: [(FontRole, FontStyle); 4] = [
    (FontRole::Ui, FontStyle::Normal),
    (FontRole::Mono, FontStyle::Normal),
    (FontRole::Ui, FontStyle::Italic),
    (FontRole::Mono, FontStyle::Italic),
];

impl Widget for Faces {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, constraints: Constraints, _: &UiContext<'_>) -> Size {
        constraints.constrain(Size::new(200., 100.))
    }
    fn layout(&mut self, bounds: Rect, _: &UiContext<'_>) -> LayoutNode {
        LayoutNode::new(self.id, "Faces", WidgetRole::Text, bounds)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let ink = ctx.theme.palette.text;
        let mut measured = self.measured.borrow_mut();
        measured.clear();
        // Twice, so the second pass is answered from the cache.
        for _ in 0..2 {
            for (role, style) in FACES {
                let size = font::measure_text_styled("abc", 14., FontWeight::Medium, role, style);
                measured.push(size.width);
                canvas.draw_text_styled(
                    "abc",
                    Point::new(4., 4.),
                    14.,
                    FontWeight::Medium,
                    ink,
                    (role, style),
                );
            }
        }
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::default()
    }
}

#[test]
fn portable_text_keeps_its_role_and_slant_when_measured_and_recorded() {
    use rusty_gui::platform::portable::set_measure;
    set_measure(Some(|_, _, face| face as f32));
    let faces = Faces {
        id: WidgetId::from_raw(1),
        measured: Default::default(),
    };
    let mut app = PortableHost::new(faces, Theme::default_light());
    app.resize(200., 100., 2., false);
    app.frame();
    set_measure(None);
    // The weight, plus 1024 for monospaced and 2048 for italic.
    let encoded = [500., 1524., 2548., 3572.];
    assert_eq!(
        *app.host.widget.measured.borrow(),
        [encoded, encoded].concat()
    );
    let bytes = app.data();
    let mut recorded = Vec::new();
    let mut i = 4;
    while i < bytes.len() {
        let word =
            |n: usize| u32::from_le_bytes(bytes[i + n * 4..i + n * 4 + 4].try_into().unwrap());
        if word(0) == 3 {
            recorded.push(f32::from_bits(word(17)));
        }
        i += word(1) as usize;
    }
    assert_eq!(recorded, [encoded, encoded].concat());
}

/// Draws one area at a place of its own.
struct Filled(WidgetId, Rect);
impl Widget for Filled {
    fn id(&self) -> WidgetId {
        self.0
    }
    fn measure(&self, constraints: Constraints, _: &UiContext<'_>) -> Size {
        constraints.constrain(Size::new(100., 80.))
    }
    fn layout(&mut self, bounds: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.1 = bounds;
        LayoutNode::new(self.0, "Filled", WidgetRole::Surface, bounds)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, _: &UiContext<'_>) {
        let at = |x, y| Point::new(self.1.x + x, self.1.y + y);
        canvas.fill_polygon(
            &[at(10., 20.), at(50., 20.), at(30., 60.)],
            Color::rgba(1, 2, 3, 4),
        );
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

#[test]
fn a_filled_area_carries_its_corners_and_no_pixels() {
    let mut app = PortableHost::new(Filled(WidgetId::next(), Rect::ZERO), Theme::default_dark());
    app.resize(100., 80., 2., true);
    app.frame();
    let bytes = app.data();
    let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    let mut i = 4;
    let mut found = 0;
    while i < bytes.len() {
        if word(i) == 7 {
            found += 1;
            let number = |n: usize| f32::from_bits(word(i + n * 4));
            assert_eq!(word(i + 4), 96 + 3 * 8);
            assert_eq!(word(i + 14 * 4), 0x0401_0203);
            assert_eq!(word(i + 22 * 4), 3);
            let corners: Vec<f32> = (24..30).map(number).collect();
            assert_eq!(corners[2] - corners[0], 40.);
            assert_eq!(corners[5] - corners[1], 40.);
            assert_eq!([number(6), number(7)], [corners[0], corners[1]]);
            assert_eq!([number(8), number(9)], [40., 40.]);
        }
        i += word(i + 4) as usize;
    }
    assert_eq!(found, 1);
}

/// A chip with a word and a plain one, fading in at half size.
struct Fading {
    id: WidgetId,
}
impl Widget for Fading {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, constraints: Constraints, _: &UiContext<'_>) -> Size {
        constraints.constrain(Size::new(200., 100.))
    }
    fn layout(&mut self, bounds: Rect, _: &UiContext<'_>) -> LayoutNode {
        LayoutNode::new(self.id, "Fading", WidgetRole::Text, bounds)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, _: &UiContext<'_>) {
        let chip = Rect::new(20., 20., 80., 40.);
        let half = Transform2D([0.5, 0., 0., 0.5, 30., 10.]);
        let ink = Color::rgb(10, 20, 30);
        canvas.draw_layer(chip, half, 0.5, |c| {
            c.fill_rounded_rect(chip, CornerRadii::all(8.), ink);
            // One layer in another multiplies with it.
            c.draw_with_opacity(chip, 0.5, |c| {
                c.draw_text("Word", Point::new(28., 30.), 16., FontWeight::Bold, ink);
            });
        });
        canvas.draw_layer(chip, half, 0.5, |c| c.fill_rect(chip, ink));
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::default()
    }
}

/// Every command of a draw stream: its kind, its words and its payload.
fn commands(bytes: &[u8]) -> Vec<(u32, [u32; 24], Vec<u8>)> {
    let mut found = Vec::new();
    let mut i = 4;
    while i < bytes.len() {
        let word =
            |n: usize| u32::from_le_bytes(bytes[i + n * 4..i + n * 4 + 4].try_into().unwrap());
        let words = std::array::from_fn(word);
        let end = i + word(1) as usize;
        found.push((word(0), words, bytes[i + 96..end].to_vec()));
        i = end;
    }
    found
}

// A browser draws and measures text itself, and has no font to paint one into pixels with.
#[test]
fn words_that_fade_reach_the_host_as_words_and_not_as_boxes() {
    use rusty_gui::platform::portable::set_measure;
    set_measure(Some(|text, size, _| text.len() as f32 * size * 0.5));
    let mut app = PortableHost::new(
        Fading {
            id: WidgetId::from_raw(1),
        },
        Theme::default_light(),
    );
    app.resize(200., 100., 2., false);
    app.frame();
    set_measure(None);
    let sent = commands(app.data());
    let floats = |w: &[u32]| w.iter().map(|w| f32::from_bits(*w)).collect::<Vec<_>>();
    let kinds: Vec<_> = sent.iter().map(|c| c.0).collect();
    // The chip, its word, and the layer without words as the pixels it always was.
    assert_eq!(kinds, [1, 3, 6]);
    let (_, chip, _) = &sent[0];
    assert_eq!(floats(&chip[6..14]), [40., 20., 40., 20., 4., 4., 4., 4.]);
    assert_eq!(chip[14], 0x800a_141e);
    let (_, word, text) = &sent[1];
    assert_eq!(&text[..4], b"Word");
    assert_eq!(floats(&word[2..6]), [40., 20., 40., 20.], "its clip");
    assert_eq!(floats(&word[6..8]), [44., 25.]);
    assert_eq!(f32::from_bits(word[16]), 8.);
    assert_eq!(word[14], 0x400a_141e);
}

#[test]
fn the_words_of_a_bubble_are_words_from_its_first_frame() {
    use rusty_gui::platform::portable::set_measure;
    set_measure(Some(|text, size, _| text.len() as f32 * size * 0.5));
    let mut bubble = CompanionBubble::new(Companion::new("Ada"));
    bubble.push("Good morning");
    let mut app = PortableHost::new(bubble, Theme::default_light());
    app.resize(400., 200., 2., false);
    app.frame();
    // Past the first words, still inside the fade.
    app.host.dispatch(&Event::Tick { dt_ms: 60. });
    app.event(28, 0., 0., 0., 0., 0);
    app.frame();
    let fading = commands(app.data());
    set_measure(None);
    // It appears letter by letter, and half seen while it fades.
    let said = |(kind, words, text): &&(u32, [u32; 24], Vec<u8>)| {
        let alpha = words[14] >> 24;
        *kind == 3 && text.starts_with(b"G") && alpha > 0 && alpha < 255
    };
    let word = fading.iter().find(said);
    assert!(
        word.is_some(),
        "{:?}",
        fading.iter().map(|c| c.0).collect::<Vec<_>>()
    );
}

#[test]
fn a_phone_rests_between_two_blinks_and_not_while_something_moves() {
    fn wakes(widget: impl Widget, id: Option<WidgetId>) -> (f32, i32, i32) {
        let mut app = PortableHost::new(widget, Theme::default_light());
        app.resize(300., 100., 2., true);
        app.host.focused = id;
        app.event(15, 0., 0., 0., 0., 0);
        app.frame();
        let (mut time, mut ticks, mut painted) = (0f32, 0, 0);
        let mut flags = app.event(0, 0., 0., 16., 0., 0);
        while time < 5300. && flags & 4 != 0 {
            let dt = if flags & 32 != 0 { 80. } else { 16. };
            flags = app.event(0, 0., 0., dt, 0., 0);
            painted += i32::from(flags & 2 != 0);
            app.frame();
            time += dt;
            ticks += 1;
        }
        (time, ticks, painted)
    }
    let field = TextBox::new();
    let id = field.id();
    let (time, ticks, painted) = wakes(field, Some(id));
    assert!(time >= 5300. && ticks < 150, "{ticks} in {time} ms");
    assert!((9..=11).contains(&painted), "it still blinks: {painted}");
    let ring = ActivityIndicator::new(IndicatorStyle::Ring).with_animation(true);
    let (time, ticks, painted) = wakes(ring, None);
    assert!(ticks >= 331, "{ticks} in {time} ms");
    assert_eq!(painted, ticks);
}

/// In a browser a command printed its answer in silence.
#[test]
fn a_page_is_told_what_a_program_printed() {
    use rusty_gui::{terminal::Pty, widgets::terminal::Terminal};
    use std::{cell::RefCell, io, rc::Rc};
    struct Shell(Rc<RefCell<Vec<u8>>>);
    impl Pty for Shell {
        fn try_read(&mut self) -> Vec<u8> {
            self.0.take()
        }
        fn write_all(&mut self, _: &[u8]) -> io::Result<()> {
            Ok(())
        }
        fn resize(&mut self, _: usize, _: usize) -> io::Result<()> {
            Ok(())
        }
        fn is_alive(&mut self) -> bool {
            true
        }
    }
    let output = Rc::new(RefCell::new(b"$ ls".to_vec()));
    let terminal = Terminal::new().with_pty(Shell(output.clone()));
    let mut host = PortableHost::new(terminal, Theme::default_light());
    host.resize(390., 300., 1., false);
    host.frame();
    for kind in [2, 3] {
        host.event(kind, 60., 60., 0., 0., 0);
    }
    let mut told = |bytes: &[u8]| {
        output.borrow_mut().extend(bytes);
        host.event(0, 0., 0., 16., 0., 0);
        host.frame();
        let json = ipc::parse_json(std::str::from_utf8(host.access()).unwrap()).unwrap();
        let node = json.as_array().unwrap()[0].clone();
        let count = node.get("printed").and_then(|n| n.as_f64());
        let news = node.get("news").and_then(|n| n.as_str());
        (count, news.map(str::to_owned))
    };
    assert_eq!(told(b""), (Some(0.), Some(String::new())));
    assert_eq!(told(b"\r\nsrc\r\n$ "), (Some(2.), Some("src\n$".into())));
    assert_eq!(told(b"p"), (Some(2.), Some("src\n$".into())));
}

/// Commands and bytes of a stream.
fn load(bytes: &[u8]) -> (usize, usize) {
    let (mut commands, mut at) = (0, 4);
    while at < bytes.len() {
        at += u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        commands += 1;
    }
    (commands, bytes.len())
}
/// How much of the picture the last frame painted, from 0 to 1.
fn painted(app: &PortableHost<impl Widget>) -> f32 {
    let all = app.host.width as f32 * app.host.height as f32;
    app.areas()
        .map_or(1., |a| a.chunks(4).map(|r| r[2] * r[3]).sum::<f32>() / all)
}

#[test]
fn a_page_that_keeps_its_picture_paints_only_what_is_new() {
    let open = |keeps| {
        let gallery = gallery::GalleryApp::new("controls", ThemeMode::Dark);
        let theme = gallery.active_theme.clone();
        let mut app = PortableHost::new(gallery, theme);
        app.paint_changes(keeps);
        app.resize(390., 844., 3., true);
        app
    };
    let (mut whole, mut parts) = (open(false), open(true));
    whole.frame();
    parts.frame();
    assert_eq!(parts.areas(), None, "there is nothing to paint over yet");
    assert_eq!(load(parts.data()), load(whole.data()));
    // A finger on a button changes the button.
    let tree = parts.host.accessibility_tree();
    let button = tree
        .find_by_name("Save")
        .or_else(|| tree.find_by_name("Light mode"));
    let at = button.expect("a button").bounds;
    for app in [&mut whole, &mut parts] {
        let p = app
            .host
            .accessibility_tree()
            .find_by_name("Save")
            .map_or(at, |b| b.bounds);
        app.event(2, p.center().x, p.center().y, 0., 0., 0);
        assert_ne!(app.frame() & 2, 0);
    }
    assert_eq!(whole.areas(), None, "nobody asked this one");
    let (few, all) = (load(parts.data()), load(whole.data()));
    assert!(
        painted(&parts) < 0.3 && few.0 * 2 < all.0,
        "{few:?} of {all:?}"
    );
    let areas = parts.areas().expect("areas").to_vec();
    let covered = areas
        .chunks(4)
        .any(|r| Rect::new(r[0], r[1], r[2], r[3]).contains(at.center()));
    assert!(covered, "{at:?} in {areas:?}");
    // The page lost its canvas, or has another size.
    parts.paint_changes(true);
    assert_ne!(parts.frame() & 2, 0);
    assert_eq!(parts.areas(), None);
    parts.resize(420., 844., 3., true);
    parts.frame();
    assert_eq!(parts.areas(), None);
}

/// What the cards of the gallery cost a phone, in numbers that are the same on every machine. One
/// that goes over them is felt: raise a limit only for a picture that needs it.
#[test]
fn no_card_asks_more_of_a_phone_than_it_can_do_in_a_frame() {
    let mut over = Vec::new();
    for (name, make) in gallery::glance::samples() {
        let theme = Theme::default_dark();
        let mut app = PortableHost::new(gallery::glance::Board::of(make), theme);
        app.paint_changes(true);
        app.resize(390., 760., 3., true);
        app.frame();
        let (commands, bytes) = load(app.data());
        // After it came in, what does it paint in a second while nobody does anything?
        for _ in 0..90 {
            app.event(0, 0., 0., 16.7, 0., 0);
            app.frame();
        }
        let (mut work, mut area) = (0, 0.);
        for _ in 0..60 {
            app.event(0, 0., 0., 16.7, 0., 0);
            if app.frame() & 2 != 0 {
                work += load(app.data()).0;
                area += painted(&app);
            }
        }
        println!(
            "{name:26} {commands:6} commands {:5} KB, at rest a second {work:6} commands {area:5.1} pictures",
            bytes / 1024
        );
        if commands > 2500 || bytes > 400 << 10 || work > 40_000 || area > 30. {
            over.push(name);
        }
    }
    assert!(over.is_empty(), "too much for a phone: {over:?}");
}

/// The page of a clock or of a card that looks again in a minute was woken eleven times a second.
#[test]
fn a_host_may_wait_as_long_as_the_slowest_pace_a_widget_asks_for() {
    struct Paced(WidgetId, f32);
    impl Widget for Paced {
        fn id(&self) -> WidgetId {
            self.0
        }
        fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
            LayoutNode::new(self.0, "Paced", WidgetRole::Surface, r)
        }
        fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
            Size::new(c.max_width, c.max_height)
        }
        fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
        fn wants_tick(&self) -> bool {
            true
        }
        fn tick_interval_ms(&self) -> Option<f32> {
            Some(self.1)
        }
        fn handle_event(&mut self, e: &Event, _: &UiContext<'_>) -> EventResponse {
            EventResponse {
                needs_repaint: matches!(e, Event::Tick { .. }),
                request_tick: true,
                ..EventResponse::IGNORED
            }
        }
    }
    for (asks, slow, rest) in [
        (16., 0, 40),
        (50., 32, 50),
        (100., 32, 100),
        (60_000., 32, 1000),
    ] {
        let mut app = PortableHost::new(Paced(WidgetId::next(), asks), Theme::default_dark());
        app.resize(100., 100., 1., false);
        app.frame();
        app.event(0, 0., 0., asks, 0., 0);
        assert_eq!(
            (app.frame() & 36, app.rest_ms()),
            (4 | slow, rest),
            "{asks}"
        );
    }
}

/// A message that should go after five seconds stood for most of a minute: of every second the page
/// had slept, the widget was told a tenth.
#[test]
fn a_widget_hears_of_all_the_time_it_asked_the_host_to_wait() {
    struct Clock(WidgetId, f32, std::rc::Rc<std::cell::Cell<f32>>);
    impl Widget for Clock {
        fn id(&self) -> WidgetId {
            self.0
        }
        fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
            LayoutNode::new(self.0, "Clock", WidgetRole::Surface, r)
        }
        fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
            Size::new(c.max_width, c.max_height)
        }
        fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
        fn wants_tick(&self) -> bool {
            true
        }
        fn tick_interval_ms(&self) -> Option<f32> {
            Some(self.1)
        }
        fn handle_event(&mut self, e: &Event, _: &UiContext<'_>) -> EventResponse {
            if let Event::Tick { dt_ms } = e {
                self.2.set(*dt_ms);
            }
            EventResponse {
                request_tick: true,
                ..EventResponse::IGNORED
            }
        }
    }
    // (pace, time since the last tick, what the widget hears). After a real pause of the computer
    // a movement still goes on from where it was.
    for (pace, passed, told) in [
        (1000., 1016., 1016.),
        (250., 266., 266.),
        (1000., 60_000., 1100.),
        (16., 60_000., 100.),
    ] {
        let heard = std::rc::Rc::new(std::cell::Cell::new(0.));
        let mut app = PortableHost::new(
            Clock(WidgetId::next(), pace, heard.clone()),
            Theme::default_dark(),
        );
        app.resize(100., 100., 1., false);
        app.frame();
        app.event(0, 0., 0., 0., 0., 0);
        app.event(0, 0., 0., passed, 0., 0);
        assert_eq!(heard.get(), told, "{pace}");
    }
}

#[test]
fn a_night_of_sleep_sends_one_gradient_per_change_of_stage() {
    let (_, make) = gallery::glance::samples()
        .into_iter()
        .find(|(name, _)| *name == "sleep")
        .unwrap();
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for (width, compact) in [(320., true), (390., true), (900., false)] {
            let mut app =
                PortableHost::new(make(GlanceSize::Large, GlanceState::Live), theme.clone());
            app.resize(width, 340., 3., compact);
            app.frame();
            for _ in 0..20 {
                app.event(0, 0., 0., 16., 0., 0);
                app.frame();
            }
            assert!(app.host.audit().is_empty(), "{:?}", app.host.audit());
            let (count, bytes) = load(app.data());
            // Nineteen phases, each with a glow, a connector and a bar, plus labels and card.
            assert!(
                count < 100 && bytes < 10 * 1024,
                "{count} commands, {bytes} bytes"
            );
        }
    }
}
