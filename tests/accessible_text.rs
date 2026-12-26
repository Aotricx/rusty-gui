//! Assistive technology edits text exactly as typing does.
use rusty_gui::accessibility::{AccessAction, AccessActionKind, AccessValue, AccessibilityNode};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::{
    CodeEditor, ComboBox, EventResponse, RichTextEditor, SearchField, SecureInput, TextBox,
    TextEditor, clipboard::MemoryClipboard, syntax::Lang,
};
use std::ops::Range;

/// A container written the way many applications write theirs: it routes events, and knows
/// nothing about accessibility actions.
struct Plain<W> {
    id: WidgetId,
    child: W,
    inside: bool,
    edits: usize,
}

impl<W: Widget> Plain<W> {
    fn new(child: W) -> Self {
        Self {
            id: WidgetId::next(),
            child,
            inside: false,
            edits: 0,
        }
    }
}

impl<W: Widget> Widget for Plain<W> {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.child.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let ctx = self.context(ctx);
        let child = self.child.layout(
            Rect {
                y: r.y + 40.,
                height: 120.,
                ..r
            },
            &ctx,
        );
        LayoutNode::new(self.id, "Plain", WidgetRole::Container, r).with_children(vec![child])
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.child.paint(canvas, &self.context(ctx));
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(&self.context(ctx))
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let response = self.child.handle_event(event, &self.context(ctx));
        if response.request_focus {
            self.inside = true;
        }
        if matches!(event, Event::TextInput(_)) && response.handled {
            self.edits += 1;
        }
        response
    }
}

impl<W: Widget> Plain<W> {
    fn context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: (ctx.is_focused(self.id) && self.inside).then_some(self.child.id()),
            ..*ctx
        }
    }
}

fn host<W: Widget>(widget: W) -> HeadlessHost<W> {
    let mut h = HeadlessHost::new(widget, Theme::default_dark(), 480, 320, 1., false);
    h.layout();
    h
}

fn node<W: Widget>(h: &mut HeadlessHost<W>, id: WidgetId) -> AccessibilityNode {
    h.accessibility_tree().find(id).expect("node").clone()
}

fn text<W: Widget>(h: &mut HeadlessHost<W>, id: WidgetId) -> String {
    match node(h, id).value {
        Some(AccessValue::Text(t)) => t,
        other => panic!("{other:?}"),
    }
}

fn insert<W: Widget>(h: &mut HeadlessHost<W>, id: WidgetId, text: &str) -> bool {
    h.perform_accessibility_action(id, &AccessAction::SetSelectedText(text.into()))
        .handled
}

fn select<W: Widget>(h: &mut HeadlessHost<W>, id: WidgetId, range: Range<usize>) -> bool {
    h.perform_accessibility_action(id, &AccessAction::SetTextSelection(range))
        .handled
}

fn replace<W: Widget>(h: &mut HeadlessHost<W>, id: WidgetId, text: &str) -> bool {
    h.perform_accessibility_action(id, &AccessAction::SetValueText(text.into()))
        .handled
}

fn undo<W: Widget>(h: &mut HeadlessHost<W>) {
    h.dispatch(&Event::KeyDown {
        keypad: false,
        key: Key::Character('z'),
        modifiers: Modifiers {
            meta: cfg!(target_os = "macos"),
            ctrl: !cfg!(target_os = "macos"),
            ..Modifiers::default()
        },
    });
}

/// Selecting, typing over it, typing at the caret, replacing everything and undoing each.
fn edits_like_typing<W: Widget>(widget: W, id: WidgetId) {
    let mut h = host(widget);
    assert_eq!(text(&mut h, id), "one two");
    let actions = node(&mut h, id).actions;
    for kind in [
        AccessActionKind::SetValue,
        AccessActionKind::SetSelectedText,
        AccessActionKind::SetTextSelection,
    ] {
        assert!(actions.contains(&kind), "{kind:?} is not offered");
    }
    assert!(select(&mut h, id, 4..7));
    assert_eq!(node(&mut h, id).text_selection, Some(4..7));
    assert!(insert(&mut h, id, "2 ünd"));
    assert_eq!(text(&mut h, id), "one 2 ünd");
    assert_eq!(node(&mut h, id).text_selection, Some(10..10));
    assert!(insert(&mut h, id, " more"));
    assert_eq!(text(&mut h, id), "one 2 ünd more");
    assert!(select(&mut h, id, 0..3));
    assert!(insert(&mut h, id, ""));
    assert_eq!(text(&mut h, id), " 2 ünd more");
    assert!(replace(&mut h, id, "all new"));
    assert_eq!(text(&mut h, id), "all new");
    for before in [" 2 ünd more", "one 2 ünd more", "one 2 ünd", "one two"] {
        undo(&mut h);
        assert_eq!(text(&mut h, id), before);
    }
    // A range past the end, or inside a character, stops at the nearest place that exists.
    assert!(replace(&mut h, id, "é"));
    assert!(select(&mut h, id, 1..99));
    assert_eq!(node(&mut h, id).text_selection, Some(0..2));
    assert!(replace(&mut h, id, ""));
    assert_eq!(text(&mut h, id), "");
}

