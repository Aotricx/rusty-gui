//! Composer controls, wrapping, focus, and action delivery.
use rusty_gui::{platform::headless::HeadlessHost, *};

type Host = HeadlessHost<Composer>;
const STYLES: [ComposerStyle; 3] = [
    ComposerStyle::Workspace,
    ComposerStyle::Command,
    ComposerStyle::Minimal,
];

fn mount(style: ComposerStyle, theme: Theme, compact: bool, width: u32) -> Host {
    Host::new(Composer::new(style), theme, width, 520, 2., compact)
}
fn hit(h: &mut Host, name: &str) {
    let layout = h.layout();
    let pos = layout
        .children
        .iter()
        .find(|n| n.label == name)
        .unwrap_or_else(|| panic!("missing {name}"))
        .bounds
        .center();
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    assert!(
        h.dispatch(&Event::PointerDown {
            pos,
            button,
            modifiers
        })
        .handled
    );
    h.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
    h.layout();
}
fn key(h: &mut Host, key: Key) {
    h.dispatch(&Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    });
    h.layout();
}

#[test]
fn styles_fit_at_their_measured_height_and_reflow() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for style in STYLES {
                for width in [280., 342., 520., 840.] {
                    let mut h = mount(style, theme.clone(), compact, width as u32 + 48);
                    let size = h
                        .widget
                        .measure(Constraints::loose(Size::new(width, 480.)), &h.context());
                    h.height = size.height.ceil() as u32 + 48;
                    let findings = h.audit();
                    assert!(
                        findings.is_empty(),
                        "{style:?} {width} {compact}: {findings:#?}"
                    );
                    let n = h.layout();
                    for (i, child) in n.children.iter().enumerate() {
                        for other in &n.children[..i] {
                            assert!(
                                child
                                    .bounds
                                    .inflate(if compact { 7.99 } else { 3.99 })
                                    .intersection(&other.bounds)
                                    .is_none(),
                                "{} and {}",
                                child.label,
                                other.label
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn drafts_support_multiline_ime_and_pointer_submission() {
    for style in STYLES {
        let mut h = mount(style, Theme::default_dark(), false, 800);
        hit(&mut h, "TextEditor(Message)");
        h.dispatch(&Event::TextInput("Review".into()));
        h.dispatch(&Event::KeyDown {
            keypad: false,
            key: Key::Enter,
            modifiers: Modifiers {
                shift: true,
                ..Default::default()
            },
        });
        h.dispatch(&Event::TextInput("this".into()));
        assert!(h.widget.ime_cursor_rect(&h.context()).is_some());
        hit(&mut h, "Send message");
        assert_eq!(
            h.widget.take_action(),
            Some(ComposerAction::Send(Submission {
                text: "Review\nthis".into(),
                attachments: vec![]
            }))
        );
        assert_eq!(h.widget.value(), "");
        hit(&mut h, "Attach file");
        assert_eq!(h.widget.take_action(), Some(ComposerAction::Attach));
    }
}

#[test]
fn workspace_menu_owns_keys_and_closes_before_editing() {
    let mut h = mount(ComposerStyle::Workspace, Theme::default_light(), true, 390);
    hit(&mut h, "Project");
    assert!(h.widget.is_open());
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Enter);
    assert_eq!(h.widget.selected(ComposerSetting::Project), Some(1));
    assert_eq!(h.widget.take_action(), None);
    hit(&mut h, "Model");
    key(&mut h, Key::Escape);
    assert!(!h.widget.is_open());
    hit(&mut h, "Dictate");
    assert_eq!(h.widget.take_action(), Some(ComposerAction::Dictate));
    key(&mut h, Key::Tab);
    key(&mut h, Key::Enter);
    assert_eq!(h.widget.take_action(), Some(ComposerAction::Voice));
}

#[test]
fn command_shortcuts_and_controls_deliver_once() {
    let mut h = mount(ComposerStyle::Command, Theme::default_dark(), false, 800);
    hit(&mut h, "Fast");
    assert!(h.widget.fast());
    hit(&mut h, "TextEditor(Message)");
    h.dispatch(&Event::TextInput("first".into()));
    h.dispatch(&Event::KeyDown {
        keypad: false,
        key: Key::Enter,
        modifiers: Modifiers {
            ctrl: true,
            ..Default::default()
        },
    });
    assert_eq!(
        h.widget.take_action(),
        Some(ComposerAction::Queue(Submission {
            text: "first".into(),
            attachments: vec![]
        }))
    );
    h.dispatch(&Event::TextInput("second".into()));
    key(&mut h, Key::Enter);
    assert_eq!(
        h.widget.take_action(),
        Some(ComposerAction::Send(Submission {
            text: "second".into(),
            attachments: vec![]
        }))
    );
    h.widget.set_generating(true);
    hit(&mut h, "Stop");
    assert_eq!(h.widget.take_action(), Some(ComposerAction::Stop));
    assert_eq!(h.widget.take_action(), None);
}

#[test]
fn removable_files_and_growing_drafts() {
    let mut h = mount(ComposerStyle::Minimal, Theme::default_dark(), true, 390);
    let height = |h: &Host| {
        h.widget
            .measure(Constraints::loose(Size::new(342., 480.)), &h.context())
            .height
    };
    let initial = height(&h);
    h.widget.add_attachment("map.png");
    h.widget.add_attachment("notes.md");
    hit(&mut h, "map.png");
    assert_eq!(
        h.widget.take_action(),
        Some(ComposerAction::Preview("map.png".into()))
    );
    hit(&mut h, "Remove map.png");
    assert!(h.widget.attachments().eq(["notes.md"]));
    hit(&mut h, "TextEditor(Message)");
    h.dispatch(&Event::TextInput("one\ntwo\nthree\nfour".into()));
    h.layout();
    assert!(height(&h) > initial + h.context().control_height());
    key(&mut h, Key::Enter);
    assert!(
        matches!(h.widget.take_action(), Some(ComposerAction::Send(s)) if s.attachments == ["notes.md"])
    );
}

#[test]
fn unread_requests_are_delivered_in_order() {
    let mut h = mount(ComposerStyle::Minimal, Theme::default_dark(), false, 800);
    hit(&mut h, "TextEditor(Message)");
    h.dispatch(&Event::TextInput("keep me".into()));
    hit(&mut h, "Send message");
    hit(&mut h, "Attach file");
    assert!(matches!(
        h.widget.take_action(),
        Some(ComposerAction::Send(s)) if s.text == "keep me"
    ));
    assert_eq!(h.widget.take_action(), Some(ComposerAction::Attach));
    assert_eq!(h.widget.take_action(), None);
}
