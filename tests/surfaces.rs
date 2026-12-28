//! Surface behavior, geometry, contrast and opt-in visual gallery.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::widgets::{avatar::*, badge::*, card::*, list::*, navigation::*, table::*};
use rusty_gui::{
    Constraints, Event, Key, Modifiers, MouseButton, Pixmap, Point, Rect, Size, Theme, UiContext,
    Widget, audit_tree, font, png, scene::Primitive,
};

fn host<W: Widget>(widget: W, compact: bool) -> HeadlessHost<W> {
    HeadlessHost::new(widget, Theme::default_dark(), 368, 420, 2., compact)
}
fn key(k: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key: k,
        modifiers: Modifiers::default(),
    }
}
fn down(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn up(pos: Point) -> Event {
    Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn click<W: Widget>(h: &mut HeadlessHost<W>, pos: Point) {
    assert!(h.dispatch(&down(pos)).request_focus);
    assert!(h.dispatch(&up(pos)).handled);
}
fn entries() -> Vec<ListRowItem> {
    vec![
        ListRowItem::new("a", "Inbox")
            .with_badge("New")
            .with_meta("12")
            .with_description("Shared messages"),
        ListRowItem::new("b", "Archive").with_disabled(true),
        ListRowItem::new("c", "Drafts"),
    ]
}
fn strip() -> TileStrip {
    TileStrip::new(vec![
        Tile::new("Week"),
        Tile::new("Month"),
        Tile::new("Year"),
    ])
}
fn table() -> Table {
    Table::new(
        vec![
            TableColumn::new("name", "Name")
                .with_sortable(true)
                .with_width_fraction(2.),
            TableColumn::new("qty", "Count")
                .with_align(ColumnAlign::End)
                .with_sortable(true),
            TableColumn::new("team", "Team"),
        ],
        vec![
            TableRow::new("a", vec!["Pear".into(), "3".into(), "West".into()]),
            TableRow::new("b", vec!["Apple".into(), "2".into(), "North".into()]),
            TableRow::new("c", vec!["Pear".into(), "1".into(), "East".into()]),
        ],
    )
}
fn ids(t: &Table) -> Vec<&str> {
    t.rows().iter().map(|row| row.id.as_str()).collect()
}
fn details() -> Details {
    Details::new(vec![
        KeyValueItem::new("Owner", "Ada"),
        KeyValueItem::new("Team", "North"),
        KeyValueItem::new("Status", "Active"),
    ])
}
fn card() -> Card {
    Card::new()
        .with_title("Release")
        .with_subtitle("Next milestone")
        .with_aside_badge("Ready")
        .with_footer_text("Updated today")
}

#[test]
fn card_spacing_and_hierarchy() {
    let mut h = host(card(), false);
    for (v, pad) in [
        (CardVariant::Default, 20.),
        (CardVariant::Dense, 12.),
        (CardVariant::Flush, 0.),
        (CardVariant::Sunken, 20.),
    ] {
        h.widget = card().with_variant(v);
        let n = h.layout();
        assert_eq!(n.padding.left, pad);
        assert_eq!(n.children.len(), 4);
        assert!(h.audit().is_empty());
    }
}
#[test]
fn tile_and_chip_release_cancel_and_toggle() {
    macro_rules! check {
        ($w:expr) => {{
            let mut h = host($w, false);
            let pt = h.layout().bounds.center();
            assert!(!h.dispatch(&key(Key::Enter)).handled);
            h.dispatch(&down(pt));
            assert!(h.widget.is_pressed());
            h.dispatch(&up(Point::new(0., 0.)));
            assert!(!h.widget.is_selected());
            click(&mut h, pt);
            assert!(h.widget.is_selected());
            h.dispatch(&key(Key::Character(' ')));
            assert!(!h.widget.is_selected());
            h.dispatch(&key(Key::Enter));
            assert!(h.widget.is_selected());
            h.widget.set_disabled(true);
            assert!(!h.dispatch(&down(pt)).handled);
            assert!(!h.dispatch(&key(Key::Enter)).handled);
        }};
    }
    check!(Tile::new("Option"));
    check!(Chip::new("Filter").with_count(5));
}
#[test]
fn strip_single_selection_and_navigation() {
    let mut h = host(strip(), true);
    let pt = h.layout().children[1].bounds.center();
    click(&mut h, pt);
    assert_eq!(h.widget.selected_index(), Some(1));
    for (k, i) in [
        (Key::ArrowRight, 2),
        (Key::ArrowLeft, 1),
        (Key::Home, 0),
        (Key::End, 2),
        (Key::Enter, 2),
    ] {
        assert!(h.dispatch(&key(k)).handled);
        assert_eq!(h.widget.selected_index(), Some(i));
    }
}
#[test]
fn list_skips_disabled_and_cancels_cross_row_presses() {
    for variant in [
        ListVariant::Default,
        ListVariant::Dense,
        ListVariant::Inset,
        ListVariant::Plain,
    ] {
        let mut h = host(List::new(entries()).with_variant(variant), false);
        let n = h.layout();
        let a = n.children[0].bounds.center();
        let b = n.children[1].bounds.center();
        let c = n.children[2].bounds.center();
        assert!(h.dispatch(&Event::PointerMove(a)).needs_repaint);
        assert_eq!(h.widget.hovered_index(), Some(0));
        assert!(!h.dispatch(&down(b)).handled);
        h.dispatch(&down(a));
        h.dispatch(&up(c));
        assert_eq!(h.widget.selected_index(), None);
        click(&mut h, c);
        assert_eq!(h.widget.selected_index(), Some(2));
        for (k, i) in [
            (Key::ArrowUp, 0),
            (Key::ArrowDown, 2),
            (Key::Home, 0),
            (Key::End, 2),
            (Key::Enter, 2),
        ] {
            assert!(h.dispatch(&key(k)).handled);
            assert_eq!(h.widget.selected_index(), Some(i));
        }
    }
}
#[test]
fn stable_sort_restores_source_order_and_preserves_selected_id() {
    let mut h = host(table(), false);
    let n = h.layout();
    let header = n.children[0].bounds.center();
    let body = &n.children[3];
    click(&mut h, body.children[0].bounds.center());
    click(&mut h, header);
    assert_eq!(
        h.widget.sort(),
        Some(TableSort {
            column: 0,
            direction: SortDirection::Asc
        })
    );
    assert_eq!(ids(&h.widget), ["b", "a", "c"]);
    assert_eq!(h.widget.selected_index(), Some(1));
    h.dispatch(&key(Key::Enter));
    assert_eq!(
        h.widget.sort().map(|s| s.direction),
        Some(SortDirection::Desc)
    );
    assert_eq!(ids(&h.widget), ["a", "c", "b"]);
    h.dispatch(&key(Key::Character(' ')));
    assert_eq!(h.widget.sort(), None);
    assert_eq!(ids(&h.widget), ["a", "b", "c"]);
    h.dispatch(&key(Key::ArrowRight));
    h.dispatch(&key(Key::Enter));
    assert_eq!(ids(&h.widget), ["c", "b", "a"]);
    assert!(!h.dispatch(&down(n.children[2].bounds.center())).handled);
}
#[test]
fn table_header_gaps_separate_sort_targets_without_spacing_desktop_rows() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut h = HeadlessHost::new(table(), theme.clone(), 368, 420, 2., compact);
            let findings = h.audit();
            assert!(findings.is_empty(), "{findings:?}");
            let n = h.layout();
            let gap = if compact {
                theme.spacing.touch_gap
            } else {
                theme.spacing.s2
            };
            for pair in n.children[..3].windows(2) {
                let left = pair[0].bounds;
                let right = pair[1].bounds;
                assert!((right.x - left.right() - gap).abs() < 0.01);
                let between = Point::new(left.right() + gap / 2., left.center().y);
                h.dispatch(&down(between));
                h.dispatch(&up(between));
                assert_eq!(h.widget.sort(), None);
            }
            let rows = &n.children[3].children;
            if !compact {
                assert_eq!(rows[0].bounds.bottom(), rows[1].bounds.y);
                for (cell, header) in rows[0].children.iter().zip(&n.children) {
                    assert_eq!(cell.bounds.x, header.bounds.x);
                    assert_eq!(cell.bounds.width, header.bounds.width);
                }
            }
            click(&mut h, n.children[1].bounds.center());
            assert_eq!(h.widget.sort().map(|s| s.column), Some(1));
            h.dispatch(&key(Key::ArrowLeft));
            h.dispatch(&key(Key::Enter));
            assert_eq!(h.widget.sort().map(|s| s.column), Some(0));
        }
    }
}
#[test]
fn table_divider_spans_the_gap_below_the_final_header_line() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for width in [220, 368] {
                let mut h = HeadlessHost::new(table(), theme.clone(), width, 460, 2., compact);
                let findings = h.audit();
                assert!(findings.is_empty(), "{findings:?}");
                let n = h.layout();
                let bottom = n.children[2].bounds.bottom();
                let body = n.children[3].bounds;
                let image = h.render();
                let y = ((bottom + body.y) * 0.5 * h.scale_factor) as u32;
                for x in (body.x * h.scale_factor) as u32..(body.right() * h.scale_factor) as u32 {
                    assert_eq!(image.pixel(x, y), theme.palette.border_subtle);
                }
            }
        }
    }
}
#[test]
fn table_navigation_and_stacked_labels() {
    for compact in [true, false] {
        let mut h = host(table(), compact);
        let n = h.layout();
        let row = &n.children[3].children[0];
        assert_eq!(row.children[1].bounds.y > row.children[0].bounds.y, compact);
        if compact {
            assert!(row.bounds.height >= 44.);
            assert_eq!(row.children[0].children[0].label, "Name");
        }
        click(&mut h, row.bounds.center());
        assert_eq!(h.widget.selected_index(), Some(0));
        h.dispatch(&key(Key::ArrowDown));
        assert_eq!(h.widget.selected_index(), Some(1));
        h.dispatch(&key(Key::ArrowUp));
        assert_eq!(h.widget.selected_index(), Some(0));
        h.dispatch(&key(Key::ArrowUp));
        h.dispatch(&key(Key::Enter));
        assert_eq!(ids(&h.widget), ["b", "a", "c"]);
    }
}
#[test]
fn avatar_identity_size_and_status_silhouettes() {
    assert_eq!(avatar_initials("  "), "?");
    assert_eq!(avatar_initials("ada"), "A");
    assert_eq!(avatar_initials(" élise de   ley "), "ÉL");
    for theme in [Theme::default_dark(), Theme::default_light()] {
        let tint = avatar_tint("Ada", &theme);
        assert_eq!(tint, avatar_tint("Ada", &theme));
        assert_ne!(tint, avatar_tint("Grace", &theme));
        assert!(tint.contrast_ratio(theme.palette.text) >= 4.5);
    }
    for (size, w) in [
        (AvatarSize::Sm, 24.),
        (AvatarSize::Md, 32.),
        (AvatarSize::Lg, 48.),
    ] {
        let mut silhouettes = vec![];
        for status in [
            AvatarStatus::Online,
            AvatarStatus::Idle,
            AvatarStatus::Busy,
            AvatarStatus::Offline,
        ] {
            let mut h = host(
                Avatar::new("Ada Lovelace")
                    .with_size(size)
                    .with_status(status),
                false,
            );
            assert_eq!(
                h.widget
                    .measure(Constraints::loose(h.viewport().size()), &h.context())
                    .width,
                w
            );
            let status = h.layout().children[0].bounds;
            let image = h.render();
            let mut mask = vec![];
            for y in (status.y * 2.) as u32..(status.bottom() * 2.) as u32 {
                for x in (status.x * 2.) as u32..(status.right() * 2.) as u32 {
                    mask.push(image.pixel(x, y).contrast_ratio(h.theme.palette.bg) >= 3.);
                }
            }
            assert!(!silhouettes.contains(&mask));
            silhouettes.push(mask);
        }
    }
}
#[test]
fn header_empty_state_and_toolbar_actions() {
    macro_rules! action {
        ($w:expr) => {{
            let mut h = host($w, true);
            let n = h.layout();
            let pt = n
                .children
                .iter()
                .find(|c| c.interactive)
                .map(|c| c.bounds.center())
                .unwrap_or_default();
            click(&mut h, pt);
            assert!(h.widget.was_clicked());
            assert!(!h.widget.was_clicked());
            h.dispatch(&key(Key::Enter));
            assert!(h.widget.was_clicked());
        }};
    }
    action!(PageHeader::new("Reports").with_action("Add"));
    action!(EmptyState::new("No data", "Create a report").with_action("Create"));
    let mut h = host(
        Toolbar::new(vec!["Add".into(), "Edit".into()]).with_spacer(1),
        true,
    );
    let n = h.layout();
    assert_eq!(n.children[1].bounds.right(), n.bounds.right());
    click(&mut h, n.children[0].bounds.center());
    assert_eq!(h.widget.take_action(), Some(0));
    h.dispatch(&key(Key::ArrowRight));
    h.dispatch(&key(Key::Enter));
    assert_eq!(h.widget.take_action(), Some(1));
}
#[test]
fn responsive_details_and_split_view_back() {
    let mut h = host(details(), false);
    h.width = 780;
    let wide = h.layout();
    assert_eq!(wide.children[0].bounds.y, wide.children[1].bounds.y);
    h.width = 320;
    h.compact = true;
    let narrow = h.layout();
    assert!(narrow.children[0].bounds.y < narrow.children[1].bounds.y);
    let mut h = host(SplitView::new(entries()), false);
    h.width = 780;
    let wide = h.layout();
    assert_eq!(wide.children.len(), 2);
    assert!(wide.children[0].bounds.right() < wide.children[1].bounds.x);
    h.compact = true;
    h.width = 320;
    let n = h.layout();
    assert_eq!(n.children.len(), 1);
    click(&mut h, n.children[0].children[2].bounds.center());
    assert!(h.widget.showing_detail());
    assert_eq!(h.audit(), []);
    let back = h.layout().children[0].bounds.center();
    click(&mut h, back);
    assert!(!h.widget.showing_detail());
    h.dispatch(&key(Key::Home));
    h.dispatch(&key(Key::Enter));
    assert!(h.widget.showing_detail());
    h.dispatch(&key(Key::Escape));
    assert!(!h.widget.showing_detail());
}
fn widgets() -> Vec<Box<dyn Widget>> {
    vec![
        Box::new(
            PageHeader::new("Overview")
                .with_subtitle("Workspace")
                .with_action("Add"),
        ),
        Box::new(Toolbar::new(vec!["Edit".into(), "Share".into(), "More".into()]).with_spacer(2)),
        Box::new(Eyebrow::new("Summary")),
        Box::new(SectionTitle::new("Projects")),
        Box::new(card()),
        Box::new(Tile::new("Pinned").with_selected(true)),
        Box::new(strip()),
        Box::new(List::new(entries()).with_variant(ListVariant::Inset)),
        Box::new(table()),
        Box::new(Badge::new("Active").with_tone(Tone::Success).with_dot(true)),
        Box::new(Dot::new(Tone::Danger)),
        Box::new(Chip::new("Open").with_count(4).with_selected(true)),
        Box::new(Notice::new("Storage", "Review your saved files.").with_tone(Tone::Warning)),
        Box::new(
            Notice::new(
                "Sign out everywhere",
                "Every device signs in again after this change. Open drafts stay on the device that \
                 wrote them, so save anything you need elsewhere before you continue.",
            )
            .with_tone(Tone::Info),
        ),
        Box::new(
            Avatar::new("Ada Lovelace")
                .with_status(AvatarStatus::Busy)
                .with_size(AvatarSize::Lg),
        ),
        Box::new(details()),
        Box::new(SplitView::new(entries())),
        Box::new(EmptyState::new("No drafts", "Create your first draft.").with_action("Create")),
    ]
}
#[test]
fn audit_all_modes_targets_and_tones() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut all = widgets();
            for tone in [
                Tone::Neutral,
                Tone::Accent,
                Tone::Success,
                Tone::Warning,
                Tone::Danger,
                Tone::Info,
            ] {
                all.push(Box::new(Notice::new("Heads up", "Message").with_tone(tone)));
                all.push(Box::new(Badge::new("Label").with_tone(tone).with_dot(true)));
                all.push(Box::new(Dot::new(tone)));
            }
            for v in [
                ListVariant::Inset,
                ListVariant::Plain,
                ListVariant::Default,
                ListVariant::Dense,
            ] {
                all.push(Box::new(List::new(entries()).with_variant(v)));
            }
            for w in &mut all {
                let ctx = UiContext {
                    theme: &theme,
                    compact,
                    focused: Some(w.id()),
                    scale_factor: 2.,
                    focus_visible: true,
                };
                let max = Size::new(if compact { 288. } else { 680. }, 600.);
                let size = w.measure(Constraints::loose(max), &ctx);
                let r = Rect::from_origin_size(Point::new(8., 8.), size);
                let n = w.layout(r, &ctx);
                let findings = audit_tree(&n, r, compact);
                assert!(findings.is_empty(), "{:?}: {findings:?}", n.label);
                let mut pix = Pixmap::new(
                    size.width.ceil() as u32 + 16,
                    size.height.ceil() as u32 + 16,
                    2.,
                );
                w.paint(&mut pix.canvas(), &ctx);
            }
        }
    }
}

