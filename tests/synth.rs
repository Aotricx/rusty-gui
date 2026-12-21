//! Input synthesis gestures against a recording backend, plus clipboard round trips.
use rusty_gui::clipboard::{Clipboard, MemoryClipboard};
use rusty_gui::platform::synth::*;
use rusty_gui::{Key, Modifiers, MouseButton, Point};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
enum Op {
    Move(f32, f32, Option<MouseButton>),
    Button(MouseButton, bool, f32, f32, u8),
    Scroll(i32, i32),
    Mod(Modifier, bool),
    Key(KeyCode, bool),
    Text(String),
}

#[derive(Clone, Default)]
struct Fake {
    ops: Rc<RefCell<Vec<Op>>>,
    fail_on_move: Option<usize>,
}

impl InputBackend for Fake {
    fn pointer_move(&mut self, to: Point, held: Option<MouseButton>) -> Result<(), SynthError> {
        let n = self
            .ops
            .borrow()
            .iter()
            .filter(|o| matches!(o, Op::Move(..)))
            .count();
        if self.fail_on_move == Some(n) {
            return Err(SynthError::Failed("boom".into()));
        }
        self.ops.borrow_mut().push(Op::Move(to.x, to.y, held));
        Ok(())
    }
    fn button(
        &mut self,
        b: MouseButton,
        down: bool,
        at: Point,
        count: u8,
    ) -> Result<(), SynthError> {
        self.ops
            .borrow_mut()
            .push(Op::Button(b, down, at.x, at.y, count));
        Ok(())
    }
    fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), SynthError> {
        self.ops.borrow_mut().push(Op::Scroll(dx, dy));
        Ok(())
    }
    fn modifier(&mut self, m: Modifier, down: bool) -> Result<(), SynthError> {
        self.ops.borrow_mut().push(Op::Mod(m, down));
        Ok(())
    }
    fn key(&mut self, k: KeyCode, down: bool) -> Result<(), SynthError> {
        self.ops.borrow_mut().push(Op::Key(k, down));
        Ok(())
    }
    fn text(&mut self, t: &str) -> Result<(), SynthError> {
        self.ops.borrow_mut().push(Op::Text(t.into()));
        Ok(())
    }
}

fn input(fail: Option<usize>) -> (Input<Fake>, Rc<RefCell<Vec<Op>>>) {
    let fake = Fake {
        fail_on_move: fail,
        ..Fake::default()
    };
    let ops = fake.ops.clone();
    (Input::new(fake).with_pause(Duration::ZERO), ops)
}

#[test]
fn double_click_emits_numbered_press_release_pairs_at_the_point() {
    let (mut i, ops) = input(None);
    i.click(Point::new(10., 20.), MouseButton::Left, 2).unwrap();
    let b = |d, n| Op::Button(MouseButton::Left, d, 10., 20., n);
    assert_eq!(
        *ops.borrow(),
        vec![
            Op::Move(10., 20., None),
            b(true, 1),
            b(false, 1),
            b(true, 2),
            b(false, 2)
        ]
    );
    assert!(!i.is_holding());
}

#[test]
fn drag_moves_in_order_and_releases_at_the_end() {
    let (mut i, ops) = input(None);
    i.drag(
        Point::new(0., 0.),
        Point::new(30., 60.),
        MouseButton::Right,
        3,
    )
    .unwrap();
    let r = Some(MouseButton::Right);
    assert_eq!(
        *ops.borrow(),
        vec![
            Op::Move(0., 0., None),
            Op::Button(MouseButton::Right, true, 0., 0., 1),
            Op::Move(10., 20., r),
            Op::Move(20., 40., r),
            Op::Move(30., 60., r),
            Op::Button(MouseButton::Right, false, 30., 60., 1),
        ]
    );
}

#[test]
fn drag_releases_the_button_when_a_move_fails() {
    let (mut i, ops) = input(Some(2));
    let err = i.drag(Point::new(0., 0.), Point::new(9., 9.), MouseButton::Left, 3);
    assert_eq!(err, Err(SynthError::Failed("boom".into())));
    assert_eq!(
        *ops.borrow().last().unwrap(),
        Op::Button(MouseButton::Left, false, 3., 3., 1)
    );
    assert!(!i.is_holding());
}

#[test]
fn combos_press_modifiers_then_key_and_release_in_reverse() {
    let (mut i, ops) = input(None);
    i.press(&Combo::parse("Cmd+Shift+A").unwrap()).unwrap();
    let a = KeyCode::Char('a');
    assert_eq!(
        *ops.borrow(),
        vec![
            Op::Mod(Modifier::Meta, true),
            Op::Mod(Modifier::Shift, true),
            Op::Key(a, true),
            Op::Key(a, false),
            Op::Mod(Modifier::Shift, false),
            Op::Mod(Modifier::Meta, false),
        ]
    );
}

