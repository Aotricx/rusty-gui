use rusty_gui::{platform::headless::HeadlessHost, *};
pub fn date() -> SimpleDate {
    SimpleDate::new(2026, 4, 1).unwrap()
}
pub fn key<W: Widget>(host: &mut HeadlessHost<W>, key: Key) {
    host.dispatch(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
        keypad: false,
    });
    host.layout();
}
pub fn tap<W: Widget>(host: &mut HeadlessHost<W>, pos: Point, touch: bool) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    let info = PointerInfo::new(
        100,
        if touch {
            PointerKind::Touch
        } else {
            PointerKind::Mouse
        },
    );
    host.dispatch_pointer(
        &Event::PointerDown {
            pos,
            button,
            modifiers,
        },
        info,
    );
    host.dispatch_pointer(
        &Event::PointerUp {
            pos,
            button,
            modifiers,
        },
        info,
    );
    host.layout();
}
pub fn check<W: Widget>(host: &mut HeadlessHost<W>) {
    let findings = host.audit();
    assert!(findings.is_empty(), "{findings:#?}");
}