#[test]
fn a_text_box_is_edited_like_typing() {
    let field = TextBox::new().with_value("one two");
    let id = field.id();
    edits_like_typing(field, id);
}

#[test]
fn a_text_editor_is_edited_like_typing() {
    let field = TextEditor::new().with_value("one two");
    let id = field.id();
    edits_like_typing(field, id);
}

#[test]
fn a_code_editor_is_edited_like_typing() {
    let field = CodeEditor::new("one two", Lang::Plain);
    let id = field.id();
    edits_like_typing(field, id);
}

#[test]
fn a_rich_text_editor_is_edited_like_typing() {
    let mut field = RichTextEditor::new();
    field.set_markdown("one two");
    let id = field.id();
    edits_like_typing(field, id);
}

#[test]
fn a_search_field_is_edited_like_typing_and_reports_it() {
    let mut field = SearchField::new();
    field.set_value("one two");
    let id = field.id();
    edits_like_typing(field, id);
    let mut h = host(SearchField::new());
    let id = h.widget.id();
    assert!(insert(&mut h, id, "a"));
    assert!(h.widget.take_changed());
    assert!(replace(&mut h, id, "b"));
    assert!(h.widget.take_changed());
}

#[test]
fn a_combo_box_filters_what_is_set() {
    let mut h = host(ComboBox::new(["Ada", "Grace", "Alan"].map(String::from)));
    let id = h.widget.id();
    assert!(insert(&mut h, id, "gr"));
    assert_eq!(h.widget.query(), "gr");
    assert_eq!(h.widget.matches(), [1]);
    assert!(h.widget.is_open());
}

#[test]
fn a_field_in_a_container_that_only_routes_events_is_edited_too() {
    fn check<W: Widget>(child: W) {
        let id = child.id();
        let mut h = host(Plain::new(child));
        assert!(select(&mut h, id, 0..3));
        assert!(insert(&mut h, id, "1"));
        assert_eq!(text(&mut h, id), "1 two");
        assert!(replace(&mut h, id, "new"));
        assert_eq!(text(&mut h, id), "new");
        // The container saw every one of them, as it does when someone types.
        assert_eq!(h.widget.edits, 3);
        assert!(h.focused.is_some());
        h.dispatch(&Event::TextInput("!".into()));
        assert_eq!(text(&mut h, id), "new!");
    }
    check(TextBox::new().with_value("one two"));
    check(TextEditor::new().with_value("one two"));
    check(CodeEditor::new("one two", Lang::Plain));
    let mut search = SearchField::new();
    search.set_value("one two");
    check(search);
}

#[test]
fn the_caret_stays_put_when_a_container_has_to_be_clicked() {
    // The field is reached with a click in its middle, which must not move the caret first.
    let field = TextBox::new().with_value("one two");
    let id = field.id();
    let mut h = host(Plain::new(field));
    h.widget.child.set_caret(3);
    h.layout();
    assert!(insert(&mut h, id, "!"));
    assert_eq!(text(&mut h, id), "one! two");
}

#[test]
fn a_screen_reader_puts_the_keyboard_into_a_field_and_presses_no_button() {
    let field = TextBox::new().with_value("one two");
    let id = field.id();
    let mut h = host(Plain::new(field));
    h.widget.child.set_caret(3);
    h.layout();
    for _ in 0..2 {
        h.perform_accessibility_action(id, &AccessAction::Focus);
        assert_eq!(h.accessibility_tree().focused().map(|n| n.id), Some(id));
        assert_eq!(node(&mut h, id).text_selection, Some(3..3));
    }
    h.dispatch(&Event::TextInput("!".into()));
    assert_eq!(text(&mut h, id), "one! two");

    let mut h = host(Plain::new(rusty_gui::Button::new("Delete")));
    let id = h.widget.child.id();
    h.perform_accessibility_action(id, &AccessAction::Focus);
    assert!(!h.widget.child.was_clicked());
}