#[test]
fn combo_parsing_names_and_errors() {
    let c = Combo::parse("ctrl+f5").unwrap();
    assert_eq!(c.modifiers, vec![Modifier::Ctrl]);
    assert_eq!(c.key, Some(KeyCode::Named(NamedKey::F(5))));
    assert_eq!(Combo::parse("option").unwrap().key, None);
    assert_eq!(
        Combo::parse("esc").unwrap().key,
        Some(KeyCode::Named(NamedKey::Escape))
    );
    assert_eq!(
        Combo::parse("ctrl+plus").unwrap().key,
        Some(KeyCode::Char('+'))
    );
    assert!(Combo::parse("f13").is_err());
    assert!(Combo::parse("a+b").is_err());
    assert!(Combo::parse("ctrl+blorp").is_err());
    assert_eq!(
        KeyCode::from_key(Key::Character('C')),
        Some(KeyCode::Char('c'))
    );
    assert_eq!(KeyCode::from_key(Key::Unknown), None);
    assert_eq!(
        Modifier::from_flags(Modifiers {
            shift: true,
            meta: true,
            ..Default::default()
        }),
        vec![Modifier::Meta, Modifier::Shift]
    );
}

#[test]
fn text_is_chunked_and_line_breaks_become_keys() {
    let parts = split_text("a\r\nb\tc");
    assert_eq!(
        parts,
        vec![
            TextPart::Text("a".into()),
            TextPart::Key(NamedKey::Return),
            TextPart::Text("b".into()),
            TextPart::Key(NamedKey::Tab),
            TextPart::Text("c".into()),
        ]
    );
    let long = "é".repeat(TEXT_CHUNK * 2 + 1);
    let parts = split_text(&long);
    assert_eq!(parts.len(), 3);
    assert!(matches!(&parts[2], TextPart::Text(t) if t == "é"));

    let (mut i, ops) = input(None);
    i.type_text("hi\nyo").unwrap();
    assert_eq!(ops.borrow()[0], Op::Text("hi".into()));
    assert_eq!(
        ops.borrow()[1],
        Op::Key(KeyCode::Named(NamedKey::Return), true)
    );
    assert_eq!(ops.borrow()[3], Op::Text("yo".into()));
}

#[test]
fn release_all_and_drop_free_held_buttons() {
    let (mut i, ops) = input(None);
    i.move_to(Point::new(5., 6.)).unwrap();
    i.button_down(MouseButton::Middle, 1).unwrap();
    assert!(i.is_holding());
    drop(i);
    assert_eq!(
        *ops.borrow().last().unwrap(),
        Op::Button(MouseButton::Middle, false, 5., 6., 1)
    );
}

#[test]
fn scroll_passes_lines_through() {
    let (mut i, ops) = input(None);
    i.scroll(-1, 3).unwrap();
    assert_eq!(*ops.borrow(), vec![Op::Scroll(-1, 3)]);
}

#[test]
fn memory_clipboard_round_trip() {
    let mut c = MemoryClipboard::new();
    c.write_text("héllo ✓").unwrap();
    assert_eq!(c.read_text().unwrap().as_deref(), Some("héllo ✓"));
}

#[test]
fn remote_numbers_are_bounded() {
    let (mut i, ops) = input(None);
    i.scroll(i32::MIN, i32::MAX).unwrap();
    assert!(i.move_to(Point::new(f32::NAN, 0.)).is_err());
    i.move_to(Point::new(1e30, -1e30)).unwrap();
    i.click(Point::new(0., 0.), MouseButton::Left, u8::MAX)
        .unwrap();
    let ops = ops.borrow();
    assert_eq!(ops[0], Op::Scroll(-100, 100));
    assert_eq!(ops[1], Op::Move(1_000_000., -1_000_000., None));
    let presses = ops
        .iter()
        .filter(|o| matches!(o, Op::Button(_, true, ..)))
        .count();
    assert_eq!(presses, 3);
}

#[test]
fn a_huge_drag_or_text_is_cut_short() {
    let (mut i, ops) = input(None);
    i.drag(
        Point::new(0., 0.),
        Point::new(10., 10.),
        MouseButton::Left,
        u32::MAX,
    )
    .unwrap();
    assert_eq!(
        ops.borrow()
            .iter()
            .filter(|o| matches!(o, Op::Move(..)))
            .count(),
        1_001
    );
    assert!(i.type_text(&"x".repeat(1 << 20)).is_err());
}
