//! Regression coverage for narrow agent and data layouts.
use rusty_gui::{platform::headless::HeadlessHost, scene::Primitive, widgets::agent::*, *};

fn modes(mut test: impl FnMut(&UiContext<'_>)) {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            test(&UiContext {
                theme: &theme,
                compact,
                focused: None,
                scale_factor: 2.,
                focus_visible: false,
            });
        }
    }
}
fn fit(w: &mut impl Widget, width: f32, ctx: &UiContext<'_>) -> LayoutNode {
    let size = w.measure(Constraints::loose(Size::new(width, 900.)), ctx);
    let bounds = Rect::from_origin_size(Point::new(12., 12.), size);
    let node = w.layout(bounds, ctx);
    let findings = audit_tree(&node, bounds, ctx.compact);
    assert!(findings.is_empty(), "{findings:?}");
    node
}
fn gap(c: &UiContext<'_>) -> f32 {
    if c.compact {
        c.theme.spacing.touch_gap
    } else {
        c.theme.spacing.s1
    }
}
#[test]
fn rounded_rows_have_real_gaps_and_ignore_clicks_between_items() {
    modes(|ctx| {
        let mut list = List::new(vec![
            ListRowItem::new("a", "Oak"),
            ListRowItem::new("b", "Ash"),
        ])
        .with_variant(ListVariant::Plain);
        let n = fit(&mut list, 288., ctx);
        let a = n.children[0].bounds;
        let b = n.children[1].bounds;
        assert!(b.y - a.bottom() >= gap(ctx));
        let mut tree = FileTree::new(vec![FileNode::file("oak"), FileNode::file("ash")]);
        let n = fit(&mut tree, 288., ctx);
        let a = n.children[0].bounds;
        let b = n.children[1].bounds;
        assert!(b.y - a.bottom() >= gap(ctx));
        let pos = Point::new(a.center().x, (a.bottom() + b.y) * 0.5);
        let down = |pos| Event::PointerDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        };
        assert!(!tree.handle_event(&down(pos), ctx).handled);
        assert!(tree.handle_event(&down(b.center()), ctx).handled);
        assert_eq!(tree.selected_index(), 1);
    });
}
#[test]
fn attachments_do_not_escape_short_bubbles() {
    modes(|ctx| {
        let mut m =
            Message::user("OK").with_attachments(["coastal-survey-December-draft.pdf", "B", "C"]);
        let h = m.fit(288., ctx);
        let r = Rect::new(0., 0., 288., h);
        let n = m.layout(r, ctx);
        assert!(
            n.children
                .iter()
                .all(|a| a.bounds.right() <= r.right() + 0.01),
            "{:?}",
            n.children
                .iter()
                .map(|a| (&a.label, a.bounds))
                .collect::<Vec<_>>()
        );
        assert!(n.children.iter().any(|a| a.label == "+2"));
        assert!(audit_tree(&n, r, ctx.compact).is_empty());
    });
}
fn toolbar() -> MessageActions {
    use MessageAction::*;
    MessageActions::new([Copy, Regenerate, Edit, Like, Dislike, React])
        .with_branches(2, 3)
        .with_reactions([
            "Helpful",
            "Excellent",
            "Thank you",
            "OK",
            "Review",
            "Discuss",
        ])
}
#[test]
fn message_actions_and_reactions_wrap_inside_viewport() {
    modes(|ctx| {
        let mut actions = toolbar();
        let viewport = Rect::new(0., 0., 320., 650.);
        actions.set_revealed(true);
        actions.set_viewport(viewport);
        let mut n = fit(&mut actions, 288., ctx);
        let b = n.bounds;
        assert!(
            n.children
                .iter()
                .all(|ch| ch.bounds.right() <= b.right() + 0.01)
        );
        let pos = n
            .children
            .iter()
            .find(|ch| ch.label == "Add reaction")
            .unwrap()
            .bounds
            .center();
        let button = MouseButton::Left;
        let modifiers = Modifiers::default();
        actions.handle_event(
            &Event::PointerDown {
                pos,
                button,
                modifiers,
            },
            ctx,
        );
        actions.handle_event(
            &Event::PointerUp {
                pos,
                button,
                modifiers,
            },
            ctx,
        );
        assert!(actions.is_picker_open());
        n = actions.layout(b, ctx);
        let errors = audit_tree(&n, viewport, ctx.compact);
        assert!(errors.is_empty(), "{errors:?}");
        let picker = n.children.iter().find(|a| a.label == "Reactions").unwrap();
        let last = picker.children.last().unwrap().bounds;
        assert!(last.y >= picker.children[0].bounds.bottom() + gap(ctx));
        assert!(last.bottom() <= picker.bounds.bottom());
        let pos = last.center();
        actions.handle_event(
            &Event::PointerDown {
                pos,
                button,
                modifiers,
            },
            ctx,
        );
        actions.handle_event(
            &Event::PointerUp {
                pos,
                button,
                modifiers,
            },
            ctx,
        );
        assert_eq!(actions.take_event(), Some(MessageActionEvent::React(5)));
    });
}
#[test]
fn artifact_title_has_its_own_space_above_wrapped_actions() {
    modes(|ctx| {
        let mut card = ArtifactCard::markdown("Field notes.md", "Review").with_preview_height(144.);
        let n = fit(&mut card, 248., ctx);
        let open = card.action_bounds(ArtifactAction::Open);
        assert!(open.y >= n.bounds.y + ctx.control_height() + gap(ctx));
        assert!((card.preview_bounds().height - 144.).abs() < 0.01);
        let mut host = HeadlessHost::new(
            card,
            ctx.theme.clone(),
            272,
            n.bounds.height.ceil() as u32 + 24,
            2.,
            ctx.compact,
        )
        .with_padding(Insets::all(12.));
        let scene = host.record_scene();
        assert!(scene.commands.iter().any(
            |cmd| matches!(&cmd.primitive,Primitive::TextRun(text) if text.text=="Field notes.md")
        ));
    });
}
#[test]
fn narrow_table_labels_indicate_truncation_and_keep_their_accessible_names() {
    modes(|ctx| {
        let title = "Processing results from the north shore";
        let mut host = HeadlessHost::new(
            Table::new(
                vec![TableColumn::new("a", title).with_sortable(true)],
                vec![TableRow::new("1", vec![title.into()])],
            ),
            ctx.theme.clone(),
            220,
            200,
            2.,
            ctx.compact,
        );
        assert!(host.audit().is_empty());
        assert_eq!(host.layout().children[0].label, title);
        let scene = host.record_scene();
        assert!(scene.commands.iter().any(
            |cmd| matches!(&cmd.primitive,Primitive::TextRun(text) if text.text.ends_with('…'))
        ));
    });
}

