//! The keys above the keyboard of a phone.
#[path = "common/finger.rs"]
mod finger;
use finger::Finger;
use rusty_gui::{platform::portable::TouchFeel, *};

fn shell() -> Finger<KeyBar<Terminal>> {
    let mut f = Finger::new(KeyBar::terminal(Terminal::new()), TouchFeel::Ios);
    f.down(100., 200.);
    f.up();
    f.wait(10);
    f.app.host.widget.child.take_input();
    f
}
fn place(f: &mut Finger<KeyBar<Terminal>>, name: &str) -> (f32, f32) {
    fn find(n: &LayoutNode, name: &str) -> Option<Rect> {
        let own = n.semantics.as_ref().and_then(|s| s.name.as_deref());
        if own == Some(name) {
            return Some(n.bounds);
        }
        n.children.iter().find_map(|c| find(c, name))
    }
    let tree = f.app.host.layout();
    let at = find(&tree, name).expect("a key").center();
    (at.x, at.y)
}
fn tap(f: &mut Finger<KeyBar<Terminal>>, name: &str) {
    let (x, y) = place(f, name);
    f.down(x, y);
    f.up();
    f.wait(8);
    f.app.frame();
}
fn typed(f: &mut Finger<KeyBar<Terminal>>, text: &str) {
    let bytes = text.as_bytes();
    f.app.buffer(bytes.len()).copy_from_slice(bytes);
    f.app.event(9, 0., 0., 0., 0., 0);
}
fn sent(f: &mut Finger<KeyBar<Terminal>>) -> String {
    String::from_utf8(f.app.host.widget.child.take_input()).expect("text")
}

#[test]
fn a_shell_gets_the_keys_a_phone_does_not_have() {
    let mut f = shell();
    for (name, bytes) in [("Escape", "\x1b"), ("Tab", "\t"), ("Up", "\x1b[A")] {
        tap(&mut f, name);
        assert_eq!(sent(&mut f), bytes, "{name}");
    }
}

#[test]
fn control_holds_for_one_key_and_after_two_taps_until_the_next() {
    let mut f = shell();
    tap(&mut f, "Control");
    typed(&mut f, "c");
    typed(&mut f, "c");
    assert_eq!(sent(&mut f), "\x03c");
    tap(&mut f, "Control");
    tap(&mut f, "Control");
    typed(&mut f, "a");
    typed(&mut f, "e");
    tap(&mut f, "Control");
    typed(&mut f, "e");
    assert_eq!(sent(&mut f), "\x01\x05e");
}

#[test]
fn an_arrow_repeats_while_it_is_held() {
    let mut f = shell();
    let (x, y) = place(&mut f, "Down");
    f.down(x, y);
    f.wait(60);
    f.up();
    let count = sent(&mut f).matches("\x1b[B").count();
    assert!((5..=12).contains(&count), "{count}");
    f.wait(30);
    assert_eq!(sent(&mut f), "", "it ends with the finger");
}

#[test]
fn a_finger_that_slides_over_the_keys_moves_them_and_presses_none() {
    for from in ["Down", "Control"] {
        let mut f = shell();
        let before = place(&mut f, "Slash").0;
        let (x, y) = place(&mut f, from);
        f.down(x, y);
        f.drag(-90., 0., 8);
        f.up();
        f.wait(60);
        f.app.frame();
        assert!(place(&mut f, "Slash").0 < before - 60., "{from}");
        assert_eq!(sent(&mut f), "");
        assert_eq!(f.app.host.widget.modifiers(), Modifiers::default());
    }
}

#[test]
fn it_passes_the_checks_and_a_desktop_does_not_have_it() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            let bar = KeyBar::terminal(Terminal::new());
            let size = (390, 500);
            let mut host = platform::headless::HeadlessHost::new(
                bar,
                theme.clone(),
                size.0,
                size.1,
                2.,
                compact,
            );
            assert_eq!(host.audit(), []);
            let tree = format!("{:?}", host.layout());
            assert_eq!(tree.contains("Escape"), compact);
        }
    }
}

#[test]
fn a_finger_that_rests_on_a_word_of_a_terminal_selects_it() {
    let mut f = shell();
    f.app.host.widget.child.feed_bytes(b"one second third");
    f.app.host.layout();
    let word = f.app.host.widget.child.cell_rect(6, 0).center();
    f.down(word.x, word.y);
    f.wait(50);
    f.up();
    assert_eq!(f.app.host.widget.child.selected_text(), "second");
}

#[test]
fn a_person_chooses_how_long_a_finger_has_to_rest() {
    for (ms, held) in [(300., true), (1500., false)] {
        let mut f = shell();
        f.app.host.widget.child.feed_bytes(b"one second third");
        f.app.host.layout();
        f.app.touch(0, 8, ms, 0., 0.);
        let word = f.app.host.widget.child.cell_rect(6, 0).center();
        f.down(word.x, word.y);
        f.wait(25);
        assert_eq!(!f.app.host.widget.child.selected_text().is_empty(), held);
        f.up();
    }
}

#[test]
fn two_fingers_change_the_text_size_without_asking_for_the_keyboard() {
    for feel in [TouchFeel::Ios, TouchFeel::Android] {
        let mut f = Finger::new(Terminal::new(), feel);
        let before = f.app.host.widget.text_scale();
        f.app.touch(1, 0, 120., 300., 1000.);
        f.app.touch(2, 0, 220., 300., 1000.);
        f.app.frame();
        for n in 1..=20u8 {
            let (d, t) = (f32::from(n) * 3., 1000. + f64::from(n) * 16.);
            f.app.touch(1, 1, 120. - d, 300., t);
            f.app.touch(2, 1, 220. + d, 300., t);
            f.app.frame();
        }
        f.app.touch(1, 2, 60., 300., 1340.);
        f.app.frame();
        f.app.touch(2, 2, 280., 300., 1341.);
        f.app.frame();
        assert!(f.app.host.widget.text_scale() > before * 1.5);
        assert_eq!(f.app.touch_info(0) as i32 & 16, 0, "it was no tap");
        assert_eq!(f.app.host.focused, None, "nothing is typed in");
    }
}