#[test]
fn a_window_in_the_background_takes_the_text() {
    let field = TextBox::new().with_value("one");
    let id = field.id();
    let mut h = host(Plain::new(field));
    h.dispatch(&Event::FocusLost);
    assert!(insert(&mut h, id, " two"));
    assert!(insert(&mut h, id, " three"));
    assert_eq!(text(&mut h, id), "one two three");
    // Input from the keyboard still goes to the front window alone.
    h.dispatch(&Event::TextInput("x".into()));
    assert_eq!(text(&mut h, id), "one two three");
    // The field that was typed into has the focus when the window comes back.
    h.dispatch(&Event::FocusGained);
    h.dispatch(&Event::TextInput("!".into()));
    assert_eq!(text(&mut h, id), "one two three!");
}

#[test]
fn single_line_fields_drop_line_breaks_as_typing_does() {
    let mut h = host(TextBox::new());
    let id = h.widget.id();
    assert!(insert(&mut h, id, "a\nb\u{7}"));
    assert_eq!(text(&mut h, id), "ab");
    assert!(replace(&mut h, id, "c\r\nd"));
    assert_eq!(text(&mut h, id), "cd");
    let mut h = host(TextEditor::new());
    let id = h.widget.id();
    assert!(insert(&mut h, id, "a\nb"));
    assert_eq!(text(&mut h, id), "a\nb");
}

#[test]
fn a_code_editor_treats_it_as_an_edit() {
    let mut h = host(CodeEditor::new("", Lang::Rust));
    let id = h.widget.id();
    assert!(insert(&mut h, id, "("));
    assert_eq!(
        h.widget.text(),
        "()",
        "brackets close as they do for typing"
    );
    assert!(h.widget.take_changed());
    assert!(select(&mut h, id, 0..2));
    assert!(!h.widget.take_changed(), "selecting is not a change");
}

#[test]
fn a_large_document_is_edited_where_it_shows() {
    let source: String = (0..9000).map(|i| format!("line {i:05}\n")).collect();
    let mut h = host(CodeEditor::new(source.clone(), Lang::Plain));
    let id = h.widget.id();
    h.widget.goto_line(4000);
    h.layout();
    let shown = node(&mut h, id);
    let excerpt = text(&mut h, id);
    assert!(excerpt.len() <= 4096);
    assert!(
        !shown.supports(AccessActionKind::SetValue),
        "it is not the whole text"
    );
    assert!(!replace(&mut h, id, "gone"));
    assert_eq!(h.widget.text(), source);
    let at = excerpt.find("line 04000").expect("on screen");
    assert!(select(&mut h, id, at..at + 4));
    assert!(insert(&mut h, id, "row"));
    assert_eq!(
        h.widget.text(),
        source.replacen("line 04000", "row 04000", 1)
    );
}

#[test]
fn read_only_and_disabled_fields_refuse() {
    let editing = [
        AccessActionKind::SetValue,
        AccessActionKind::SetSelectedText,
    ];
    let mut h = host(CodeEditor::new("fn main", Lang::Rust).read_only(true));
    let id = h.widget.id();
    let n = node(&mut h, id);
    assert!(editing.iter().all(|&k| !n.supports(k)));
    assert!(!insert(&mut h, id, "x"));
    assert!(!replace(&mut h, id, "x"));
    assert_eq!(h.widget.text(), "fn main");
    assert!(
        select(&mut h, id, 0..2),
        "it can still be selected and copied"
    );
    assert_eq!(node(&mut h, id).text_selection, Some(0..2));

    fn refuses<W: Widget>(widget: W, id: WidgetId) {
        let mut h = host(widget);
        let n = node(&mut h, id);
        assert!(!n.supports(AccessActionKind::SetSelectedText));
        assert!(!insert(&mut h, id, "x"));
        assert!(!replace(&mut h, id, "x"));
        assert!(!select(&mut h, id, 0..1));
        assert_eq!(text(&mut h, id), "kept");
    }
    let mut field = TextBox::new().with_value("kept");
    field.set_disabled(true);
    let id = field.id();
    refuses(field.clone(), id);
    refuses(Plain::new(field), id);
    let mut search = SearchField::new().with_value("kept");
    search.set_disabled(true);
    let id = search.id();
    refuses(search, id);
    let mut rich = RichTextEditor::new();
    rich.set_markdown("kept");
    rich.set_disabled(true);
    let id = rich.id();
    refuses(rich, id);
}