#[test]
#[ignore = "writes 2x visual checks in the private evidence directory"]
fn inspect_spacing() -> std::io::Result<()> {
    std::fs::create_dir_all(".private/evidence")?;
    for (name, theme) in [
        ("light", Theme::default_light()),
        ("dark", Theme::default_dark()),
    ] {
        let mut pix = Pixmap::new(640, 1260, 2.);
        let mut c = pix.canvas();
        c.clear(theme.palette.bg);
        for (x, compact) in [(16., false), (336., true)] {
            let ctx = UiContext {
                theme: &theme,
                compact,
                focused: None,
                scale_factor: 2.,
                focus_visible: false,
            };
            let mut message = Message::user("OK")
                .with_author("Ada")
                .with_timestamp("12:45 PM")
                .with_attachments(["coastal-survey-December-draft.pdf", "B", "C"]);
            message.fit(288., &ctx);
            let mut actions = toolbar();
            actions.set_revealed(true);
            let mut y = 16.;
            let widgets: Vec<Box<dyn Widget>> = vec![
                Box::new(
                    ArtifactCard::markdown(
                        "Field notes.md",
                        "## Project notes\n\nCheck the latest report.",
                    )
                    .with_preview_height(112.),
                ),
                Box::new(message),
                Box::new(actions),
                Box::new(FileTree::new(vec![
                    FileNode::file("Notes.txt"),
                    FileNode::file("Coastal survey and appraisal report 2024.pdf")
                        .with_change(FileChange::Modified),
                ])),
                Box::new(results()),
                Box::new(Table::new(
                    vec![
                        TableColumn::new("a", "Processing results from the north shore")
                            .with_sortable(true),
                    ],
                    vec![
                        TableRow::new("1", vec!["Reviewed".into()]),
                        TableRow::new("2", vec!["Pending".into()]),
                    ],
                )),
            ];
            for mut w in widgets {
                let size = w.measure(Constraints::loose(Size::new(288., 900.)), &ctx);
                let r = Rect::from_origin_size(Point::new(x, y), size);
                let n = w.layout(r, &ctx);
                assert!(audit_tree(&n, r, compact).is_empty());
                w.paint(&mut c, &ctx);
                y += r.height + theme.spacing.s4;
            }
            assert!(y <= 1260., "{y}");
        }
        png::write_png(format!(".private/evidence/spacing-{name}.png"), &pix)?;
    }
    Ok(())
}

