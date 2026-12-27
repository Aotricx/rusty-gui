//! Compile this integration target with `./scripts/dev.sh cargo check --test portable_widgets --target <triple>`
//! as well as running it on desktop. The same host protocol serves web, iOS and Android.
use rusty_gui::{platform::portable::PortableHost, widgets::*, *};

// Keep these explicit references when adding widgets. They catch missing exports
// and platform-only implementations at compile time without parsing Rust source.
// Declarative elements like Sensor and Lazy are hosted through ApplicationHost.
#[test]
fn public_widgets_accept_the_portable_host() {
    fn accepts<W: Widget>() {
        let _ = PortableHost::<W>::new;
    }
    macro_rules! catalog {
        ($($widget:ty),+ $(,)?) => {
            $(accepts::<$widget>();)+
        };
    }
    catalog!(
        ActivityRail, AgentCard, ProgressRing, StatusDot, StatusPill, AdaptivePanel<Button>,
        Agenda, Availability, ActivityIndicator, AgentAvatar, AgentRuns, ArtifactCard,
        ChainOfThought, Checkpoint, Confirmation, ContextUsage, Conversation, FileTree,
        InlineCitation, Message, MessageActions, ModelSelector, Orb, Plan, PromptInput,
        Queue, Reasoning, ReasoningEffort, SecureInput, Sources, StackTrace, StreamingText,
        Subagent, Suggestions, TaskList, TestResults, TextResponse, ThinkingState, ToolCall,
        VoiceSession, Collapse<Text>, Crossfade<Text, Button>, Fade<Text>, Slide<Text>,
        Avatar, Badge, Chip, Dot, EmptyState, Notice, Button, Card, Tile, TileStrip, CodeBlock,
        ColorPicker, ComboBox, Composer, Column, Container<Text>, Grid, Responsive, Row,
        Stack, ContextMenu<Button>, MenuBar, Bars, DualRing, Heatmap, Meter, RingGauge,
        Skeleton, SkeletonText, Sparkline, StatTile, Timeline, UptimeStrip, Calendar, DatePicker,
        Dialog, Overlay, PromptCard, Sheet, DragList, DropZone, EmailView, Icon, IconButton,
        Image, List, MarkdownView, Menu, MenuButton, Hover<Button>, MouseArea<Button>, Opaque<Button>,
        Details, Eyebrow, PageHeader, SectionTitle, SplitView, Toolbar, PaneGrid, PickList,
        Popover<Button, Text>, QrCode, RichText, Rule, Space, Scrollable<Text>, SearchField,
        SegmentedControl, ProgressBar, Slider, Svg, Table, DocumentTabs, Tabs, Terminal,
        Text, TextEditor, TextBox, ThemeSelector, Themer<Text>, Checkbox, Radio, Switch, Tooltip,
        Transition, VerticalSlider, VirtualList, ControlBar, ThreadSidebar, ChangeReview,
        AgentPointer, DesktopView, FilePreview, MediaPlayer, PdfView, FileCollection, FileBrowser,
        ActionStrip, BalancedGrid, CodeEditor, CommitGraph, DiffView, RichTextEditor, TitleBar,
        KeyBar<Terminal>, PageStack, Pager, PullToRefresh<Text>, SwipeActions<Text>, TabBar,
    );
}

fn mount<W: Widget>(widget: W, height: f32) -> PortableHost<W> {
    let mut app = PortableHost::new(widget, Theme::default_light());
    app.resize(390., height, 2., true);
    assert_ne!(app.frame() & 2, 0);
    assert!(app.data().len() > 4);
    assert_eq!(app.frame() & 2, 0);
    app
}
fn tap<W: Widget>(app: &mut PortableHost<W>, point: Point) {
    for k in [2, 3] {
        app.event(k, point.x, point.y, 0., 0., 0);
    }
    app.frame();
}
fn input<W: Widget>(app: &mut PortableHost<W>, kind: i32, text: &str, mods: i32) {
    app.buffer(text.len()).copy_from_slice(text.as_bytes());
    app.event(kind, 0., 0., 0., 0., mods);
    app.frame();
}
fn commit<W: Widget>(app: &mut PortableHost<W>, text: &str) {
    input(app, 10, "", 0);
    input(app, 11, text, 0);
    input(app, 12, text, 0);
}

#[test]
fn protected_input_requests_keyboard_without_surrounding_text() {
    let mut h = mount(SecureInput::new("Private value"), 44.);
    tap(&mut h, Point::new(36., 22.));
    assert_ne!(h.frame() & 8, 0);
    let x = h.caret().unwrap().x;
    commit(&mut h, "Test123");
    assert_eq!(h.host.widget.value(), "Test123");
    assert!(h.caret().unwrap().x > x);
    assert_eq!(h.document(), None);
    assert_eq!(h.editor_id(), 0);
    assert!(!std::str::from_utf8(h.access()).unwrap().contains("Test123"));
    input(&mut h, 7, "Tab", 0);
    assert!(h.caret().is_none());
}

