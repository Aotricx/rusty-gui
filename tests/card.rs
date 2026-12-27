//! Cards in a responsive catalog.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*, scene::Primitive};

const COPY: &str = "Find a time to meet with everyone on your team. See working hours across time zones and share the best time without leaving your conversation.";

fn catalog() -> Card {
    Card::new()
        .with_action(true)
        .with_icon(IconName::Mail)
        .with_title("Meet")
        .with_aside_badge("New")
        .with_subtitle(COPY)
        .with_subtitle_lines(3)
        .with_footer_text("By Acme")
}

#[test]
fn one_target_for_the_whole_card_by_keyboard_pointer_touch_and_reader() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for (compact, width) in [(false, 680), (true, 320)] {
            let meet = shared(catalog());
            let grid = Grid::fitting(240.)
                .push(meet.clone())
                .push(Card::new().with_title("Information"))
                .push(
                    Card::new()
                        .with_action(true)
                        .with_title("Photos")
                        .with_avatar(Avatar::new("Ada")),
                );
            let mut h = HeadlessHost::new(grid, theme.clone(), width, 620, 2., compact)
                .with_padding(Insets::all(12.));
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let tree = h.accessibility_tree();
            let row = tree.find_by_name("Meet").unwrap();
            assert_eq!(row.access_role, AccessRole::Button);
            assert!(row.children.is_empty());
            let description = row.description.as_deref().unwrap();
            for text in [COPY, "New", "By Acme"] {
                assert!(description.contains(text));
            }
            assert_eq!(
                tree.iter()
                    .filter(|node| node.access_role == AccessRole::Button)
                    .count(),
                2
            );
            let ring = |h: &mut HeadlessHost<Grid>| {
                h.record_scene().commands.iter().any(|cmd| {
                    matches!(&cmd.primitive, Primitive::Quad(q)
                        if q.border == theme.palette.focus && q.bounds.width > row.bounds.width)
                })
            };
            let filled = |h: &mut HeadlessHost<Grid>, color| {
                h.record_scene().commands.iter().any(|cmd| {
                    matches!(&cmd.primitive, Primitive::Quad(q)
                        if q.bounds == row.bounds && q.fill == color)
                })
            };
            h.press_key(Key::Tab);
            assert!(ring(&mut h));
            for key in [Key::Enter, Key::Character(' ')] {
                h.press_key(key);
                assert!(meet.borrow_mut().was_clicked());
                assert!(!meet.borrow_mut().was_clicked());
            }
            h.perform_accessibility_action(row.id, &AccessAction::Press);
            assert!(meet.borrow_mut().was_clicked());
            let pos = Point::new(row.bounds.center().x, row.bounds.bottom() - 12.);
            let info = PointerInfo::new(
                1,
                if compact {
                    PointerKind::Touch
                } else {
                    PointerKind::Mouse
                },
            );
            h.dispatch(&Event::PointerMove(pos));
            assert!(filled(&mut h, theme.palette.hover));
            let down = Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            };
            let up = |pos| Event::PointerUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            };
            assert!(h.dispatch_pointer(&down, info).needs_repaint);
            assert!(!ring(&mut h));
            assert!(filled(&mut h, theme.palette.press));
            assert!(!meet.borrow_mut().was_clicked());
            h.dispatch_pointer(&up(Point::new(0., 0.)), info);
            assert!(!meet.borrow_mut().was_clicked());
            h.dispatch_pointer(&down, info);
            h.dispatch_pointer(&up(pos), info);
            assert!(meet.borrow_mut().was_clicked());
        }
    }
}

#[test]
fn fitting_grid_wraps_the_description_and_keeps_both_footers_aligned() {
    let mut h = HeadlessHost::new(
        Grid::fitting(240.).push(catalog()).push(
            catalog()
                .with_title("Mail")
                .with_subtitle("Read messages.")
                .with_footer_text("By Ada"),
        ),
        Theme::default_light(),
        560,
        440,
        2.,
        false,
    );
    let measure = |w| catalog().measure(Constraints::loose(Size::new(w, 440.)), &h.context());
    assert!(measure(260.).height > measure(820.).height);
    let grid = h.layout();
    assert_eq!(
        grid.children[0].bounds.height,
        grid.children[1].bounds.height
    );
    let scene = h.record_scene();
    let runs: Vec<_> = scene
        .commands
        .iter()
        .filter_map(|cmd| match &cmd.primitive {
            Primitive::TextRun(t) => Some(t),
            _ => None,
        })
        .collect();
    let first = runs
        .iter()
        .position(|t| t.text.starts_with("Find"))
        .unwrap();
    assert!(runs[first + 2].text.ends_with('…'));
    let y = |text| runs.iter().find(|t| t.text == text).unwrap().origin.y;
    assert_eq!(y("By Acme"), y("By Ada"));
    assert!(y("By Acme") > runs[first + 2].origin.y);
}