fn results() -> TestResults {
    TestResults::new(vec![TestSuite::new(
        "Smoke",
        vec![TestCase::passed("Login", 1.), TestCase::skipped("Settings")],
    )])
}

#[test]
fn filters_keep_a_gap_before_the_first_suite() {
    modes(|ctx| {
        let mut results = results();
        let n = fit(&mut results, 288., ctx);
        let last = results.chip_bounds(StatusFilter::Skipped);
        assert!(last.right() <= n.bounds.right() - ctx.theme.spacing.s3);
        assert!(n.children[5].bounds.y >= last.bottom() + gap(ctx));
        let pos = last.center();
        let button = MouseButton::Left;
        let modifiers = Modifiers::default();
        results.handle_event(
            &Event::PointerDown {
                pos,
                button,
                modifiers,
            },
            ctx,
        );
        results.handle_event(
            &Event::PointerUp {
                pos,
                button,
                modifiers,
            },
            ctx,
        );
        assert_eq!(results.filter(), StatusFilter::Skipped);
    });
}

#[test]
fn short_plain_bubbles_center_the_glyphs_inside_the_selectable_area() {
    modes(|ctx| {
        for mut message in [Message::user("OK"), Message::system("OK")] {
            let h = message.fit(288., ctx);
            let n = message.layout(Rect::new(0., 0., 288., h), ctx);
            let text = &n.children[0];
            let glyphs = &text.children[0];
            assert!((text.bounds.center().x - glyphs.bounds.center().x).abs() <= 0.01);
            assert!((text.bounds.center().y - glyphs.bounds.center().y).abs() <= 0.01);
        }
    });
}
#[test]
fn preserve_action_groups_when_they_fit_one_full_row() {
    modes(|ctx| {
        let mut actions = toolbar();
        actions.set_revealed(true);
        let width = ctx.control_height() * 6. + gap(ctx) * 5.;
        let node = fit(&mut actions, width, ctx);
        let row = |name| {
            node.children
                .iter()
                .find(|a| a.label == name)
                .unwrap()
                .bounds
                .y
        };
        assert_eq!(row("Copy message"), row("Add reaction"));
    });
}

#[test]
fn file_status_marker_does_not_touch_truncated_name() {
    modes(|ctx| {
        let tree = FileTree::new(vec![
            FileNode::file("i".repeat(128)).with_change(FileChange::Modified),
        ]);
        let mut host = HeadlessHost::new(tree, ctx.theme.clone(), 320, 140, 2., ctx.compact);
        assert!(host.audit().is_empty());
        let scene = host.record_scene();
        let right = scene
            .commands
            .iter()
            .find_map(|cmd| match &cmd.primitive {
                Primitive::TextRun(t) if t.text.ends_with('…') => {
                    Some(t.origin.x + font::measure_text(&t.text, t.font_size, t.weight).width)
                }
                _ => None,
            })
            .unwrap();
        let left = scene
            .commands
            .iter()
            .find_map(|cmd| match &cmd.primitive {
                Primitive::Circle(c) if c.radius == ctx.theme.spacing.s1 => {
                    Some(c.center.x - c.radius)
                }
                _ => None,
            })
            .unwrap();
        assert!(left - right >= ctx.theme.spacing.s1, "gap {}", left - right);
    })
}
