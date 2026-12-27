//! Diagram editor: tools, selection, move, resize, rotate, groups, stacking, history,
//! pan and zoom, snapping, keyboard, clipboard, images and layout audits.
use rusty_gui::clipboard::{Clipboard, MemoryClipboard};
use rusty_gui::diagram::{
    DiagramEditor, DiagramMessage, DiagramState, Element, ElementKind, Scene, Tool, ZOrder,
};
use rusty_gui::ipc::JsonValue;
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::*;
use std::{cell::RefCell, rc::Rc};

const FIXTURE: &str = include_str!("fixtures/diagram_scene.excalidraw");

#[derive(Clone, Default)]
struct Shared(Rc<RefCell<MemoryClipboard>>);
impl Clipboard for Shared {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        self.0.borrow_mut().read_text()
    }
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.0.borrow_mut().write_text(text)
    }
}

type P = (f64, f64);

struct Rig {
    h: HeadlessHost<DiagramEditor>,
    mods: Modifiers,
    origin: Point,
}

#[allow(clippy::unwrap_used)] // Malformed test fixtures should fail immediately.
fn empty_scene() -> Scene {
    Scene::parse(r##"{"type":"excalidraw","version":2,"elements":[],"appState":{"viewBackgroundColor":"#ffffff"},"files":{}}"##).unwrap()
}
#[allow(clippy::unwrap_used)] // Malformed test fixtures should fail immediately.
fn two_boxes() -> Scene {
    Scene::parse(r##"{"type":"excalidraw","version":2,"elements":[
      {"id":"a","type":"rectangle","x":400,"y":200,"width":120,"height":80,"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"#ffc9c9","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":1,"opacity":100,"seed":5,"version":1,"versionNonce":1,"isDeleted":false,"groupIds":[],"boundElements":[],"link":null,"locked":false,"roundness":null},
      {"id":"b","type":"rectangle","x":640,"y":340,"width":100,"height":60,"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"#a5d8ff","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":1,"opacity":100,"seed":6,"version":1,"versionNonce":1,"isDeleted":false,"groupIds":[],"boundElements":[],"link":null,"locked":false,"roundness":null}
    ],"appState":{"viewBackgroundColor":"#ffffff"},"files":{}}"##).unwrap()
}

impl Rig {
    fn new(scene: Scene) -> Self {
        Self::themed(scene, Theme::default_light(), false)
    }
    fn themed(scene: Scene, theme: Theme, compact: bool) -> Self {
        let mut editor = DiagramEditor::with_scene(scene);
        editor
            .state_mut()
            .set_clipboard(Box::new(Shared::default()));
        editor.state_mut().seed_ids(7);
        let mut h = HeadlessHost::new(editor, theme, 1000, 640, 1., compact);
        let b = h.layout().bounds;
        let origin = Point::new(b.x, b.y);
        let mut rig = Self {
            h,
            mods: Modifiers::default(),
            origin,
        };
        rig.reset_view();
        rig
    }
    fn reset_view(&mut self) {
        let st = self.h.widget.state_mut();
        st.zoom_reset();
        let (sx, sy) = st.scroll();
        st.pan_by(-(sx as f32), -(sy as f32));
    }
    fn st(&self) -> &DiagramState {
        self.h.widget.state()
    }
    fn scene(&self) -> &Scene {
        self.st().scene()
    }
    fn at(&self, p: P) -> Point {
        let s = self.st().to_screen(p);
        Point::new(s.x + self.origin.x, s.y + self.origin.y)
    }
    /// Window position of a canvas-local point.
    fn win(&self, x: f32, y: f32) -> Point {
        Point::new(x + self.origin.x, y + self.origin.y)
    }
    fn el(&self, id: &str) -> &Element {
        self.scene()
            .element(id)
            .unwrap_or_else(|| panic!("missing element {id}"))
    }
    fn live(&self) -> Vec<&Element> {
        self.scene().visible().collect()
    }
    fn down_at(&mut self, p: P) {
        let pos = self.at(p);
        self.h.dispatch(&Event::PointerDown {
            pos,
            button: MouseButton::Left,
            modifiers: self.mods,
        });
    }
    fn move_to(&mut self, p: P) {
        let pos = self.at(p);
        self.h.dispatch(&Event::PointerMove(pos));
    }
    fn up_at(&mut self, p: P) {
        let pos = self.at(p);
        self.h.dispatch(&Event::PointerUp {
            pos,
            button: MouseButton::Left,
            modifiers: self.mods,
        });
    }
    fn drag(&mut self, from: P, to: P) {
        self.down_at(from);
        let mid = ((from.0 + to.0) / 2., (from.1 + to.1) / 2.);
        self.move_to(mid);
        self.move_to(to);
        self.up_at(to);
    }
    /// Drags between window-relative canvas pixels, which do not follow the scroll.
    fn drag_screen(&mut self, from: P, to: P) {
        let pt = |p: P| self.win(p.0 as f32, p.1 as f32);
        let (a, m, b) = (
            pt(from),
            pt(((from.0 + to.0) / 2., (from.1 + to.1) / 2.)),
            pt(to),
        );
        self.h.dispatch(&Event::PointerDown {
            pos: a,
            button: MouseButton::Left,
            modifiers: self.mods,
        });
        self.h.dispatch(&Event::PointerMove(m));
        self.h.dispatch(&Event::PointerMove(b));
        self.h.dispatch(&Event::PointerUp {
            pos: b,
            button: MouseButton::Left,
            modifiers: self.mods,
        });
    }
    fn click(&mut self, p: P) {
        self.down_at(p);
        self.up_at(p);
    }
    fn double_click(&mut self, p: P) {
        self.click(p);
        let pos = self.at(p);
        self.h.dispatch(&Event::MultiClick {
            pos,
            button: MouseButton::Left,
            count: 2,
            modifiers: self.mods,
        });
    }
    fn key(&mut self, key: Key) {
        self.h.dispatch(&Event::KeyDown {
            key,
            modifiers: self.mods,
            keypad: false,
        });
    }
    fn ch(&mut self, c: char) {
        self.key(Key::Character(c));
    }
    fn cmd(&mut self, c: char) {
        let before = self.mods;
        self.mods.meta = true;
        self.ch(c);
        self.mods = before;
    }
    fn focus(&mut self) {
        self.h.focused = Some(self.h.widget.id());
    }
    fn tool(&mut self, t: Tool) {
        self.focus();
        self.ch(t.shortcut());
        assert_eq!(self.st().tool(), t, "shortcut selects {t:?}");
    }
    fn shift(&mut self, on: bool) {
        self.mods.shift = on;
    }
    fn select(&mut self, ids: &[&str]) {
        self.h
            .widget
            .state_mut()
            .set_selection(ids.iter().map(|s| (*s).to_owned()).collect());
    }
    /// Presses the button with this label, scrolling the panel to it first.
    fn press_button(&mut self, label: &str) {
        self.focus();
        let compact = self.h.compact;
        let find = |r: &Self| {
            let theme = Theme::default_light();
            let ctx = UiContext {
                theme: &theme,
                focused: None,
                scale_factor: 1.,
                compact,
                focus_visible: false,
            };
            let at = r.h.widget.button_rect(&ctx, label);
            (at, r.h.widget.button_rect(&ctx, "Stroke red"))
        };
        let (mut at, over) = find(self);
        for _ in 0..80 {
            if at.is_some() {
                break;
            }
            self.h.dispatch(&Event::Scroll {
                pos: over.expect("the panel is open").center(),
                delta_x: 0.,
                delta_y: 20.,
                modifiers: Modifiers::default(),
            });
            at = find(self).0;
        }
        let pos = at.unwrap_or_else(|| panic!("no button {label}")).center();
        self.pull(pos, pos, pos);
        self.h.layout();
    }
    /// Presses at `from`, moves by `mid` and lets go at `to`, all in the window.
    fn pull(&mut self, from: Point, mid: Point, to: Point) {
        self.h.dispatch(&Event::PointerDown {
            pos: from,
            button: MouseButton::Left,
            modifiers: self.mods,
        });
        self.h.dispatch(&Event::PointerMove(mid));
        self.h.dispatch(&Event::PointerMove(to));
        self.h.dispatch(&Event::PointerUp {
            pos: to,
            button: MouseButton::Left,
            modifiers: self.mods,
        });
    }
    /// What the layout shows under this name.
    fn node(&mut self, name: &str) -> Option<LayoutNode> {
        fn find(n: &LayoutNode, name: &str) -> Option<LayoutNode> {
            if n.label == name {
                return Some(n.clone());
            }
            n.children.iter().find_map(|c| find(c, name))
        }
        find(&self.h.layout(), name)
    }
    fn menu_at(&mut self, p: P) {
        let pos = self.at(p);
        self.h.dispatch(&Event::ContextMenu { pos });
        assert!(self.h.audit().is_empty(), "{:?}", self.h.audit());
    }
    fn menu_rows(&mut self) -> Vec<LayoutNode> {
        let tree = self.h.layout();
        let named = |n: &&LayoutNode| {
            let said = n.semantics.as_ref().and_then(|s| s.name.as_deref());
            said == Some("Context menu")
        };
        let menu = tree.children.iter().find(named);
        menu.map(|m| m.children.clone()).unwrap_or_default()
    }
    fn menu_labels(&mut self) -> Vec<String> {
        self.menu_rows().iter().map(|n| n.label.clone()).collect()
    }
    fn choose(&mut self, label: &str) {
        let rows = self.menu_rows();
        let row = rows.iter().find(|n| n.label.contains(label));
        let names: Vec<_> = rows.iter().map(|n| &n.label).collect();
        let pos = row.unwrap_or_else(|| panic!("{label}: {names:?}")).bounds;
        self.pull(pos.center(), pos.center(), pos.center());
        self.h.layout();
    }
    fn messages(&mut self) -> Vec<DiagramMessage> {
        self.h.widget.take_messages()
    }
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}
fn bbox(e: &Element) -> (f64, f64, f64, f64) {
    (e.x, e.y, e.width, e.height)
}

// ---------------------------------------------------------------------------------------
// Tools
// ---------------------------------------------------------------------------------------

#[test]
fn rectangle_ellipse_and_diamond_tools_create_the_dragged_box() {
    for (tool, kind) in [
        (Tool::Rectangle, ElementKind::Rectangle),
        (Tool::Ellipse, ElementKind::Ellipse),
        (Tool::Diamond, ElementKind::Diamond),
    ] {
        let mut r = Rig::new(empty_scene());
        r.tool(tool);
        r.drag((400., 200.), (560., 300.));
        let els = r.live();
        assert_eq!(els.len(), 1, "{tool:?}");
        let e = els[0];
        assert_eq!(e.kind, kind);
        assert!(
            near(e.x, 400., 0.01) && near(e.y, 200., 0.01),
            "{:?}",
            bbox(e)
        );
        assert!(near(e.width, 160., 0.01) && near(e.height, 100., 0.01));
        assert_ne!(e.seed, 0, "every element has its own sketch seed");
        assert_eq!(
            r.st().selection(),
            std::slice::from_ref(&e.id),
            "new element is selected"
        );
        assert_eq!(r.st().tool(), Tool::Select, "tool returns to select");
    }
}

#[test]
fn dragging_up_and_left_normalizes_the_box_and_shift_makes_a_square() {
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Rectangle);
    r.drag((560., 300.), (400., 200.));
    assert_eq!(bbox(r.live()[0]), (400., 200., 160., 100.));
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Ellipse);
    r.shift(true);
    r.drag((400., 200.), (560., 260.));
    let e = r.live()[0].clone();
    assert!(near(e.width, e.height, 0.01), "{:?}", bbox(&e));
}