#[test]
fn narrow_desktop_table_reflows_instead_of_overlapping_columns() {
    let mut h = host(
        Table::new(
            (0..8)
                .map(|i| TableColumn::new(i.to_string(), "Field").with_sortable(true))
                .collect(),
            vec![TableRow::new("row", vec!["Cell".into(); 8])],
        ),
        false,
    );
    h.width = 220;
    let findings = h.audit();
    assert!(findings.is_empty(), "{findings:?}");
}
#[test]
fn scroll_to_end_and_back_uses_the_displayed_rows() {
    let mut h = host(
        List::new(
            (0..10000)
                .map(|i| ListRowItem::new(i.to_string(), "Item"))
                .collect(),
        ),
        true,
    );
    let n = h.layout();
    assert!(n.children.len() < 12);
    click(&mut h, n.children[0].bounds.center());
    h.dispatch(&key(Key::End));
    assert_eq!(h.widget.selected_index(), Some(9999));
    assert!(h.audit().is_empty());
    let n = h.layout();
    let pos = n.children[n.children.len() - 2].bounds.center();
    click(&mut h, pos);
    assert_eq!(h.widget.selected_index(), Some(9998));
    h.dispatch(&Event::Scroll {
        pos,
        modifiers: Modifiers::default(),
        delta_x: 0.,
        delta_y: -52.,
    });
    click(&mut h, pos);
    assert_eq!(h.widget.selected_index(), Some(9997));
    h.dispatch(&key(Key::Home));
    assert_eq!(h.layout().children[0].label, "0");
}
#[test]
fn overflow_tiles_are_reachable_with_pointer_and_keyboard() {
    let mut h = host(
        TileStrip::new((0..12).map(|i| Tile::new(i.to_string())).collect()),
        true,
    );
    let n = h.layout();
    let pos = n.bounds.center();
    assert!(
        h.dispatch(&Event::Scroll {
            pos,
            modifiers: Modifiers::default(),
            delta_x: 1000.,
            delta_y: 0.
        })
        .handled
    );
    let n = h.layout();
    let last = &n.children[n.children.len() - 1];
    assert_eq!(last.label, "11");
    click(&mut h, last.bounds.center());
    assert_eq!(h.widget.selected_index(), Some(11));
    h.dispatch(&key(Key::Home));
    assert_eq!(h.layout().children[0].label, "0");
}
#[test]
#[ignore = "writes a 2x visual gallery to the private evidence directory"]
fn render_surfaces() -> std::io::Result<()> {
    std::fs::create_dir_all(".private/evidence")?;
    for (mode, theme) in [
        ("dark", Theme::default_dark()),
        ("light", Theme::default_light()),
    ] {
        let mut pix = Pixmap::new(916, 2200, 2.);
        let mut c = pix.canvas();
        c.clear(theme.palette.bg);
        for (x, w, compact) in [(20., 520., false), (568., 328., true)] {
            let mut y = 20.;
            for mut widget in widgets() {
                let ctx = UiContext {
                    theme: &theme,
                    compact,
                    focused: Some(widget.id()),
                    scale_factor: 2.,
                    focus_visible: true,
                };
                let size = widget.measure(Constraints::loose(Size::new(w, 600.)), &ctx);
                let r = Rect::from_origin_size(Point::new(x, y), size);
                let n = widget.layout(r, &ctx);
                assert!(audit_tree(&n, r, compact).is_empty());
                widget.paint(&mut c, &ctx);
                y += size.height + 20.;
            }
            assert!(y <= 2200., "{y}");
        }
        png::write_png(format!(".private/evidence/surfaces-{mode}.png"), &pix)?;
    }
    Ok(())
}
/// Body lines as painted, below the title: text, left edge and width.
fn painted_body<W: Widget>(widget: W, width: u32) -> (Vec<(String, f32, f32)>, f32) {
    let mut h = HeadlessHost::new(widget, Theme::default_dark(), width, 900, 1., false);
    let body = h.layout().children[1].bounds;
    let left = body.x;
    let lines = h
        .record_scene()
        .commands
        .iter()
        .filter_map(|c| match &c.primitive {
            Primitive::TextRun(run) => Some(run),
            _ => None,
        })
        .filter(|run| run.origin.y >= body.y - 1.)
        .map(|run| {
            let w = font::measure_text(&run.text, run.font_size, run.weight).width;
            (run.text.clone(), run.origin.x, w)
        })
        .collect();
    (lines, left)
}