#[test]
fn a_browser_learns_what_to_read_out() {
    let mut stack = ToastStack::new(Button::new("Send"));
    stack.push(Toast::new("Not sent").with_text("No connection"));
    let h = mount(stack, 300.);
    let nodes = std::str::from_utf8(h.access()).unwrap();
    assert!(nodes.contains(r#""live":"polite","news":"Not sent. No connection""#));
}

#[test]
fn terminal_accepts_ime_and_clipboard_without_a_local_pty() {
    let mut view = Terminal::new();
    view.feed_bytes(b"ready> ");
    let mut h = mount(view, 240.);
    tap(&mut h, Point::new(30., 30.));
    assert!(
        h.caret()
            .unwrap()
            .contains(h.host.widget.cell_rect(7, 0).center())
    );
    assert!(h.document().is_none());
    commit(&mut h, "月");
    input(&mut h, 23, " file", 0);
    input(&mut h, 7, "Enter", 0);
    assert_eq!(h.host.widget.take_input(), "月 file\r".as_bytes());
    h.host.widget.feed_bytes(b"\x1b=");
    input(&mut h, 7, "Enter", 16);
    input(&mut h, 7, "Enter", 0);
    assert_eq!(h.host.widget.take_input(), b"\x1bOM\r");
    h.event(14, 0., 0., 0., 0., 0);
    h.frame();
    assert!(h.caret().is_none());
}

#[test]
fn portable_editors_publish_committed_text_and_utf16_selection() {
    let mut rich = mount(RichTextEditor::new(), 240.);
    tap(&mut rich, Point::new(80., 36.));
    commit(&mut rich, "月🌗");
    assert_eq!(rich.host.widget.doc().plain_text(), "月🌗");
    assert_eq!(rich.document(), Some(("月🌗", 3..3)));

    let mut code = mount(CodeEditor::new("", rusty_gui::syntax::Lang::Plain), 320.);
    tap(&mut code, Point::new(80., 36.));
    commit(&mut code, "月🌗");
    assert_eq!(code.host.widget.text(), "月🌗");
    assert_eq!(code.document(), Some(("月🌗", 3..3)));
    let session = code.editor_id();
    input(&mut code, 7, "h", 8);
    assert!(code.host.widget.find_open());
    assert_ne!(code.editor_id(), session);
    commit(&mut code, "月");
    assert_eq!(code.document(), Some(("月", 1..1)));
    let search = code.editor_id();
    input(&mut code, 7, "Tab", 0);
    assert_ne!(code.editor_id(), search);
    commit(&mut code, "日");
    assert_eq!(code.document(), Some(("日", 1..1)));
    assert_eq!(code.host.widget.text(), "月🌗");
}

#[test]
fn read_only_code_has_no_keyboard_except_inside_search() {
    let view = CodeEditor::new("example", rusty_gui::syntax::Lang::Plain).read_only(true);
    let mut code = mount(view, 320.);
    tap(&mut code, Point::new(80., 36.));
    assert!(code.caret().is_none());
    input(&mut code, 7, "f", 8);
    assert!(code.caret().is_some());
    commit(&mut code, "ex");
    assert_eq!(code.document(), Some(("ex", 2..2)));
    input(&mut code, 7, "Escape", 0);
    assert!(code.caret().is_none());
}

#[test]
fn date_field_suspends_ime_during_calendar_navigation() {
    let mut h = mount(DatePicker::new(), 44.);
    tap(&mut h, Point::new(30., 22.));
    assert!(h.caret().is_some());
    commit(&mut h, "2026-04-21");
    assert_eq!(h.document().unwrap().0, "2026-04-21");
    assert!(h.host.widget.date().is_some());
    input(&mut h, 7, "ArrowDown", 0);
    assert!(h.host.widget.is_open());
    assert!(h.caret().is_none());
    input(&mut h, 7, "Escape", 0);
    assert!(h.caret().is_some());
}

#[test]
fn color_picker_commits_composed_hex() {
    let mut h = mount(ColorPicker::new(Theme::default_dark().palette.accent), 480.);
    let p = h.host.widget.hex_bounds().center();
    tap(&mut h, p);
    assert!(h.caret().is_some());
    input(&mut h, 7, "a", 2);
    commit(&mut h, "#214365");
    assert!(h.host.widget.hex().contains("214365"));
}

#[test]
fn theme_selector_commits_custom_hex() {
    let mut h = mount(ThemeSelector::new(), 2000.);
    let p = h
        .host
        .accessibility_tree()
        .iter()
        .find(|n| n.label == "Custom accent" && n.access_role == AccessRole::TextBox)
        .unwrap()
        .bounds
        .center();
    tap(&mut h, p);
    assert!(h.caret().is_some());
    input(&mut h, 7, "a", 2);
    commit(&mut h, "#315264");
    assert!(
        h.host
            .widget
            .selection()
            .custom_accent
            .as_ref()
            .is_some_and(|s| s.contains("315264"))
    );
}

#[test]
fn model_search_inside_a_prompt_owns_the_active_input_session() {
    let mut select = ModelSelector::new(vec![ModelOption::new("demo", "Sample", "Local")]);
    select.set_viewport(Rect::new(0., 0., 390., 580.));
    let mut h = mount(PromptInput::new().with_model_selector(select), 580.);
    let p = h
        .host
        .accessibility_tree()
        .find_by_name("Model")
        .unwrap()
        .bounds
        .center();
    tap(&mut h, p);
    assert!(h.caret().is_some());
    commit(&mut h, "Sample");
    assert_eq!(h.document().unwrap().0, "Sample");
    assert!(h.host.widget.value().is_empty());
    input(&mut h, 7, "Escape", 0);
    assert!(h.caret().is_none());
}

#[test]
fn portable_clipboard_roundtrip_does_not_require_an_os_provider() {
    let mut h = mount(TextEditor::new(), 200.);
    tap(&mut h, Point::new(30., 30.));
    input(&mut h, 23, "Map 🗺", 0);
    input(&mut h, 7, "a", 2);
    input(&mut h, 24, "", 0);
    assert_eq!(h.copied(), "Map 🗺".as_bytes());
    input(&mut h, 25, "", 0);
    assert_eq!(h.copied(), "Map 🗺".as_bytes());
    assert!(h.host.widget.value().is_empty());
}

#[test]
fn drag_and_browse_work_through_normalized_pointer_events() {
    let mut h = mount(
        DragList::new([DragItem::new("a", "One"), DragItem::new("b", "Two")]),
        200.,
    );
    let children = h.host.layout().children;
    let a = children[0].bounds.center();
    let b = children[1].bounds.center();
    for (k, p) in [(2, a), (1, b), (3, b)] {
        h.event(k, p.x, p.y, 0., 0., 0);
    }
    assert_eq!(h.host.widget.take_reordered(), Some((0, 1)));
    let mut drop = mount(DropZone::new("Import").with_browse(true), 110.);
    tap(&mut drop, Point::new(110., 55.));
    assert!(drop.host.widget.take_browse_requested());
}

#[test]
fn portable_range_actions_use_the_exported_node_id() {
    let mut h = mount(Slider::new(0., 10., 3.).with_step(1.), 44.);
    let tree = ipc::parse_json(std::str::from_utf8(h.access()).unwrap()).unwrap();
    let id = tree.as_array().unwrap()[0]
        .get("id")
        .unwrap()
        .as_f64()
        .unwrap() as f32;
    for (kind, value) in [(26, 4.), (27, 3.)] {
        assert_ne!(h.event(kind, 0., 0., id, 0., 0) & 1, 0);
        h.frame();
        assert_eq!(h.host.widget.value(), value);
    }
}

#[test]
fn vector_program_produces_a_portable_image_record() {
    use rusty_gui::graphics::{CanvasProgram, Fill, Frame, PathBuilder, VectorCanvas};
    struct DotProgram;
    impl CanvasProgram for DotProgram {
        type State = ();
        fn draw(&self, _: &(), frame: &mut Frame, theme: &Theme, r: Rect) {
            let path = PathBuilder::new()
                .circle(r.center(), theme.spacing.s4)
                .build();
            frame.fill(&path, Fill::new(theme.palette.text));
        }
    }
    let h = mount(VectorCanvas::new(DotProgram), 72.);
    // ABI v1 image primitive immediately after the scene preamble.
    assert_eq!(h.data().get(4..8), Some(6u32.to_le_bytes().as_slice()));
}
#[test]
fn a_question_nobody_answered_has_no_chosen_segment() {
    use rusty_gui::{platform::headless::HeadlessHost, prelude::*};
    let answer = shared(
        SegmentedControl::new(vec![
            SegmentOption::new("yes", "Yes"),
            SegmentOption::new("no", "No"),
        ])
        .without_selection(),
    );
    let root = WindowRoot::new(Column::new().push(answer.clone()));
    let mut host = HeadlessHost::new(root, Theme::default_dark(), 400, 200, 1., false);
    host.layout();
    assert_eq!(answer.borrow().selected(), None);
    host.click_on("Yes").unwrap();
    assert!(
        answer.borrow_mut().take_changed(),
        "the first can be chosen"
    );
    let mut again = SegmentedControl::new(vec![
        SegmentOption::new("yes", "Yes"),
        SegmentOption::new("no", "No"),
    ])
    .without_selection();
    std::mem::swap(&mut *answer.borrow_mut(), &mut again);
    host.layout();
    host.press_key(Key::Tab);
    host.press_key(Key::ArrowRight);
    assert_eq!(answer.borrow().selected(), Some("yes"));
}