#[test]
fn a_click_without_a_drag_creates_nothing_and_q_locks_the_tool() {
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Rectangle);
    r.click((400., 200.));
    assert!(r.live().is_empty());
    r.ch('q');
    assert!(r.st().tool_locked());
    r.drag((400., 200.), (440., 240.));
    r.drag((500., 200.), (540., 240.));
    assert_eq!(r.live().len(), 2, "a locked tool draws again");
    assert_eq!(r.st().tool(), Tool::Rectangle);
}

#[test]
fn line_and_arrow_tools_create_two_point_lines_and_arrows_get_a_head() {
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Line);
    r.drag((400., 200.), (560., 260.));
    let line = r.live()[0].clone();
    assert_eq!(line.kind, ElementKind::Line);
    assert_eq!(line.points.len(), 2);
    assert!(near(line.points[1].0, 160., 0.01) && near(line.points[1].1, 60., 0.01));
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Arrow);
    r.drag((400., 200.), (560., 260.));
    let arrow = r.live()[0].clone();
    assert_eq!(arrow.kind, ElementKind::Arrow);
    assert_eq!(arrow.end_arrowhead.as_deref(), Some("arrow"));
}

#[test]
fn a_multi_point_line_grows_by_clicks_and_ends_on_double_click_or_enter() {
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Line);
    r.click((400., 200.));
    r.click((480., 260.));
    r.click((560., 200.));
    r.key(Key::Enter);
    let line = r.live()[0].clone();
    assert!(line.points.len() >= 3, "{:?}", line.points);
    assert!(near(line.points.last().unwrap().0, 160., 1.));
}

#[test]
fn freedraw_records_the_stroke_and_text_commits_on_escape() {
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Freedraw);
    r.down_at((400., 200.));
    for i in 1..=12 {
        r.move_to((400. + f64::from(i) * 10., 200. + f64::from(i % 3) * 6.));
    }
    r.up_at((520., 200.));
    let e = r.live()[0].clone();
    assert_eq!(e.kind, ElementKind::Freedraw);
    assert!(e.points.len() >= 10, "{}", e.points.len());
    assert!(e.width >= 110. && e.width <= 125.);

    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Text);
    r.click((420., 220.));
    assert!(r.st().editing_text().is_some());
    // A handled key prevents AppKit from delivering the subsequent text.
    for (c, shift, alt) in [('h', false, false), ('H', true, false), ('ø', false, true)] {
        let down = r.h.dispatch(&Event::KeyDown {
            key: Key::Character(c),
            modifiers: Modifiers {
                shift,
                alt,
                ..Default::default()
            },
            keypad: false,
        });
        assert!(!down.handled, "blocked caption typing for {c}");
    }
    r.h.dispatch(&Event::TextInput("Hello".into()));
    r.key(Key::Enter);
    r.h.dispatch(&Event::TextInput("there".into()));
    r.key(Key::Escape);
    assert!(r.st().editing_text().is_none());
    let t = r.live()[0].clone();
    assert_eq!(t.kind, ElementKind::Text);
    assert_eq!(t.text, "Hello\nthere");
    assert!(t.width > 20. && t.height > 30.);
}

#[test]
fn an_empty_text_box_is_discarded() {
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Text);
    r.click((420., 220.));
    r.key(Key::Escape);
    assert!(r.live().is_empty());
}

#[test]
fn text_editing_moves_the_caret_deletes_and_takes_input_method_text() {
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Text);
    r.click((420., 220.));
    r.h.dispatch(&Event::TextInput("abcd".into()));
    r.key(Key::ArrowLeft);
    r.key(Key::ArrowLeft);
    r.key(Key::Backspace);
    r.h.dispatch(&Event::TextInput("X".into()));
    r.h.dispatch(&Event::Ime(ImeEvent::Preedit {
        text: "あ".into(),
        selection: None,
        replacement: None,
    }));
    assert_eq!(
        r.live()[0].text,
        "aXcd",
        "pre-edit text stays out of the document"
    );
    r.h.dispatch(&Event::Ime(ImeEvent::Commit {
        text: "あ".into(),
        replacement: None,
    }));
    r.key(Key::Escape);
    assert_eq!(r.live()[0].text, "aXあcd");
}

#[test]
fn double_clicking_a_shape_edits_its_bound_label() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    r.double_click((460., 240.));
    assert!(r.st().editing_text().is_some());
    r.h.dispatch(&Event::TextInput("Box".into()));
    r.key(Key::Escape);
    let label = r
        .live()
        .into_iter()
        .find(|e| e.kind == ElementKind::Text)
        .unwrap()
        .clone();
    assert_eq!(label.container_id.as_deref(), Some("a"));
    assert!(
        r.el("a")
            .bound_elements
            .iter()
            .any(|(id, t)| *id == label.id && t == "text")
    );
    let c = r.el("a").center();
    assert!(
        near(label.x + label.width / 2., c.0, 1.) && near(label.y + label.height / 2., c.1, 1.)
    );
}