#[test]
fn the_title_of_an_empty_screen_or_a_notice_is_whole_in_a_narrow_place() {
    let (title, body) = ("Make this board your own", "Arrange the cards as you like.");
    for width in 140..400 {
        let shown: [Box<dyn Widget>; 2] = [
            Box::new(EmptyState::new(title, body)),
            Box::new(Notice::new(title, body)),
        ];
        for widget in shown {
            let mut h = HeadlessHost::new(widget, Theme::default_dark(), width, 900, 1., false);
            let at = h.layout().children[0].bounds;
            assert!(h.audit().is_empty(), "{width}: {:?}", h.audit());
            let scene = h.record_scene();
            let runs = scene.commands.iter().filter_map(|c| match &c.primitive {
                Primitive::TextRun(run) => Some(run),
                _ => None,
            });
            let lines = runs
                .filter(|run| at.contains(run.origin))
                .map(|run| run.text.trim_end());
            assert_eq!(lines.collect::<Vec<_>>().join(" "), title, "{width}");
        }
    }
}

#[test]
fn wrapped_messages_start_each_line_at_a_word_and_never_shorten_it() {
    let body = "Every device signs in again after this change, so save open drafts first.";
    let mut wrapped = 0;
    for width in 180..420 {
        let (lines, left) = painted_body(Notice::new("Sign out everywhere", body), width);
        let shown: Vec<&str> = lines.iter().map(|l| l.0.as_str()).collect();
        assert_eq!(shown.join(" "), body, "{width}");
        for (text, x, _) in &lines {
            assert_eq!(*x, left, "{width}: {text:?}");
        }
        wrapped += usize::from(lines.len() > 1);

        // Centred lines balance on their words, not on the space that ended them.
        let (lines, _) = painted_body(EmptyState::new("No drafts", body), width);
        let shown: Vec<&str> = lines.iter().map(|l| l.0.as_str()).collect();
        assert_eq!(shown.join(" "), body, "{width}");
        for (text, x, w) in &lines {
            let middle = x + w * 0.5;
            assert!(
                (middle - width as f32 * 0.5).abs() < 0.6,
                "{width}: {text:?}"
            );
        }
    }
    assert!(wrapped > 200, "the message must wrap");
}

