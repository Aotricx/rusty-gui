//! Cross-widget border parity at native two-times scale.
use rusty_gui::{scene::ImageData, *};
use std::sync::Arc;

fn check_edge(w: &mut dyn Widget, ctx: &UiContext<'_>, hover: bool) {
    let p = ctx.theme.palette;
    check_outline(
        w,
        ctx,
        hover,
        if hover { p.border_strong } else { p.border },
    );
}

fn check_outline(w: &mut dyn Widget, ctx: &UiContext<'_>, hover: bool, edge: Color) {
    let view = Rect::new(0., 0., 400., 240.);
    let size = w.measure(Constraints::loose(Size::new(360., 200.)), ctx);
    let r = Rect::from_origin_size(Point::new(16., 16.), size);
    let root = w.layout(r, ctx);
    let findings = audit_tree(&root, view, ctx.compact);
    assert!(findings.is_empty(), "{} {findings:?}", root.label);
    let mut image = Pixmap::new(400, 240, 2.);
    if hover {
        w.handle_event(&Event::PointerMove(r.center()), ctx);
    }
    w.paint(&mut image.canvas(), ctx);

    let x = (r.center().x * 2.) as u32;
    let y = (r.y * 2.) as u32;
    for dy in 0..2 {
        assert_eq!(
            image.pixel(x, y + dy),
            edge,
            "{} hovered={hover}",
            root.label
        );
    }
    assert_ne!(image.pixel(x, y + 2), edge, "{} too thick", root.label);
}

#[test]
fn controls_and_surfaces_share_the_same_neutral_frame() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            let ctx = UiContext {
                theme: &theme,
                compact,
                focused: None,
                focus_visible: false,
                scale_factor: 2.,
            };
            let source = || Citation::new("Notes", "https://example.com", "Field notes");
            let mut controls: Vec<Box<dyn Widget>> = vec![
                Box::new(Button::new("Open")),
                Box::new(Suggestions::new(["Review changes"])),
                Box::new(InlineCitation::new(1, source())),
                Box::new(DropZone::new("Upload").with_browse(true)),
                Box::new(DragList::new([DragItem::new("a", "Item")])),
            ];
            for w in &mut controls {
                check_edge(w.as_mut(), &ctx, false);
                check_edge(w.as_mut(), &ctx, true);
            }
            let mut fields: Vec<Box<dyn Widget>> = vec![
                Box::new(TextBox::new().with_label("Subject")),
                Box::new(SearchField::new()),
                Box::new(PickList::new(["Design", "Research"]).with_label("Team")),
                Box::new(SecureInput::new("Key")),
            ];
            for field in &mut fields {
                check_outline(field.as_mut(), &ctx, false, theme.palette.field_edge);
                check_outline(field.as_mut(), &ctx, true, theme.palette.muted);
            }
            check_edge(
                &mut Image::new(Arc::new(ImageData::from_solid(120, 80, Color::WHITE))),
                &ctx,
                false,
            );
            check_edge(&mut Sources::new(vec![source()]), &ctx, false);
            check_edge(&mut ProgressBar::new(0., 1.), &ctx, false);
            check_edge(
                &mut SegmentedControl::new(vec![
                    SegmentOption::new("a", "Day"),
                    SegmentOption::new("b", "Week"),
                ]),
                &ctx,
                false,
            );
            check_edge(
                &mut Tabs::new(vec![TabItem::new("a", "Map"), TabItem::new("b", "Files")])
                    .with_variant(TabsVariant::Pill),
                &ctx,
                false,
            );
        }
    }
}

#[test]
fn field_focus_errors_and_disabled_controls_keep_distinct_strokes() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            let p = theme.palette;
            let check = |w: &mut dyn Widget, focused: bool, color: Color, width: u32| {
                let ctx = UiContext {
                    theme: &theme,
                    compact,
                    focused: focused.then_some(w.id()),
                    focus_visible: false,
                    scale_factor: 2.,
                };
                let mut image = Pixmap::new(360, 100, 2.);
                let tree = w.layout(Rect::new(16., 16., 320., ctx.control_height()), &ctx);
                let findings = audit_tree(&tree, Rect::new(0., 0., 360., 100.), compact);
                assert!(findings.is_empty(), "{} {findings:?}", tree.label);
                w.paint(&mut image.canvas(), &ctx);
                for y in 32..32 + width {
                    assert_eq!(image.pixel(352, y), color, "{}", tree.label);
                }
                assert_ne!(image.pixel(352, 32 + width), color, "{}", tree.label);
            };
            check(&mut TextBox::new().with_label("Name"), true, p.focus, 3);
            check(&mut SearchField::new(), true, p.focus, 3);
            check(&mut SecureInput::new("Key"), true, p.focus, 3);
            check(
                &mut TextBox::new().with_label("Name").with_error(true),
                true,
                p.danger,
                3,
            );
            check(
                &mut PickList::new(["Design"])
                    .with_label("Team")
                    .with_disabled(true),
                false,
                p.border_subtle,
                2,
            );
            check(
                &mut Chip::new("Draft").with_disabled(true),
                false,
                p.border_subtle,
                2,
            );
            check(
                &mut Tile::new("Map").with_disabled(true),
                false,
                p.border_subtle,
                2,
            );
        }
    }
}