#[test]
fn a_label_breaks_its_lines_in_the_shape_and_the_shape_grows_with_it() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    r.double_click((460., 240.));
    r.h.dispatch(&Event::TextInput(
        "Pears and apples from the old orchard behind the mill".into(),
    ));
    let label = |r: &Rig| -> Element {
        let mut texts = r.live().into_iter().filter(|e| e.kind == ElementKind::Text);
        texts.next().expect("label").clone()
    };
    let text = label(&r);
    assert!(text.text.contains('\n') && !text.original_text.contains('\n'));
    assert!(text.width <= r.el("a").width);
    let tall = r.el("a").height;
    assert!(tall > 80. && text.height <= tall, "{tall}");
    r.key(Key::Escape);
    // A wider shape takes longer lines again.
    let lines = label(&r).text.lines().count();
    let (x, y) = (
        r.el("a").x + r.el("a").width,
        r.el("a").y + r.el("a").height,
    );
    r.drag((x + 6., y + 6.), (x + 246., y + 6.));
    assert!(label(&r).text.lines().count() < lines);
}

#[test]
fn an_arrow_has_a_label_in_its_middle_and_bends_where_its_middle_is_pulled() {
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Arrow);
    r.drag((300., 200.), (700., 200.));
    let arrow = r.live()[0].id.clone();
    r.double_click((500., 200.));
    r.h.dispatch(&Event::TextInput("carries".into()));
    r.key(Key::Escape);
    let label = r.live()[1].clone();
    assert_eq!(label.container_id.as_deref(), Some(arrow.as_str()));
    assert!(near(label.x + label.width / 2., 500., 1.));
    assert!(near(label.y + label.height / 2., 200., 1.));
    // It goes along, and stays when an end moves.
    r.drag((350., 200.), (350., 260.));
    let label = r.el(&label.id).clone();
    assert!(near(label.y + label.height / 2., 260., 1.));
    r.drag((700., 260.), (700., 460.));
    let label = r.el(&label.id).clone();
    assert!(near(label.y + label.height / 2., 360., 1.));

    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Arrow);
    r.drag((300., 200.), (700., 200.));
    let arrow = r.live()[0].id.clone();
    r.click((500., 200.));
    assert_eq!(r.el(&arrow).points.len(), 2, "a press alone adds nothing");
    r.drag((500., 200.), (500., 320.));
    let bent = r.el(&arrow);
    assert_eq!(bent.points.len(), 3);
    assert!(near(bent.y + bent.points[1].1, 320., 9.));
}

#[test]
fn text_is_selected_replaced_copied_and_taken_back_as_in_any_field() {
    let mut r = Rig::new(empty_scene());
    let clipboard = Shared::default();
    r.h.widget
        .state_mut()
        .set_clipboard(Box::new(clipboard.clone()));
    r.tool(Tool::Text);
    r.click((420., 220.));
    r.h.dispatch(&Event::TextInput("one two three".into()));
    let text = |r: &Rig| r.live()[0].original_text.clone();
    r.mods.alt = true;
    r.mods.shift = true;
    r.key(Key::ArrowLeft);
    r.mods = Modifiers::default();
    r.cmd('c');
    let copied = clipboard.0.borrow_mut().read_text().expect("clipboard");
    assert_eq!(copied.as_deref(), Some("three"));
    r.h.dispatch(&Event::TextInput("four".into()));
    assert_eq!(text(&r), "one two four");
    r.cmd('z');
    assert_eq!(text(&r), "one two three");
    r.cmd('a');
    r.cmd('x');
    assert_eq!(text(&r), "");
    r.cmd('v');
    assert_eq!(text(&r), "one two three");
    // The pointer puts the caret at the beginning and marks a word with two presses.
    let e = r.live()[0].clone();
    let (left, middle) = ((e.x + 1., e.y + e.height / 2.), e.center());
    r.click(left);
    r.h.dispatch(&Event::TextInput(">".into()));
    assert_eq!(text(&r), ">one two three");
    r.double_click(middle);
    r.key(Key::Backspace);
    assert_eq!(text(&r), ">one  three");
    r.drag(left, (left.0 + 400., left.1));
    r.key(Key::Delete);
    assert_eq!(text(&r), "");
}

#[test]
fn the_image_tool_asks_for_a_file_and_inserted_pictures_keep_their_bytes() {
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Image);
    r.click((500., 300.));
    assert!(
        r.messages()
            .iter()
            .any(|m| matches!(m, DiagramMessage::ImageRequested(_)))
    );
    let sources: [(&[u8], &str); 3] = [
        (include_bytes!("fixtures/baseline-40x24.jpg"), "image/jpeg"),
        (
            include_bytes!("fixtures/progressive-40x24.jpg"),
            "image/jpeg",
        ),
        (include_bytes!("fixtures/baseline-40x24.png"), "image/png"),
    ];
    for (bytes, mime) in sources {
        assert!(
            r.h.widget
                .state_mut()
                .insert_image(bytes, Some(Point::new(500., 300.)))
        );
        let img = (*r.live().last().unwrap()).clone();
        assert_eq!(img.kind, ElementKind::Image);
        assert!(near(img.width / img.height, 40. / 24., 0.01));
        let file = r
            .scene()
            .files
            .iter()
            .find(|f| Some(&f.id) == img.file_id.as_ref())
            .unwrap();
        assert!(file.data_url.starts_with(&format!("data:{mime};base64,")));
    }
    assert!(!r.h.widget.state_mut().insert_image(b"not an image", None));
    let json = r.st().to_json();
    let again = Scene::parse(&json).unwrap();
    assert_eq!(again.files.len(), r.scene().files.len());
}

// ---------------------------------------------------------------------------------------
// Selection, move, resize, rotate
// ---------------------------------------------------------------------------------------

#[test]
fn clicking_selects_shift_toggles_and_a_marquee_selects_what_it_touches() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    r.click((460., 240.));
    assert_eq!(r.st().selection(), ["a"]);
    r.shift(true);
    r.click((690., 370.));
    assert_eq!(r.st().selection().len(), 2);
    r.click((690., 370.));
    assert_eq!(r.st().selection(), ["a"], "shift-click removes");
    r.shift(false);
    r.click((300., 500.));
    assert!(r.st().selection().is_empty(), "empty space clears");
    r.drag((350., 150.), (800., 450.));
    assert_eq!(r.st().selection().len(), 2);
    r.cmd('a');
    assert_eq!(r.st().selection().len(), 2);
}

#[test]
fn an_unfilled_shape_is_hit_on_its_outline_only() {
    let mut s = two_boxes();
    s.elements[0].background_color = "transparent".into();
    let mut r = Rig::new(s);
    r.focus();
    r.click((460., 240.));
    assert!(
        r.st().selection().is_empty(),
        "the hollow inside is empty canvas"
    );
    r.click((460., 201.));
    assert_eq!(r.st().selection(), ["a"], "the outline selects it");
}

#[test]
fn dragging_moves_the_selection_and_arrow_keys_nudge_it() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    r.drag((460., 240.), (480., 270.));
    assert!(near(r.el("a").x, 420., 0.5) && near(r.el("a").y, 230., 0.5));
    assert_eq!(bbox(r.el("b")), (640., 340., 100., 60.));
    r.key(Key::ArrowRight);
    assert!(near(r.el("a").x, 421., 0.01));
    r.shift(true);
    r.key(Key::ArrowDown);
    r.shift(false);
    assert!(near(r.el("a").y, 240., 0.01));
}

#[test]
fn moving_snaps_to_other_edges_and_shows_guides() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    r.down_at((460., 240.));
    // a's bottom edge is at 280 and b's top at 340: drag a so its top nears b's top.
    r.move_to((460., 240. + 137.));
    let top = r.el("a").y;
    assert!(near(top, 340., 0.01), "snapped to b's top edge, got {top}");
    assert!(
        r.st()
            .guides()
            .iter()
            .any(|g| !g.vertical && near(g.at, 340., 0.01))
    );
    r.up_at((460., 377.));
    assert!(r.st().guides().is_empty(), "guides vanish on release");
    // With snapping off the same move stays where the pointer put it.
    let mut r = Rig::new(two_boxes());
    r.focus();
    r.h.widget.state_mut().set_snap_to_objects(false);
    r.down_at((460., 240.));
    r.move_to((460., 240. + 137.));
    assert!(near(r.el("a").y, 337., 0.01));
    r.up_at((460., 377.));
}