#[test]
fn sidebar_preserves_short_descriptions_beside_badges() {
    let mut h = host(SplitView::new(entries()), false);
    h.width = 568;
    let n = h.layout();
    let desc = &n.children[0].children[0].children[1];
    let width = rusty_gui::font::measure_text(
        &desc.label,
        h.theme.type_scale.label,
        rusty_gui::FontWeight::Medium,
    )
    .width;
    assert!(
        desc.bounds.width >= width,
        "available {} needed {width}",
        desc.bounds.width
    );
}
#[test]
fn header_boundaries_activate_only_one_sort() {
    let mut h = host(table(), false);
    let n = h.layout();
    let r = n.children[0].bounds;
    let next = n.children[1].bounds;
    click(&mut h, Point::new(r.right() - 0.25, r.center().y));
    assert_eq!(h.widget.sort().map(|s| s.column), Some(0));
    let edge = Point::new(r.right(), r.center().y);
    let before = h.widget.sort();
    h.dispatch(&down(edge));
    h.dispatch(&up(edge));
    assert_eq!(h.widget.sort(), before);
    click(&mut h, Point::new(next.x, next.center().y));
    assert_eq!(h.widget.sort().map(|s| s.column), Some(1));
}
#[test]
fn uppercase_expansion_still_uses_one_initial_per_word() {
    assert_eq!(avatar_initials("ßeta"), "S");
}

