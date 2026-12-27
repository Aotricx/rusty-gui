use rusty_gui::{
    input::{PointerInfo, PointerKind},
    platform::headless::HeadlessHost,
    prelude::*,
};

pub fn modes(mut check: impl FnMut(Theme, u32, bool)) {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (width, compact) in [(700, false), (320, true), (390, true)] {
            check(theme.clone(), width, compact);
            let mut dense = theme.clone();
            dense.spacing = Spacing::for_density(Density::Compact);
            check(dense, width, compact);
        }
    }
}

pub fn activate<W: Widget>(host: &mut HeadlessHost<W>, name: &str) {
    if !host.compact {
        host.click_on(name).unwrap();
        return;
    }
    let pos = host
        .accessibility_tree()
        .find_by_name(name)
        .unwrap()
        .bounds
        .center();
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    for (time, event) in [
        (
            0,
            Event::PointerDown {
                pos,
                button,
                modifiers,
            },
        ),
        (
            50,
            Event::PointerUp {
                pos,
                button,
                modifiers,
            },
        ),
    ] {
        host.dispatch_pointer(&event, PointerInfo::new(time, PointerKind::Touch));
    }
    host.layout();
}