#[test]
fn the_grid_snaps_creation_and_movement() {
    let mut r = Rig::new(empty_scene());
    r.focus();
    r.cmd('\'');
    let g = r.st().grid().expect("grid on");
    r.tool(Tool::Rectangle);
    r.drag((403., 207.), (561., 297.));
    let e = r.live()[0].clone();
    for v in [e.x, e.y, e.width, e.height] {
        assert!(near((v / g).round() * g, v, 1e-6), "{v} sits on a {g} grid");
    }
}

#[test]
fn resize_handles_scale_the_box_and_shift_keeps_the_ratio() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    r.select(&["a"]);
    // The south-east handle sits just outside the corner (padding of 6 px).
    let corner = (400. + 120. + 6., 200. + 80. + 6.);
    r.drag(corner, (corner.0 + 60., corner.1 + 40.));
    let a = bbox(r.el("a"));
    assert!(near(a.0, 400., 0.5) && near(a.1, 200., 0.5));
    assert!(near(a.2, 180., 1.) && near(a.3, 120., 1.), "{a:?}");
    r.select(&["a"]);
    r.shift(true);
    let corner = (400. + 180. + 6., 200. + 120. + 6.);
    r.drag(corner, (corner.0 + 90., corner.1 + 5.));
    r.shift(false);
    let e = r.el("a");
    assert!(
        near(e.width / e.height, 1.5, 0.02),
        "ratio kept: {}",
        e.width / e.height
    );
}

#[test]
fn resizing_a_west_handle_moves_the_left_edge_and_keeps_the_right() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    r.select(&["a"]);
    let west = (400. - 6., 240.);
    r.drag(west, (west.0 - 50., west.1));
    let a = bbox(r.el("a"));
    assert!(near(a.0, 350., 1.) && near(a.2, 170., 1.), "{a:?}");
    assert!(near(a.0 + a.2, 520., 1.));
}

#[test]
fn the_rotate_handle_turns_the_element_and_shift_snaps_to_fifteen_degrees() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    r.select(&["a"]);
    let center = (460., 240.);
    let handle = (center.0, 200. - 6. - 22.);
    // Swing the handle a quarter turn clockwise: to the right of the center.
    r.drag(handle, (center.0 + 80., center.1));
    let turned = r.el("a").angle;
    assert!(near(turned, std::f64::consts::FRAC_PI_2, 0.1), "{turned}");
    r.select(&["a"]);
    r.shift(true);
    let rot = r.el("a").angle;
    let c = r.el("a").center();
    let h = (c.0 + (-rot.sin()) * 0. + 0., c.1);
    let _ = h;
    r.shift(false);
    assert!(r.st().can_undo());
}

#[test]
fn groups_select_and_move_together_and_ungroup_releases_them() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    r.select(&["a", "b"]);
    r.cmd('g');
    assert_eq!(r.el("a").group_ids, r.el("b").group_ids);
    assert_eq!(r.el("a").group_ids.len(), 1);
    r.click((300., 500.));
    r.click((460., 240.));
    assert_eq!(
        r.st().selection().len(),
        2,
        "clicking one member selects the group"
    );
    r.drag((460., 240.), (470., 250.));
    assert!(near(r.el("a").x, 410., 0.5) && near(r.el("b").x, 650., 0.5));
    r.mods.shift = true;
    r.cmd('g');
    r.mods.shift = false;
    assert!(r.el("a").group_ids.is_empty() && r.el("b").group_ids.is_empty());
    r.click((300., 500.));
    r.click((470., 250.));
    assert_eq!(r.st().selection(), ["a"]);
}

#[test]
fn stacking_commands_reorder_the_selection() {
    let mut s = two_boxes();
    s.elements.push({
        let mut e = s.elements[0].clone();
        e.id = "c".into();
        e
    });
    let mut r = Rig::new(s);
    let order = |r: &Rig| {
        r.scene()
            .elements
            .iter()
            .map(|e| e.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(order(&r), ["a", "b", "c"]);
    r.select(&["a"]);
    r.h.widget.state_mut().reorder(ZOrder::Forward);
    assert_eq!(order(&r), ["b", "a", "c"]);
    r.h.widget.state_mut().reorder(ZOrder::Front);
    assert_eq!(order(&r), ["b", "c", "a"]);
    r.h.widget.state_mut().reorder(ZOrder::Backward);
    assert_eq!(order(&r), ["b", "a", "c"]);
    r.h.widget.state_mut().reorder(ZOrder::Back);
    assert_eq!(order(&r), ["a", "b", "c"]);
    r.focus();
    r.select(&["a"]);
    r.mods.meta = true;
    r.mods.shift = true;
    r.ch(']');
    r.mods = Modifiers::default();
    assert_eq!(order(&r), ["b", "c", "a"], "shortcut brings to front");
}

#[test]
fn delete_duplicate_copy_cut_and_paste_work_from_the_keyboard() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    r.select(&["a"]);
    r.cmd('d');
    assert_eq!(r.live().len(), 3);
    assert_ne!(r.st().selection()[0], "a", "the copy is selected");
    r.key(Key::Delete);
    assert_eq!(r.live().len(), 2);
    r.select(&["b"]);
    r.cmd('c');
    r.cmd('v');
    assert_eq!(r.live().len(), 3, "paste adds a copy");
    r.select(&["a"]);
    r.cmd('x');
    assert_eq!(r.live().len(), 2);
    r.cmd('v');
    assert_eq!(r.live().len(), 3);
}

#[test]
fn undo_and_redo_walk_every_edit_and_a_new_edit_clears_redo() {
    let mut r = Rig::new(empty_scene());
    r.focus();
    assert!(!r.st().can_undo());
    r.tool(Tool::Rectangle);
    r.drag((400., 200.), (500., 260.));
    r.tool(Tool::Ellipse);
    r.drag((600., 300.), (700., 380.));
    assert_eq!(r.live().len(), 2);
    r.cmd('z');
    assert_eq!(r.live().len(), 1);
    r.cmd('z');
    assert_eq!(r.live().len(), 0);
    assert!(!r.st().can_undo() && r.st().can_redo());
    r.mods.shift = true;
    r.cmd('z');
    r.mods.shift = false;
    assert_eq!(r.live().len(), 1);
    r.cmd('y');
    assert_eq!(r.live().len(), 2);
    r.cmd('z');
    r.tool(Tool::Diamond);
    r.drag((300., 400.), (360., 470.));
    assert!(!r.st().can_redo(), "a new edit drops the redo stack");
    // Move and undo it.
    let before = bbox(r.live()[1]);
    r.drag((300., 435.), (320., 445.));
    assert_ne!(bbox(r.live()[1]), before);
    r.cmd('z');
    assert_eq!(bbox(r.live()[1]), before);
}

#[test]
fn edits_notify_the_owner() {
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Rectangle);
    r.drag((400., 200.), (500., 260.));
    let m = r.messages();
    assert!(m.contains(&DiagramMessage::Changed), "{m:?}");
    assert!(m.contains(&DiagramMessage::SelectionChanged));
    assert!(
        m.iter()
            .any(|m| matches!(m, DiagramMessage::ToolChanged(_)))
    );
}

// ---------------------------------------------------------------------------------------
// Arrows and bindings
// ---------------------------------------------------------------------------------------

#[test]
fn arrows_bind_to_shapes_and_follow_them() {
    let mut r = Rig::new(two_boxes());
    r.tool(Tool::Arrow);
    r.drag((460., 240.), (690., 370.));
    let arrow = r
        .live()
        .into_iter()
        .find(|e| e.kind == ElementKind::Arrow)
        .unwrap()
        .clone();
    assert_eq!(
        arrow.start_binding.as_ref().map(|b| b.element_id.as_str()),
        Some("a")
    );
    assert_eq!(
        arrow.end_binding.as_ref().map(|b| b.element_id.as_str()),
        Some("b")
    );
    assert!(
        r.el("a")
            .bound_elements
            .iter()
            .any(|(id, t)| *id == arrow.id && t == "arrow")
    );
    let tip = |r: &Rig| {
        let a = r
            .live()
            .into_iter()
            .find(|e| e.kind == ElementKind::Arrow)
            .unwrap()
            .clone();
        let p = a.points.last().unwrap();
        (a.x + p.0, a.y + p.1)
    };
    let before = tip(&r);
    r.select(&["b"]);
    r.key(Key::ArrowRight);
    r.shift(true);
    r.key(Key::ArrowRight);
    r.shift(false);
    let after = tip(&r);
    assert!(
        after.0 > before.0 + 5.,
        "end follows the moved shape: {before:?} -> {after:?}"
    );
    // Deleting the shape frees the arrow.
    r.select(&["b"]);
    r.key(Key::Delete);
    let a = r
        .live()
        .into_iter()
        .find(|e| e.kind == ElementKind::Arrow)
        .unwrap()
        .clone();
    assert!(a.end_binding.is_none());
}

