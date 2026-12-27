use rusty_gui::prelude::*;

fn split(axis: Axis) -> PaneGrid {
    let body = Card::new()
        .with_title("Field notes")
        .with_subtitle("Observations at low tide");
    let details = Card::new()
        .with_title("Details")
        .with_subtitle("Ada Lovelace");
    let mut panes = PaneGrid::new(body);
    let first = panes.first_pane();
    let Some(dock) = panes.split(first, axis, details) else {
        return panes;
    };
    let s = Theme::default_dark().spacing;
    let minimum = s.s8 * 3.;
    panes.set_limits(
        first,
        Limits {
            min: Size::new(s.s8 * 6., minimum),
            ..Limits::NONE
        },
    );
    panes.set_limits(
        dock,
        Limits {
            min: Size::new(s.s8 * 5., minimum),
            max: axis.pack_size(s.s8 * 9., f32::INFINITY),
        },
    );
    let desired = if axis == Axis::Horizontal {
        s.s8 * 7.
    } else {
        minimum
    };
    panes.size_to(dock, axis, desired);
    panes
}
pub fn sample() -> Box<dyn Widget> {
    Box::new(Responsive::new(
        split(Axis::Vertical),
        split(Axis::Horizontal),
    ))
}