#[test]
fn a_secret_can_be_entered_and_never_read() {
    fn check<W: Widget>(widget: W, id: WidgetId, secret: impl Fn(&W) -> String) {
        let mut h = host(widget);
        assert!(insert(&mut h, id, "hunter"));
        assert!(insert(&mut h, id, "2\n"));
        assert_eq!(secret(&h.widget), "hunter2");
        assert!(
            !select(&mut h, id, 0..3),
            "a range would measure the secret"
        );
        let tree = format!("{:?}", h.accessibility_tree());
        assert!(!tree.contains("hunter"));
        let n = node(&mut h, id);
        assert!(n.states.protected);
        assert_eq!((n.value, n.text_selection), (None, None));
        assert!(replace(&mut h, id, "other"));
        assert_eq!(secret(&h.widget), "other");
    }
    let field = || SecureInput::new("API key").with_clipboard(MemoryClipboard::new());
    let secure = field();
    let id = secure.id();
    check(secure, id, |w| w.value().to_owned());
    let secure = field();
    let id = secure.id();
    check(Plain::new(secure), id, |w| w.child.value().to_owned());

    let mut h = host(field().with_disabled(true));
    let id = h.widget.id();
    assert!(!insert(&mut h, id, "x"));
    assert!(!replace(&mut h, id, "x"));
    assert!(h.widget.is_empty());
}

#[test]
fn text_only_goes_to_the_field_it_was_aimed_at() {
    let button = Button::new("Save");
    let id = button.id();
    let mut h = host(button);
    assert!(!insert(&mut h, id, "x"));
    assert!(!h.widget.was_clicked());
    let (first, second) = (TextBox::new(), TextBox::new());
    let (a, b) = (first.id(), second.id());
    let mut h = host(Column::new().push(first).push(second));
    assert!(insert(&mut h, a, "first"));
    assert!(insert(&mut h, b, "second"));
    assert!(insert(&mut h, a, "!"));
    assert_eq!(
        (text(&mut h, a), text(&mut h, b)),
        ("first!".into(), "second".into())
    );
}

#[test]
fn the_editor_has_the_focus_and_not_the_container_around_it() {
    fn check<W: Widget>(child: W) {
        let id = child.id();
        let mut h = host(Plain::new(child));
        assert_eq!(h.accessibility_tree().focused().map(|n| n.id), None);
        insert(&mut h, id, "a");
        assert_eq!(h.accessibility_tree().focused().map(|n| n.id), Some(id));
    }
    check(TextBox::new());
    check(TextEditor::new());
    check(SearchField::new());
    check(CodeEditor::new("", Lang::Plain));
    check(RichTextEditor::new());
    check(SecureInput::new("API key").with_clipboard(MemoryClipboard::new()));
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use rusty_gui::platform::macos_accessibility::{
        node_subrole, selector_allowed, text_and_selection, text_bytes,
    };

    #[test]
    fn native_ranges_count_utf16_and_stop_at_the_text() {
        let text = "a😀é";
        assert_eq!(text_bytes(text, 1..3), 1..5);
        assert_eq!(text_bytes(text, 3..4), 5..7);
        assert_eq!(text_bytes(text, 2..99), 1..7, "half a pair moves back");
        assert_eq!(text_bytes(text, 50..60), 7..7);
        let mut h = host(TextBox::new().with_value(text));
        let id = h.widget.id();
        select(&mut h, id, 1..5);
        assert_eq!(text_and_selection(&node(&mut h, id)), Some((text, 1..3)));
    }

    #[test]
    fn text_attributes_are_offered_where_they_work() {
        let writes = [
            "setAccessibilityValue:",
            "setAccessibilitySelectedText:",
            "setAccessibilitySelectedTextRange:",
        ];
        let allowed = |n: &AccessibilityNode| writes.map(|s| selector_allowed(s, &n.actions));
        let mut h = host(TextBox::new());
        let id = h.widget.id();
        assert_eq!(allowed(&node(&mut h, id)), [true; 3]);
        let mut h = host(CodeEditor::new("a", Lang::Plain).read_only(true));
        let id = h.widget.id();
        let n = node(&mut h, id);
        assert_eq!(allowed(&n), [false, false, true]);
        assert!(selector_allowed("accessibilitySelectedText", &n.actions));
        let mut h = host(SecureInput::new("API key").with_clipboard(MemoryClipboard::new()));
        let id = h.widget.id();
        insert(&mut h, id, "secret");
        let n = node(&mut h, id);
        assert_eq!(allowed(&n), [true, true, false]);
        assert_eq!(node_subrole(&n), Some("AXSecureTextField"));
        assert_eq!(text_and_selection(&n), None);
        for read in [
            "accessibilitySelectedTextRange",
            "accessibilityNumberOfCharacters",
            "accessibilityStringForRange:",
        ] {
            assert!(!selector_allowed(read, &n.actions), "{read}");
        }
        let mut h = host(Button::new("Save"));
        let id = h.widget.id();
        let n = node(&mut h, id);
        assert_eq!(allowed(&n), [false; 3]);
        assert!(!selector_allowed("accessibilitySelectedText", &n.actions));
    }
}