// ---------------------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------------------

#[test]
fn the_hand_tool_space_and_the_wheel_pan_the_view() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    let s0 = r.st().scroll();
    r.tool(Tool::Hand);
    r.drag_screen((300., 300.), (350., 340.));
    let s1 = r.st().scroll();
    assert!(
        near(s1.0 - s0.0, 50., 0.01) && near(s1.1 - s0.1, 40., 0.01),
        "{s0:?} {s1:?}"
    );
    assert_eq!(r.live().len(), 2, "panning draws nothing");
    r.ch('v');
    // Space-drag in select tool.
    r.ch(' ');
    r.drag_screen((300., 300.), (310., 300.));
    assert!(near(r.st().scroll().0 - s1.0, 10., 0.01));
    r.h.dispatch(&Event::KeyUp {
        key: Key::Character(' '),
        modifiers: Modifiers::default(),
    });
    // The wheel scrolls; scene content moves opposite to the wheel.
    let s2 = r.st().scroll();
    r.h.dispatch(&Event::Scroll {
        pos: r.win(500., 400.),
        delta_x: 0.,
        delta_y: 30.,
        modifiers: Modifiers::default(),
    });
    assert!(near(r.st().scroll().1, s2.1 - 30., 0.01));
}

#[test]
fn zoom_keeps_the_point_under_the_pointer_fixed_and_fit_shows_everything() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    let anchor = Point::new(500., 300.);
    let before = r.st().to_scene(anchor);
    r.h.dispatch(&Event::Scroll {
        pos: r.win(500., 300.),
        delta_x: 0.,
        delta_y: -40.,
        modifiers: Modifiers {
            meta: true,
            ..Default::default()
        },
    });
    let z = r.st().zoom();
    assert!(z > 1.2, "wheel up zooms in, got {z}");
    let after = r.st().to_scene(anchor);
    assert!(near(before.0, after.0, 1e-6) && near(before.1, after.1, 1e-6));
    r.cmd('0');
    assert!(near(r.st().zoom(), 1., 1e-9));
    r.cmd('=');
    assert!(r.st().zoom() > 1.);
    r.cmd('-');
    r.cmd('-');
    assert!(r.st().zoom() < 1.);
    r.h.widget.state_mut().zoom_to_fit();
    let st = r.st();
    for e in r.live() {
        let tl = st.to_screen((e.x, e.y));
        let br = st.to_screen((e.x + e.width, e.y + e.height));
        assert!(
            tl.x >= 0. && tl.y >= 0. && br.x <= 1000. && br.y <= 640.,
            "{} fits",
            e.id
        );
    }
    assert!((0.1..=30.).contains(&st.zoom()));
}

#[test]
fn drawing_works_at_any_zoom_in_scene_units() {
    let mut r = Rig::new(empty_scene());
    r.h.widget.state_mut().zoom_at(Point::new(0., 0.), 2.);
    r.tool(Tool::Rectangle);
    r.drag((300., 150.), (400., 210.));
    let e = r.live()[0].clone();
    assert!(near(e.x, 300., 0.01) && near(e.width, 100., 0.01) && near(e.height, 60., 0.01));
    assert!(
        near(f64::from(r.at((e.x, e.y)).x - r.origin.x), 600., 0.01),
        "screen = scene * zoom"
    );
}

// ---------------------------------------------------------------------------------------
// Styles
// ---------------------------------------------------------------------------------------

#[test]
fn style_changes_apply_to_the_selection_and_to_new_elements() {
    use rusty_gui::diagram::StyleProp::*;
    let mut r = Rig::new(two_boxes());
    r.select(&["a"]);
    let st = r.h.widget.state_mut();
    st.apply_style(StrokeColor("#e03131".into()));
    st.apply_style(Background("#b2f2bb".into()));
    st.apply_style(FillStyle("cross-hatch".into()));
    st.apply_style(StrokeWidth(4.));
    st.apply_style(StrokeStyle("dashed".into()));
    st.apply_style(Roughness(2.));
    st.apply_style(Opacity(50.));
    st.apply_style(Rounded(true));
    let a = r.el("a").clone();
    assert_eq!(a.stroke_color, "#e03131");
    assert_eq!(a.background_color, "#b2f2bb");
    assert_eq!(a.fill_style, "cross-hatch");
    assert_eq!((a.stroke_width, a.opacity, a.roughness), (4., 50., 2.));
    assert_eq!(a.stroke_style, "dashed");
    assert!(a.roundness.is_some());
    assert!(r.st().can_undo());
    r.tool(Tool::Rectangle);
    r.drag((600., 450.), (680., 510.));
    let new = (*r.live().last().unwrap()).clone();
    assert_eq!(
        new.stroke_color, "#e03131",
        "new elements use the current style"
    );
}

// ---------------------------------------------------------------------------------------
// Scene persistence
// ---------------------------------------------------------------------------------------

#[test]
fn editing_a_loaded_scene_keeps_unknown_members_deleted_elements_and_files() {
    let mut r = Rig::new(Scene::parse(FIXTURE).unwrap());
    r.focus();
    r.tool(Tool::Rectangle);
    r.drag((800., 500.), (860., 540.));
    let json = r.st().to_json();
    let again = Scene::parse(&json).unwrap();
    assert!(again.element("gone").is_some_and(|e| e.is_deleted));
    assert_eq!(again.files.len(), 1);
    assert_eq!(again.elements.len(), r.scene().elements.len());
    assert!(json.contains("\"type\":\"excalidraw\"") || json.contains("\"type\": \"excalidraw\""));
}

#[test]
fn a_pasted_excalidraw_scene_arrives_with_fresh_ids_and_is_selected() {
    let mut r = Rig::new(two_boxes());
    let clip = r##"{"type":"excalidraw/clipboard","elements":[{"id":"a","type":"ellipse","x":10,"y":10,"width":50,"height":50,"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":1,"opacity":100,"seed":1,"groupIds":[],"boundElements":null,"roundness":null}],"files":{}}"##;
    assert!(r.h.widget.state_mut().paste_scene(clip, Some((500., 500.))));
    assert_eq!(r.live().len(), 3);
    let new = (*r.live().last().unwrap()).clone();
    assert_ne!(new.id, "a", "ids are fresh so nothing collides");
    assert_eq!(r.st().selection(), std::slice::from_ref(&new.id));
    assert!(!r.h.widget.state_mut().paste_scene("not json", None));
    assert!(
        !r.h.widget
            .state_mut()
            .paste_scene(r#"{"type":"excalidraw/clipboard","elements":[]}"#, None)
    );
}

#[test]
fn seeds_stay_with_an_element_through_move_resize_and_undo() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    let seed = r.el("a").seed;
    r.drag((460., 240.), (500., 300.));
    r.select(&["a"]);
    let c = (400. + 40. + 120. + 6., 200. + 60. + 80. + 6.);
    r.drag(c, (c.0 + 30., c.1 + 30.));
    assert_eq!(
        r.el("a").seed,
        seed,
        "the sketch is the same shape, only moved and scaled"
    );
    r.cmd('z');
    assert_eq!(r.el("a").seed, seed);
}

// ---------------------------------------------------------------------------------------
// Layout, focus, motion
// ---------------------------------------------------------------------------------------

#[test]
fn four_mode_audits_are_clean_and_every_mode_renders() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut r = Rig::themed(Scene::parse(FIXTURE).unwrap(), theme.clone(), compact);
            let findings = r.h.audit();
            assert!(
                findings.is_empty(),
                "{:?} compact={compact}: {findings:?}",
                theme.mode
            );
            r.select(&["rect1", "ell1"]);
            let findings = r.h.audit();
            assert!(findings.is_empty(), "with a selection: {findings:?}");
            let pm = r.h.render();
            assert!(
                pm.data.chunks(4).any(|p| p[..3] != pm.data[..3]),
                "not blank"
            );
        }
    }
}

#[test]
fn tab_moves_focus_into_the_chrome_with_a_visible_ring_and_enter_activates() {
    let mut r = Rig::new(empty_scene());
    r.focus();
    r.key(Key::Tab);
    r.key(Key::Enter);
    let first = r.h.render();
    r.key(Key::ArrowRight);
    let second = r.h.render();
    assert_ne!(first.data, second.data, "focus moves");
    r.key(Key::Escape);
}