#[test]
fn list_rejects_its_trailing_edge() {
    let mut h = host(List::new(entries()), false);
    let r = h.layout().children[0].bounds;
    assert!(
        !h.dispatch(&down(Point::new(r.right(), r.center().y)))
            .handled
    );
    click(&mut h, Point::new(r.right() - 0.25, r.center().y));
    assert_eq!(h.widget.selected_index(), Some(0));
}

#[test]
fn page_keys_move_a_screen_of_rows_through_long_lists_and_tables() {
    let theme = Theme::default_dark();
    let mut ctx = UiContext {
        theme: &theme,
        compact: false,
        scale_factor: 2.,
        focused: None,
        focus_visible: true,
    };
    let area = Rect::new(0., 0., 400., 400.);
    let items = (0..1000)
        .map(|i| ListRowItem::new(i.to_string(), format!("Row {i}")))
        .collect();
    let mut list = List::new(items);
    ctx.focused = Some(list.id());
    list.layout(area, &ctx);
    list.handle_event(&key(Key::Home), &ctx);
    list.handle_event(&key(Key::PageDown), &ctx);
    let page = list.selected_index().unwrap();
    assert!(page > 1 && page < 20, "{page}");
    list.handle_event(&key(Key::PageDown), &ctx);
    assert_eq!(list.selected_index(), Some(page * 2));
    list.handle_event(&key(Key::PageUp), &ctx);
    assert_eq!(list.selected_index(), Some(page));

    let rows = (0..1000)
        .map(|i| TableRow::new(i.to_string(), vec![format!("Row {i}")]))
        .collect();
    let mut table = Table::new(vec![TableColumn::new("name", "Name")], rows);
    ctx.focused = Some(table.id());
    table.layout(area, &ctx);
    table.handle_event(&key(Key::ArrowDown), &ctx);
    table.handle_event(&key(Key::ArrowDown), &ctx);
    let start = table.selected_index().unwrap();
    table.handle_event(&key(Key::PageDown), &ctx);
    assert!(table.selected_index().unwrap() > start + 1);
    table.handle_event(&key(Key::PageUp), &ctx);
    assert_eq!(table.selected_index(), Some(start));
}