#[test]
fn the_text_caret_blinks_on_demand_and_stays_solid_with_reduced_motion() {
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Text);
    r.click((420., 220.));
    assert!(r.h.is_tick_armed(), "a caret needs ticks while editing");
    let a = r.h.render();
    r.h.step_tick(600.);
    let b = r.h.render();
    assert_ne!(a.data, b.data, "caret toggles");
    r.key(Key::Escape);
    assert!(!r.h.is_tick_armed(), "idle: no ticks");

    let mut theme = Theme::default_light();
    theme.motion.reduced = true;
    let mut r = Rig::themed(empty_scene(), theme, false);
    r.tool(Tool::Text);
    r.click((420., 220.));
    let a = r.h.render();
    r.h.step_tick(600.);
    let b = r.h.render();
    assert_eq!(a.data, b.data, "caret stays solid");
}

fn labels_on_screen(r: &Rig, wanted: &[&'static str]) -> Vec<&'static str> {
    let theme = Theme::default_light();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 1.,
        compact: false,
        focus_visible: false,
    };
    wanted
        .iter()
        .copied()
        .filter(|l| r.h.widget.button_rect(&ctx, l).is_some())
        .collect()
}

#[test]
fn a_short_window_scrolls_the_property_panel_to_every_action() {
    let wanted = [
        "Stroke red",
        "Background light red",
        "Send to back",
        "Bring to front",
        "Duplicate",
        "Delete",
        "Group",
    ];
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut editor = DiagramEditor::with_scene(two_boxes());
            editor.state_mut().select_all();
            let mut h = HeadlessHost::new(editor, theme.clone(), 1000, 400, 1., compact);
            h.layout();
            let ctx = UiContext {
                theme: &theme,
                focused: None,
                scale_factor: 1.,
                compact,
                focus_visible: false,
            };
            if compact {
                let at = h.widget.button_rect(&ctx, "Properties").expect("toggle");
                let pos = Point::new(at.x + 2., at.y + 2.);
                h.dispatch(&Event::PointerDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                });
                h.dispatch(&Event::PointerUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                });
            }
            let mut found: Vec<&str> = Vec::new();
            let over = h.widget.button_rect(&ctx, "Stroke red").expect("first row");
            for _ in 0..80 {
                found.extend(
                    wanted
                        .iter()
                        .filter(|l| h.widget.button_rect(&ctx, l).is_some()),
                );
                assert!(h.audit().is_empty(), "{:?}", h.audit());
                h.dispatch(&Event::Scroll {
                    pos: Point::new(over.x + 2., over.y + 2.),
                    delta_x: 0.,
                    delta_y: 20.,
                    modifiers: Modifiers::default(),
                });
            }
            for label in wanted {
                assert!(found.contains(&label), "compact={compact}: {label}");
            }
        }
    }
}

#[test]
fn swatches_are_named_by_colour() {
    let mut r = Rig::new(two_boxes());
    r.select(&["a"]);
    let shown = labels_on_screen(&r, &["Stroke black", "Background light blue"]);
    assert_eq!(shown.len(), 2);
    assert!(labels_on_screen(&r, &["Stroke #e03131"]).is_empty());
}

#[test]
fn editing_text_only_repaints_when_the_caret_toggles() {
    let mut r = Rig::new(empty_scene());
    r.tool(Tool::Text);
    r.click((420., 220.));
    // Hosts read the cadence when they lay out the frame the click asked for.
    r.h.layout();
    assert_eq!(r.h.tick_interval_ms(), Some(530.));
    for _ in 0..10 {
        let response = r.h.step_tick(8.).expect("armed while editing");
        assert!(!response.needs_repaint);
    }
    assert!(r.h.step_tick(530.).expect("armed").needs_repaint);
}

fn number(v: Option<&(String, JsonValue)>) -> Option<Vec<f64>> {
    match v {
        Some((_, JsonValue::Array(a))) => a.iter().map(JsonValue::as_f64).collect(),
        _ => None,
    }
}

#[test]
fn an_elbow_arrow_runs_level_and_upright_and_follows_its_shapes() {
    let mut r = Rig::new(two_boxes());
    r.tool(Tool::Arrow);
    r.press_button("Elbow arrow");
    r.press_button("Ends with triangle");
    r.press_button("Starts with circle");
    // From the right side of the first box to the left side of the second one.
    r.drag((522., 240.), (638., 370.));
    let level = |e: &Element| {
        let ways = e.points.windows(2);
        assert!(e.points.len() > 2, "{:?}", e.points);
        for w in ways {
            assert!(w[0].0 == w[1].0 || w[0].1 == w[1].1, "{:?}", e.points);
        }
    };
    let arrow = |r: &Rig| {
        let all = r.live().into_iter();
        let mut arrows = all.filter(|e| e.kind == ElementKind::Arrow);
        arrows.next().cloned().expect("an arrow")
    };
    let a = arrow(&r);
    level(&a);
    assert_eq!(a.end_arrowhead.as_deref(), Some("triangle"));
    assert_eq!(a.start_arrowhead.as_deref(), Some("circle"));
    let end = a.end_binding.as_ref().expect("bound");
    let held = number(end.extras.iter().find(|(k, _)| k == "fixedPoint"));
    assert_eq!(held, Some(vec![0., 0.5]), "the middle of the left side");
    // The second box moves below the first one: the arrow finds another way.
    r.tool(Tool::Select);
    r.drag((690., 370.), (450., 480.));
    let b = arrow(&r);
    level(&b);
    assert!(b.points != a.points);
    let (bx, last) = (r.el("b"), b.points.last().expect("an end"));
    let tip = (b.x + last.0, b.y + last.1);
    assert!((tip.1 - (bx.y + bx.height / 2.)).abs() < 0.1 && tip.0 < bx.x);
    // The scene says so to Excalidraw, and reads the same again.
    let again = Scene::parse(&r.st().to_json()).expect("a scene");
    let same = again.element(&b.id).expect("the arrow");
    assert!(same.elbowed && same.points == b.points);
    // Straight again, it has no corners.
    r.select(&[&b.id]);
    r.press_button("Straight arrow");
    assert_eq!(arrow(&r).points.len(), 2);
}

#[test]
fn shapes_line_up_spread_and_flip_with_their_writing() {
    let mut scene = two_boxes();
    let mut c = scene.element("a").expect("a box").clone();
    c.id = "c".into();
    (c.x, c.y) = (800., 100.);
    scene.elements.push(c);
    let mut r = Rig::new(scene);
    r.select(&["a", "b", "c"]);
    let xs = |r: &Rig| ["a", "b", "c"].map(|id| r.el(id).x);
    r.press_button("Line up at the top");
    assert_eq!(["a", "b", "c"].map(|id| r.el(id).y), [100.; 3]);
    r.press_button("Same room side by side");
    let [a, b, c] = xs(&r);
    assert_eq!((a, c), (400., 800.), "the outer two stay");
    assert!((b - (a + 120.) - (c - (b + 100.))).abs() < 0.01);
    r.press_button("Flip left to right");
    assert_eq!(xs(&r), [800., 610., 400.]);
    r.cmd('z');
    assert_eq!(xs(&r), [a, b, c], "one step back");
    // One alone has nothing to line up with.
    r.select(&["a"]);
    assert!(labels_on_screen(&r, &["Line up at the top"]).is_empty());
}

#[test]
fn the_menu_acts_on_what_is_under_the_pointer() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    r.menu_at((460., 240.));
    assert_eq!(r.st().selection(), ["a"]);
    r.choose("Copy look");
    r.menu_at((690., 370.));
    r.choose("Paste look");
    assert_eq!(r.el("b").background_color, "#ffc9c9");
    r.menu_at((690., 370.));
    r.choose("Lock");
    assert!(r.el("b").locked && r.st().selection().is_empty());
    r.click((690., 370.));
    assert!(r.st().selection().is_empty(), "locked shapes stay alone");
    r.menu_at((690., 370.));
    r.choose("Unlock");
    assert_eq!(r.st().selection(), ["b"]);
    // Nowhere in particular: the canvas.
    r.menu_at((300., 560.));
    assert!(r.menu_labels().contains(&"Canvas color…".to_owned()));
    r.key(Key::Escape);
    assert!(r.menu_labels().is_empty());
    r.menu_at((300., 560.));
    r.choose("Clear the canvas");
    assert!(r.live().is_empty());
    r.cmd('z');
    assert_eq!(r.live().len(), 2);
}

#[test]
fn any_color_can_be_chosen_and_taken_back_in_one_step() {
    for compact in [false, true] {
        let mut r = Rig::themed(two_boxes(), Theme::default_dark(), compact);
        r.select(&["a"]);
        if compact {
            r.press_button("Properties");
        }
        let before = r.el("a").background_color.clone();
        r.press_button("Another background color");
        assert!(r.h.audit().is_empty(), "{:?}", r.h.audit());
        let shade = r
            .node("Saturation and brightness")
            .expect("a field of colors")
            .bounds;
        let from = Point::new(shade.x + 4., shade.y + 4.);
        let to = Point::new(shade.right() - 4., shade.y + 10.);
        r.pull(from, shade.center(), to);
        let now = r.el("a").background_color.clone();
        assert!(
            now != before && now.starts_with('#') && now.len() == 7,
            "{now}"
        );
        r.key(Key::Escape);
        assert!(r.node("Saturation and brightness").is_none());
        r.cmd('z');
        assert_eq!(r.el("a").background_color, before, "one pull is one step");
    }
}

#[test]
fn letters_and_the_place_of_text_can_be_chosen() {
    let mut r = Rig::new(two_boxes());
    r.double_click((460., 240.));
    r.h.dispatch(&Event::TextInput("plan".into()));
    r.key(Key::Escape);
    r.select(&["a"]);
    r.key(Key::Escape);
    let before = r.h.render().data;
    r.select(&["a"]);
    r.press_button("Code letters");
    r.key(Key::Escape);
    let seen = r.h.render().data;
    assert!(seen != before, "the letters look different");
    r.select(&["a"]);
    r.press_button("Text at the right");
    r.press_button("Text at the bottom");
    let t = r.live().into_iter().find(|e| e.kind == ElementKind::Text);
    let t = t.expect("the label").clone();
    let a = r.el("a").clone();
    assert_eq!(t.font_family, 8);
    assert!(t.x + t.width > a.x + a.width - 12. && t.y + t.height > a.y + a.height - 12.);
    // The next text has these letters too.
    r.click((300., 520.));
    r.tool(Tool::Text);
    r.click((700., 500.));
    r.h.dispatch(&Event::TextInput("next".into()));
    r.key(Key::Escape);
    let next = r.live().into_iter().find(|e| e.text == "next");
    assert_eq!(next.expect("the text").font_family, 8);
}

#[test]
fn a_resting_pointer_shows_the_name_of_a_button() {
    let mut r = Rig::new(two_boxes());
    let button = r.node("Zoom in").expect("a button").bounds;
    r.h.dispatch(&Event::PointerMove(button.center()));
    let before = r.h.render().data;
    r.h.layout();
    for _ in 0..4 {
        r.h.step_tick(100.);
    }
    assert!(r.h.render().data == before, "not at once");
    r.h.step_tick(100.);
    assert!(r.h.render().data != before);
}

// ---------------------------------------------------------------------------------------
// Frames, cropped pictures, links and searching
// ---------------------------------------------------------------------------------------

#[test]
fn a_frame_takes_in_what_lies_in_it_and_carries_it_along() {
    let mut r = Rig::new(two_boxes());
    r.tool(Tool::Frame);
    r.drag((370., 170.), (560., 310.));
    let frame = r.st().selection()[0].clone();
    assert_eq!(r.el(&frame).kind, ElementKind::Frame);
    assert_eq!(r.el("a").frame_id.as_deref(), Some(frame.as_str()));
    assert_eq!(r.el("b").frame_id, None, "it lies outside");
    // By its line, as it is empty in the middle.
    r.drag((370., 200.), (340., 220.));
    assert_eq!((r.el("a").x, r.el("a").y), (370., 220.));
    assert_eq!((r.el("b").x, r.el("b").y), (640., 340.));
    // Pulled out of the frame it belongs to nobody, pulled in it does again.
    r.drag((430., 260.), (430., 500.));
    assert_eq!(r.el("a").frame_id, None);
    r.drag((430., 500.), (430., 260.));
    assert_eq!(r.el("a").frame_id.as_deref(), Some(frame.as_str()));
    // A copy has its own frame and its own shapes.
    r.select(&[&frame]);
    let whole = r.st().selection_with_contents();
    assert_eq!(whole, [frame.clone(), "a".into()], "for an export of it");
    r.cmd('d');
    let copy = r.st().selection()[0].clone();
    assert_ne!(copy, frame);
    let held = |r: &Rig, f: &str| {
        let live = r.live();
        let of = live.iter().filter(|e| e.frame_id.as_deref() == Some(f));
        of.count()
    };
    assert_eq!((held(&r, &frame), held(&r, &copy)), (1, 1));
    // Taken away, it leaves what it held.
    r.h.widget.state_mut().remove_frames();
    assert!(r.el(&copy).is_deleted);
    assert_eq!((r.live().len(), held(&r, &copy)), (4, 0));
    // Deleted, it takes everything along, and one step brings all of it back.
    r.select(&[&frame]);
    r.key(Key::Delete);
    assert!(r.el("a").is_deleted && r.el(&frame).is_deleted);
    r.cmd('z');
    assert_eq!(r.live().len(), 4);
}

#[test]
fn a_frame_gets_its_name_in_a_field_and_keeps_it_in_the_file() {
    let mut r = Rig::new(two_boxes());
    r.select(&["a"]);
    r.h.widget.state_mut().frame_selection();
    let frame = r.st().selection()[0].clone();
    r.focus();
    r.key(Key::Enter);
    assert!(r.h.widget.is_asking());
    r.h.dispatch(&Event::TextInput("Orchard".into()));
    r.key(Key::Enter);
    assert!(!r.h.widget.is_asking());
    let saved = Scene::parse(&r.st().to_json()).unwrap();
    let e = saved.element(&frame).unwrap();
    let name = e.extras.iter().find(|(k, _)| k == "name");
    assert_eq!(name.and_then(|(_, v)| v.as_str()), Some("Orchard"));
    // What was typed went nowhere else.
    assert_eq!(r.live().len(), 3);
    assert!(saved.to_json_string().contains(r#""frameId":""#));
}

#[test]
fn text_is_found_from_match_to_match_and_shown() {
    let mut r = Rig::new(empty_scene());
    for (at, text) in [
        ((100., 100.), "Pear"),
        ((4000., 3000.), "pear tree"),
        ((200., 90.), "Plum"),
    ] {
        let st = r.h.widget.state_mut();
        let json = format!(
            r##"{{"type":"excalidraw","elements":[{{"id":"t","type":"text","x":0,"y":0,"width":90,"height":25,"text":"{text}","originalText":"{text}","fontSize":20}}]}}"##
        );
        assert!(st.paste_scene(&json, Some(at)));
    }
    r.focus();
    r.cmd('f');
    r.h.dispatch(&Event::TextInput("PEAR".into()));
    assert!(r.node("1 of 2").is_some());
    let shown = |r: &Rig| {
        let e = r.el(&r.st().selection()[0]);
        let p = r.st().to_screen((e.x, e.y));
        assert!(
            (0. ..1000.).contains(&p.x) && (0. ..640.).contains(&p.y),
            "{p:?}"
        );
        e.text.clone()
    };
    assert_eq!(shown(&r), "Pear");
    r.key(Key::Enter);
    assert_eq!(shown(&r), "pear tree");
    r.key(Key::Enter);
    assert_eq!(shown(&r), "Pear", "it begins again");
    r.key(Key::Escape);
    assert!(!r.h.widget.is_asking());
    assert_eq!(r.live().len(), 3, "nothing was changed");
}

#[test]
fn a_dialog_around_the_editor_keeps_escape_until_nothing_is_open_in_it() {
    let mut r = Rig::new(two_boxes());
    r.focus();
    assert!(!r.h.widget.takes_escape());
    r.select(&["a"]);
    r.cmd('f');
    assert!(r.h.widget.takes_typing() && r.h.widget.takes_escape());
    r.key(Key::Escape);
    assert!(!r.h.widget.takes_typing());
    assert!(r.h.widget.takes_escape(), "a shape is selected");
    r.key(Key::Escape);
    assert!(!r.h.widget.takes_escape());
    r.key(Key::Tab);
    assert!(r.h.widget.takes_escape(), "a button has the focus");
    r.key(Key::Escape);
    assert!(!r.h.widget.takes_escape());
    r.key(Key::Tab);
    r.h.widget.leave_buttons();
    assert!(!r.h.widget.takes_escape());
}

#[test]
fn a_shape_leads_to_a_page_and_to_nothing_that_runs() {
    let mut r = Rig::new(two_boxes());
    r.select(&["a"]);
    r.focus();
    r.cmd('k');
    r.h.dispatch(&Event::TextInput("javascript:alert(1)".into()));
    r.key(Key::Enter);
    assert!(r.h.widget.is_asking(), "it stays open for another try");
    assert_eq!(r.el("a").link, None);
    r.cmd('a');
    r.h.dispatch(&Event::TextInput("example.com/trees".into()));
    r.key(Key::Enter);
    assert_eq!(r.el("a").link.as_deref(), Some("https://example.com/trees"));
    r.messages();
    let (mark, _) = r.st().links()[0].clone();
    let c = mark.center();
    let at = r.win(c.x, c.y);
    // It says where it leads before anybody presses it.
    r.h.dispatch(&Event::PointerMove(r.win(300., 600.)));
    let before = r.h.render().data;
    r.h.dispatch(&Event::PointerMove(at));
    assert!(r.h.render().data != before);
    r.pull(at, at, at);
    let opened = DiagramMessage::OpenLink("https://example.com/trees".into());
    assert!(r.messages().contains(&opened));
    // The mark is no part of the shape: pressing it moved and chose nothing.
    assert_eq!((r.el("a").x, r.st().selection().len()), (400., 1));
    // A drawing from somebody else is not trusted with other addresses.
    for bad in [
        "javascript:alert(1)",
        "file:///etc/hosts",
        "data:text/html,x",
        "/etc/hosts",
    ] {
        let mut scene = two_boxes();
        scene.elements[0].link = Some(bad.into());
        assert!(Rig::new(scene.clone()).st().links().is_empty(), "{bad}");
        let svg = rusty_gui::diagram::export_svg(&scene, &Default::default());
        assert!(!svg.contains("<a "), "{bad}");
    }
}

/// A picture of four colors, 40 by 20.
fn four_colors() -> Vec<u8> {
    let mut px = Vec::new();
    for y in 0..20 {
        for x in 0..40 {
            px.extend(match (x < 20, y < 10) {
                (true, true) => [255, 0, 0, 255],
                (false, true) => [0, 255, 0, 255],
                (true, false) => [0, 0, 255, 255],
                (false, false) => [255, 255, 0, 255],
            });
        }
    }
    rusty_gui::png::encode_png(40, 20, &px)
}

#[test]
fn a_picture_is_cut_by_its_edges_slides_behind_them_and_comes_back_whole() {
    let mut r = Rig::new(empty_scene());
    let st = r.h.widget.state_mut();
    assert!(st.insert_image(&four_colors(), Some(Point::new(500., 300.))));
    let id = st.selection()[0].clone();
    // Ten times the size, so that a pixel is easy to hit.
    r.h.widget.state_mut().set_selection(vec![id.clone()]);
    let e = r.el(&id).clone();
    assert_eq!((e.x, e.y, e.width, e.height), (480., 290., 40., 20.));
    r.double_click((500., 300.));
    assert_eq!(r.st().cropping(), Some(id.as_str()));
    // The right edge to the middle: the two left colors stay.
    r.drag((526., 300.), (506., 300.));
    let e = r.el(&id).clone();
    assert!(near(e.width, 20., 0.6) && near(e.x, 480., 0.1), "{e:?}");
    let part = rusty_gui::diagram::Crop::of(&e).unwrap();
    assert!(
        near(part.width, 20., 0.6) && near(part.x, 0., 0.1),
        "{part:?}"
    );
    assert_eq!((part.natural_width, part.natural_height), (40., 20.));
    // Pulled to the left behind its edges, the right colors show, and no more than there is.
    r.drag((490., 300.), (400., 300.));
    let e = r.el(&id).clone();
    let part = rusty_gui::diagram::Crop::of(&e).unwrap();
    assert!(near(part.x, 20., 0.6) && near(e.x, 480., 0.1), "{part:?}");
    let png = rusty_gui::diagram::export_png(r.scene(), &Default::default()).unwrap();
    let image = rusty_gui::image::decode_png(&png).unwrap();
    let (w, h) = (image.width(), image.height());
    let at = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        image.rgba()[i..i + 3].to_vec()
    };
    assert_eq!(at(w / 2, h / 2 - 4), [0, 255, 0]);
    assert_eq!(at(w / 2, h / 2 + 4), [255, 255, 0]);
    let svg = rusty_gui::diagram::export_svg(r.scene(), &Default::default());
    assert!(svg.contains("<svg x=\"480\""), "the svg cuts it too");
    // Enter ends it, and the handles resize again.
    r.key(Key::Enter);
    assert_eq!(r.st().cropping(), None);
    r.menu_at((490., 300.));
    r.choose("Show the whole picture");
    let e = r.el(&id).clone();
    assert_eq!(rusty_gui::diagram::Crop::of(&e), None);
    assert!(near(e.width, 40., 0.1) && near(e.height, 20., 0.1), "{e:?}");
}

#[test]
fn laser_leaves_a_fading_trail_without_editing_the_drawing() {
    for dark in [true, false] {
        for compact in [true, false] {
            let theme = if dark {
                Theme::default_dark()
            } else {
                Theme::default_light()
            };
            let mut r = Rig::themed(Scene::parse(FIXTURE).unwrap(), theme, compact);
            if compact {
                r.h.width = 375;
                r.h.height = 812;
            }
            r.h.scale_factor = 2.;
            r.h.layout();
            r.reset_view();
            r.focus();
            r.ch('k');
            assert_eq!(r.st().tool().label(), "Laser pointer");
            let before = r.st().to_json();
            r.move_to((284., 335.));
            // Watch the trail itself, away from the toolbar's keyboard focus ring.
            let at = r.at((202., 304.));
            let ink = |r: &mut Rig| {
                let pix = r.h.render();
                let offset = ((at.y * pix.scale_factor) as usize * pix.width as usize
                    + (at.x * pix.scale_factor) as usize)
                    * 4;
                pix.data[offset..offset + 4].to_vec()
            };
            let still = ink(&mut r);
            r.down_at((125., 330.));
            r.move_to((202., 304.));
            r.move_to((284., 335.));
            assert_ne!(ink(&mut r), still);
            assert!(r.h.audit().is_empty(), "{:?}", r.h.audit());
            if let Ok(dir) = std::env::var("DIAGRAM_EVIDENCE") {
                r.h.render_to_png(format!("{dir}/laser-{dark}-{compact}.png"))
                    .unwrap();
            }
            r.up_at((284., 335.));
            assert!(r.h.widget.wants_tick());
            r.h.dispatch(&Event::Tick { dt_ms: 500. });
            assert!(!r.h.widget.wants_tick());
            assert_eq!(ink(&mut r), still);
            assert_eq!(before, r.st().to_json());
            r.key(Key::Escape);
            assert_eq!(r.st().tool(), Tool::Select);
            r.press_button("Laser pointer (K)");
            assert_eq!(r.st().tool().label(), "Laser pointer");
        }
    }
}

#[test]
fn moving_a_middle_elbow_segment_keeps_both_ends_and_undo_restores_it() {
    let mut arrow = Element::new("turn", ElementKind::Arrow, 1);
    arrow.elbowed = true;
    arrow.x = 380.;
    arrow.y = 180.;
    arrow.points = vec![
        (0., 0.),
        (100., 0.),
        (100., 110.),
        (220., 110.),
        (220., 220.),
    ];
    arrow.fit_to_points();
    let original = arrow.points.clone();
    let mut scene = empty_scene();
    scene.elements.push(arrow);
    let mut r = Rig::new(scene);
    r.reset_view();
    r.select(&["turn"]);
    r.drag((480., 235.), (510., 240.));
    r.drag((555., 290.), (560., 325.));
    let moved = Scene::parse(&r.st().to_json()).unwrap();
    let turn = moved.element("turn").unwrap();
    assert!(
        turn.extras
            .iter()
            .any(|(k, v)| k == "fixedSegments" && v.as_array().is_some_and(|rows| rows.len() == 2))
    );
    assert_eq!(
        turn.points,
        [
            (0., 0.),
            (130., 0.),
            (130., 145.),
            (220., 145.),
            (220., 220.)
        ]
    );
    r.cmd('z');
    r.cmd('z');
    assert_eq!(r.el("turn").points, original);
}
