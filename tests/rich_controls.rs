//! Rich control interaction, geometry and rendering checks.
use rusty_gui::widgets::{
    color_picker::*, icon::*, search_field::SearchField, segmented::*, tabs::*,
};
use rusty_gui::*;

fn context(theme: &Theme, compact: bool) -> UiContext<'_> {
    UiContext {
        theme,
        compact,
        focused: None,
        scale_factor: 2.,
        focus_visible: true,
    }
}
fn focus<'a>(w: &mut dyn Widget, ctx: UiContext<'a>) -> UiContext<'a> {
    let ctx = UiContext {
        focused: Some(w.id()),
        ..ctx
    };
    let size = w.measure(Constraints::loose(Size::new(360., 600.)), &ctx);
    w.layout(Rect::from_origin_size(Point::new(10., 10.), size), &ctx);
    ctx
}
fn press(w: &mut dyn Widget, ctx: &UiContext<'_>, key: Key) -> EventResponse {
    w.handle_event(
        &Event::KeyDown {
            keypad: false,
            key,
            modifiers: Modifiers::default(),
        },
        ctx,
    )
}
fn pointer(
    w: &mut dyn Widget,
    ctx: &UiContext<'_>,
    pos: Point,
    button: MouseButton,
    down: bool,
) -> EventResponse {
    let modifiers = Modifiers::default();
    w.handle_event(
        &if down {
            Event::PointerDown {
                pos,
                button,
                modifiers,
            }
        } else {
            Event::PointerUp {
                pos,
                button,
                modifiers,
            }
        },
        ctx,
    )
}
fn click(w: &mut dyn Widget, ctx: &UiContext<'_>, r: Rect) {
    assert!(pointer(w, ctx, r.center(), MouseButton::Left, true).handled);
    pointer(w, ctx, r.center(), MouseButton::Left, false);
}
fn segments() -> SegmentedControl {
    SegmentedControl::new(vec![
        SegmentOption::new("a", "Rows").with_icon(IconName::Menu),
        SegmentOption::new("b", "Map").with_disabled(true),
        SegmentOption::new("c", "Gallery"),
        SegmentOption::new("d", "Grid"),
    ])
}
fn tabs(variant: TabsVariant) -> Tabs {
    Tabs::new(vec![
        TabItem::new("a", "Files").with_icon(IconName::Folder),
        TabItem::new("b", "History").with_badge("3"),
        TabItem::new("c", "Settings"),
    ])
    .with_variant(variant)
}
fn documents() -> DocumentTabs {
    DocumentTabs::new(vec![
        DocumentTab::new("a", "Notes").with_dirty(true),
        DocumentTab::new("b", "Plan"),
        DocumentTab::new("c", "Draft"),
    ])
}

#[test]
fn icon_button_activates_once_and_cancels() {
    let t = Theme::default_dark();
    let mut b = IconButton::new(IconName::Play, "Play").with_pressed(true);
    let ctx = focus(&mut b, context(&t, false));
    let r = Rect::new(10., 10., 36., 36.);
    assert_eq!(b.layout(r, &ctx).label, "Play");
    assert_eq!(b.icon_bounds().center(), r.center());
    assert!(b.pressed());
    b.handle_event(&Event::PointerMove(r.center()), &ctx);
    assert!(b.is_hovered());
    assert!(pointer(&mut b, &ctx, r.center(), MouseButton::Left, true).request_focus);
    assert!(b.is_pressed());
    pointer(&mut b, &ctx, Point::ZERO, MouseButton::Left, false);
    assert!(!b.was_clicked());
    click(&mut b, &ctx, r);
    assert!(b.was_clicked());
    for key in [Key::Enter, Key::Character(' ')] {
        press(&mut b, &ctx, key);
        assert!(b.was_clicked());
        assert!(!b.was_clicked());
    }
    b.set_disabled(true);
    assert!(!press(&mut b, &ctx, Key::Enter).handled);
    assert!(!pointer(&mut b, &ctx, r.center(), MouseButton::Left, true).handled);
    assert!(!b.was_clicked());
}

#[test]
fn icon_button_sizes() {
    let t = Theme::default_light();
    use IconButtonSize::*;
    for (size, h) in [(Xs, 24.), (Sm, 28.), (Md, 32.), (Lg, 36.)] {
        let b = IconButton::new(IconName::Close, "Close").with_size(size);
        for compact in [false, true] {
            let side = if compact { 44. } else { h };
            assert_eq!(
                b.measure(
                    Constraints::loose(Size::new(100., 100.)),
                    &context(&t, compact)
                ),
                Size::new(side, side)
            );
        }
    }
}

#[test]
fn segments_roving_and_drag_skip_disabled() {
    let t = Theme::default_dark();
    let mut w = segments();
    let ctx = focus(&mut w, context(&t, false));
    let a = w.segment_bounds(0);
    let b = w.segment_bounds(1);
    let c = w.segment_bounds(2);
    let d = w.segment_bounds(3);
    assert_eq!(w.track_radii(&ctx).inner(3.), w.thumb_radii(&ctx));
    assert!(w.thumb_radii(&ctx).top_left < w.track_radii(&ctx).top_left);
    click(&mut w, &ctx, c);
    assert_eq!(w.selected(), Some("c"));
    assert!(w.take_changed());
    pointer(&mut w, &ctx, a.center(), MouseButton::Left, true);
    w.handle_event(&Event::PointerMove(b.center()), &ctx);
    assert_eq!(w.selected(), Some("a"));
    w.handle_event(&Event::PointerMove(d.center()), &ctx);
    assert_eq!(w.selected(), Some("d"));
    pointer(&mut w, &ctx, d.center(), MouseButton::Left, false);
    for (key, id) in [
        (Key::Home, "a"),
        (Key::ArrowRight, "c"),
        (Key::ArrowLeft, "a"),
        (Key::End, "d"),
        (Key::ArrowRight, "a"),
    ] {
        press(&mut w, &ctx, key);
        assert_eq!(w.selected(), Some(id));
    }
}
#[test]
fn tab_styles_share_navigation() {
    let t = Theme::default_light();
    for variant in [TabsVariant::Underline, TabsVariant::Pill] {
        let mut w = tabs(variant);
        let ctx = focus(&mut w, context(&t, false));
        let last = w.tab_bounds(2);
        click(&mut w, &ctx, last);
        assert_eq!(w.selected(), Some("c"));
        for (key, id) in [
            (Key::ArrowLeft, "b"),
            (Key::Home, "a"),
            (Key::ArrowRight, "b"),
            (Key::End, "c"),
        ] {
            press(&mut w, &ctx, key);
            assert_eq!(w.selected(), Some(id));
        }
    }
}
#[test]
fn document_actions_keep_selection_stable() {
    let t = Theme::default_dark();
    let mut w = documents();
    let ctx = focus(&mut w, context(&t, false));
    assert!(w.items()[0].dirty);
    let second = w.tab_bounds(1);
    click(&mut w, &ctx, second);
    assert_eq!(w.selected(), Some("b"));
    let close = w.close_bounds(0);
    click(&mut w, &ctx, close);
    assert_eq!(w.take_closed().as_deref(), Some("a"));
    assert_eq!(w.selected(), Some("b"));
    let p = w.tab_bounds(1).center();
    for down in [true, false] {
        pointer(&mut w, &ctx, p, MouseButton::Middle, down);
    }
    assert_eq!(w.take_closed().as_deref(), Some("c"));
    press(&mut w, &ctx, Key::Delete);
    assert_eq!(w.take_closed().as_deref(), Some("b"));
    assert_eq!(w.selected(), None);
    let plus = w.add_bounds();
    click(&mut w, &ctx, plus);
    assert!(w.take_add_requested());
}
#[test]
fn search_clear_and_escape() {
    let t = Theme::default_dark();
    let mut w = SearchField::new();
    let ctx = focus(&mut w, context(&t, true));
    for escape in [false, true] {
        assert!(w.clear_bounds().is_none());
        w.handle_event(&Event::TextInput("Résumé".into()), &ctx);
        assert_eq!(w.value(), "Résumé");
        assert!(w.take_changed());
        let Some(r) = w.clear_bounds() else {
            panic!("missing clear")
        };
        assert!(r.width >= 44.);
        if escape {
            assert!(!press(&mut w, &ctx, Key::Escape).release_focus);
        } else {
            click(&mut w, &ctx, r);
        }
        assert_eq!(w.value(), "");
        assert!(w.take_changed());
        assert!(!w.take_changed());
    }
}
#[test]
fn hsb_roundtrip_and_boundaries() {
    for r in (0..=255).step_by(15) {
        for g in (0..=255).step_by(15) {
            for b in (0..=255).step_by(15) {
                let rgb = Color::rgb(r, g, b);
                let (h, s, v) = rgb_to_hsb(rgb);
                assert_eq!(hsb_to_rgb(h, s, v), rgb);
            }
        }
    }
    assert_eq!(hsb_to_rgb(-120., 1., 1.), Color::rgb(0, 0, 255));
    assert_eq!(step_hue(358., Key::ArrowRight, false), 359.);
    assert_eq!(step_shade(0., 1., Key::ArrowDown, true), (0., 0.9));
    assert!(is_valid_hex("#aBCdEf"));
    for invalid in ["#a0000g", "é0000", "#12", "#00000000"] {
        assert!(!is_valid_hex(invalid));
    }
}
#[test]
fn picker_drags_presets_and_hex_edits() {
    let t = Theme::default_light();
    let mut w = ColorPicker::new(Color::BLACK);
    let ctx = focus(&mut w, context(&t, false));
    let shade = w.shade_bounds();
    let hue = w.hue_bounds();
    for (r, end) in [
        (shade, Point::new(shade.right(), shade.y)),
        (hue, hue.center()),
    ] {
        pointer(&mut w, &ctx, Point::new(r.x, r.y), MouseButton::Left, true);
        w.handle_event(&Event::PointerMove(end), &ctx);
        pointer(&mut w, &ctx, end, MouseButton::Left, false);
    }
    assert_eq!(w.hex(), "#00ffff");
    assert!(w.take_changed());
    assert!(!w.take_changed());
    press(&mut w, &ctx, Key::Home);
    assert_eq!(w.hex(), "#ff0000");
    let preset = w.preset_bounds(3);
    click(&mut w, &ctx, preset);
    assert_eq!(w.value(), w.presets()[3]);
    let hex = w.hex_bounds();
    click(&mut w, &ctx, hex);
    let select = Event::KeyDown {
        keypad: false,
        key: Key::Character('a'),
        modifiers: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    };
    for input in ["é0000", "#1234ef"] {
        w.handle_event(&select, &ctx);
        w.handle_event(&Event::TextInput(input.into()), &ctx);
        if input.starts_with('é') {
            assert_eq!(w.value(), w.presets()[3]);
        }
    }
    assert_eq!(w.hex(), "#1234ef");
}
#[test]
fn picker_keyboard_reaches_all_parts() {
    let t = Theme::default_dark();
    let mut w = ColorPicker::new(Color::rgb(255, 0, 0));
    let ctx = focus(&mut w, context(&t, true));
    press(&mut w, &ctx, Key::Home);
    assert_eq!(w.value(), Color::WHITE);
    press(&mut w, &ctx, Key::End);
    press(&mut w, &ctx, Key::Tab);
    press(&mut w, &ctx, Key::ArrowRight);
    assert_ne!(w.hex(), "#ff0000");
    press(&mut w, &ctx, Key::Tab);
    press(&mut w, &ctx, Key::End);
    press(&mut w, &ctx, Key::Enter);
    assert_eq!(w.value(), w.presets()[9]);
    press(&mut w, &ctx, Key::Tab);
    w.handle_event(&Event::TextInput("#abcdef".into()), &ctx);
    assert_eq!(w.hex(), "#abcdef");
    assert!(!press(&mut w, &ctx, Key::Tab).handled);
}

fn render(theme: &Theme, compact: bool) -> Pixmap {
    let mut pixmap = Pixmap::new(392, 900, 2.);
    let mut c = pixmap.canvas();
    c.clear(theme.palette.bg);
    let mut y = 16.;
    let mut widgets: Vec<Box<dyn Widget>> = vec![
        Box::new(segments()),
        Box::new(tabs(TabsVariant::Underline)),
        Box::new(tabs(TabsVariant::Pill)),
        Box::new(documents()),
        Box::new(SearchField::new().with_value("Find in files")),
        Box::new(ColorPicker::new(theme.palette.accent)),
    ];
    let ctx = context(theme, compact);
    let viewport = Rect::new(0., 0., 392., 900.);
    let mut audit = |w: &mut dyn Widget, r: Rect, focused: bool| {
        let ctx = UiContext {
            focused: focused.then_some(w.id()),
            ..ctx
        };
        let node = w.layout(r, &ctx);
        let findings = audit_tree(&node, viewport, compact);
        assert!(findings.is_empty(), "{findings:?}");
        w.paint(&mut c, &ctx);
    };
    for (i, w) in widgets.iter_mut().enumerate() {
        let size = w.measure(Constraints::loose(Size::new(360., 600.)), &ctx);
        audit(
            w.as_mut(),
            Rect::new(16., y, 360., size.height),
            matches!(i, 0 | 4 | 5),
        );
        y += size.height + 16.;
    }
    for (i, v) in [
        IconButtonVariant::Secondary,
        IconButtonVariant::Ghost,
        IconButtonVariant::Primary,
        IconButtonVariant::Danger,
    ]
    .into_iter()
    .enumerate()
    {
        let mut b = IconButton::new(IconName::Settings, "Settings").with_variant(v);
        let size = b.measure(Constraints::loose(Size::new(60., 60.)), &ctx);
        audit(
            &mut b,
            Rect::from_origin_size(Point::new(16. + i as f32 * 56., y), size),
            i == 0,
        );
    }
    y += 60.;
    use IconName::*;
    for (i, name) in [
        Plus,
        Minus,
        Close,
        Check,
        Search,
        ChevronDown,
        ChevronUp,
        ChevronLeft,
        ChevronRight,
        Settings,
        Sun,
        Moon,
        Palette,
        Copy,
        Trash,
        Edit,
        Refresh,
        Info,
        Warning,
        AlertCircle,
        Folder,
        File,
        Calendar,
        Sliders,
        Menu,
        MoreHorizontal,
        Play,
        Stop,
        Sparkles,
        ArrowUp,
        ArrowDown,
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::new(
            16. + (i % 10) as f32 * 36.,
            y + (i / 10) as f32 * 32.,
            24.,
            24.,
        );
        audit(&mut Icon::new(name), r, false);
    }
    pixmap
}
#[test]
fn audit_and_render_all_controls() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let pixels = render(&theme, compact);
            // The selected thumb can share the canvas color. Check both sides of its edge.
            assert_eq!(pixels.pixel(100, 34), theme.palette.surface_sunken);
            assert_eq!(pixels.pixel(100, 48), theme.palette.surface_control);
            assert_ne!(pixels.pixel(100, 34), pixels.pixel(100, 48));
            if std::env::var_os("RICH_CONTROLS_SNAPSHOTS").is_some() {
                std::fs::create_dir_all(".private/evidence").unwrap_or_else(|e| panic!("{e}"));
                png::write_png(
                    format!(".private/evidence/rich-{:?}-{compact}.png", theme.mode),
                    &pixels,
                )
                .unwrap_or_else(|e| panic!("{e}"));
            }
        }
    }
}

#[test]
fn compact_document_titles_leave_room_for_dirty_dot_and_scroll() {
    let t = Theme::default_light();
    let mut w = documents();
    let ctx = focus(&mut w, context(&t, true));
    let title = font::measure_text("Notes", t.type_scale.copy_lg, FontWeight::Medium);
    assert!(w.tab_bounds(0).width >= title.width + t.spacing.s3 + 2. * t.spacing.s1);
    assert!(w.tab_bounds(2).is_empty());
    press(&mut w, &ctx, Key::End);
    assert_eq!(w.selected(), Some("c"));
    assert!(w.close_bounds(2).width >= 44.);
    let close = w.close_bounds(2);
    pointer(&mut w, &ctx, close.center(), MouseButton::Left, true);
    pointer(&mut w, &ctx, Point::ZERO, MouseButton::Left, false);
    assert!(w.take_closed().is_none());
    let scroll = Event::Scroll {
        pos: close.center(),
        delta_x: -1.,
        delta_y: 0.,
        modifiers: Modifiers::default(),
    };
    assert!(w.handle_event(&scroll, &ctx).handled);
    assert!(w.tab_bounds(0).width >= 44.);
    assert!(w.tab_bounds(2).is_empty());
    press(&mut w, &ctx, Key::Delete);
    assert_eq!(w.take_closed().as_deref(), Some("c"));
    assert_eq!(w.selected(), Some("b"));
}
#[test]
fn hue_track_edges_have_subpixel_coverage() {
    let t = Theme::default_dark();
    let ctx = context(&t, false);
    let mut w = ColorPicker::new(t.palette.accent);
    w.layout(Rect::new(10., 10., 320., 300.), &ctx);
    let mut pixels = Pixmap::new(340, 320, 2.);
    w.paint(&mut pixels.canvas(), &ctx);
    let r = w.hue_bounds();
    let x = (2. * r.x) as u32;
    let y = (2. * r.center().y - t.spacing.s4) as u32;
    let edge = (x..x + 16).any(|i| (1..255).contains(&pixels.pixel(i, y).a));
    assert!(edge, "expected antialiasing at hue endcap");
}

#[test]
fn document_underline_spans_title_and_close_even_on_hover() {
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let ctx = context(&t, compact);
            let mut docs = documents();
            let r = Rect::new(16., 16., 480., ctx.control_height());
            let n = docs.layout(r, &ctx);
            assert!(audit_tree(&n, Rect::new(0., 0., 512., 80.), compact).is_empty());
            let close = docs.close_bounds(0);
            docs.handle_event(&Event::PointerMove(close.center()), &ctx);
            let mut pix = Pixmap::new(512, 80, 2.);
            docs.paint(&mut pix.canvas(), &ctx);
            let y = ((r.bottom() - t.focus_width * 0.5) * 2.) as u32;
            for x in [
                r.x + t.spacing.s0_5,
                close.center().x,
                close.right() - t.spacing.s0_5,
            ] {
                assert_eq!(pix.pixel((x * 2.) as u32, y), t.palette.accent_ink);
            }
        }
    }
}

#[test]
fn hover_and_press_fills_leave_a_clear_lane_above_tab_underlines() {
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let ctx = context(&t, compact);
            let check = |w: &mut dyn Widget, slot: Rect, pos: Point| {
                w.handle_event(&Event::PointerMove(pos), &ctx);
                for pressed in [false, true] {
                    if pressed {
                        pointer(w, &ctx, pos, MouseButton::Left, true);
                    }
                    let mut pix = Pixmap::new(512, 160, 2.);
                    w.paint(&mut pix.canvas(), &ctx);
                    let top = slot.bottom() - t.focus_width;
                    let x = (pos.x * 2.) as u32;
                    assert_eq!(pix.pixel(x, (top * 2.) as u32 + 1), t.palette.accent_ink);
                    for y in ((top - t.spacing.s1) * 2.) as u32..(top * 2.) as u32 {
                        assert_eq!(
                            pix.pixel(x, y).a,
                            0,
                            "paint touched underline at {pos:?} pressed={pressed}"
                        );
                    }
                }
            };
            for columns in [2, 3] {
                let mut page = tabs(TabsVariant::Underline)
                    .with_columns(columns)
                    .with_selected("c");
                let size = page.measure(Constraints::loose(Size::new(480., 140.)), &ctx);
                let root = page.layout(Rect::new(16., 8., 480., size.height), &ctx);
                assert!(audit_tree(&root, Rect::new(0., 0., 512., 160.), compact).is_empty());
                let slot = page.tab_bounds(2);
                check(&mut page, slot, slot.center());
            }
            for close in [false, true] {
                let mut docs = documents();
                docs.layout(Rect::new(16., 8., 480., ctx.control_height()), &ctx);
                let slot = if close {
                    docs.close_bounds(0)
                } else {
                    docs.tab_bounds(0)
                };
                check(&mut docs, slot, slot.center());
            }
        }
    }
}

#[test]
fn selected_light_pills_have_a_visible_edge_on_the_recessed_track() {
    let theme = Theme::default_light();
    for compact in [false, true] {
        let ctx = context(&theme, compact);
        for mut w in [
            Box::new(segments()) as Box<dyn Widget>,
            Box::new(tabs(TabsVariant::Pill)),
        ] {
            let size = w.measure(Constraints::loose(Size::new(440., 80.)), &ctx);
            let root = w.layout(Rect::new(0., 0., 440., size.height), &ctx);
            assert!(audit_tree(&root, Rect::new(0., 0., 440., 80.), compact).is_empty());
            let mut pixels = Pixmap::new(440, 80, 2.);
            w.paint(&mut pixels.canvas(), &ctx);
            let x = (root.children[0].bounds.center().x * 2.) as u32;
            assert_eq!(pixels.pixel(x, 1), theme.palette.border);
            let track = pixels.pixel(x, 3);
            assert_eq!(track, theme.palette.surface_sunken);
            assert!(
                (4..(theme.spacing.s1_5 * 2.) as u32)
                    .any(|y| { pixels.pixel(x, y).contrast_ratio(track) >= 3. }),
                "missing selection edge on {}",
                root.label
            );
        }
    }
}

#[test]
fn overflow_fades_follow_hidden_documents_and_clear_on_resize() {
    for t in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            let ctx = context(&t, compact);
            let mut docs = DocumentTabs::new(
                (0..8)
                    .map(|i| DocumentTab::new(i.to_string(), format!("Note {i}")))
                    .collect(),
            );
            let r = Rect::new(16., 16., 440., ctx.control_height());
            let viewport = Rect::new(0., 0., 500., 100.);
            let check = |w: &mut DocumentTabs, left: bool, right: bool| {
                let n = w.layout(r, &ctx);
                let findings = audit_tree(&n, viewport, compact);
                assert!(findings.is_empty(), "{findings:?}");
                let mut image = Pixmap::new(500, 100, 2.);
                w.paint(&mut image.canvas(), &ctx);
                let y = (r.center().y * 2.) as u32;
                let first = n
                    .children
                    .iter()
                    .find(|n| n.label.starts_with("Note "))
                    .unwrap()
                    .bounds
                    .x;
                let last = n
                    .children
                    .iter()
                    .rev()
                    .find(|n| n.label.starts_with("Close Note "))
                    .unwrap()
                    .bounds
                    .right();
                for (x, step, expected) in [(first, 1., left), (last, -1., right)] {
                    let alpha = |d: f32| image.pixel(((x + step * d) * 2.) as u32, y).a;
                    if expected {
                        assert!(
                            alpha(1.) > alpha(5.),
                            "no fade at {x}: {} {}",
                            alpha(1.),
                            alpha(5.)
                        );
                    } else {
                        assert_eq!(alpha(1.), 0);
                    }
                }
            };
            check(&mut docs, false, true);
            let scroll = Event::Scroll {
                pos: r.center(),
                delta_x: 1.,
                delta_y: 0.,
                modifiers: Modifiers::default(),
            };
            docs.handle_event(&scroll, &ctx);
            check(&mut docs, true, true);
            for _ in 0..8 {
                docs.handle_event(&scroll, &ctx);
            }
            check(&mut docs, true, false);
            assert_eq!(docs.selected(), Some("0"));
            let wide = Rect::new(r.x, r.y, 1500., r.height);
            docs.layout(wide, &ctx);
            assert!(!docs.tab_bounds(0).is_empty() && !docs.tab_bounds(7).is_empty());
            let mut image = Pixmap::new(1540, 100, 2.);
            docs.paint(&mut image.canvas(), &ctx);
            let x = docs.close_bounds(7).right() - 1.;
            assert_eq!(
                image.pixel((x * 2.) as u32, (r.center().y * 2.) as u32).a,
                0
            );
        }
    }
}

#[test]
fn tab_trackpad_accumulates_motion_and_ignores_the_release_delta() {
    let theme = Theme::default_light();
    let ctx = context(&theme, false);
    let mut w = DocumentTabs::new(
        (0..12)
            .map(|i| DocumentTab::new(i.to_string(), format!("Draft {i}")))
            .collect(),
    );
    let r = Rect::new(8., 8., 480., ctx.control_height());
    w.layout(r, &ctx);
    let pos = r.center();
    let scroll = |delta_x, delta_y| Event::Scroll {
        pos,
        delta_x,
        delta_y,
        modifiers: Modifiers::default(),
    };
    w.handle_event(
        &Event::ScrollPhase {
            pos,
            phase: ScrollPhase::Began,
        },
        &ctx,
    );
    let small = scroll(ctx.control_height() * 0.5, -1.);
    let event = w.handle_event(&small, &ctx);
    assert!(event.handled && !event.needs_repaint);
    assert!(!w.tab_bounds(0).is_empty());
    w.handle_event(&small, &ctx);
    assert!(w.tab_bounds(0).is_empty());
    assert!(!w.tab_bounds(1).is_empty());
    w.handle_event(&scroll(0., 0.), &ctx);
    w.handle_event(
        &Event::ScrollPhase {
            pos,
            phase: ScrollPhase::Ended,
        },
        &ctx,
    );
    assert!(w.tab_bounds(0).is_empty());
    w.handle_event(&scroll(0., -1.), &ctx);
    assert!(!w.tab_bounds(0).is_empty());
    assert_eq!(w.selected(), Some("0"));
}

#[test]
fn tab_dropdown_routes_layer_accessibility_and_outside_presses() {
    let theme = Theme::default_light();
    let layers = std::rc::Rc::new(std::cell::RefCell::new(LayerStack::new()));
    let mut w = documents().with_layers(layers.clone());
    let ctx = focus(&mut w, context(&theme, false));
    let r = Rect::new(16., 280., 320., ctx.control_height());
    let view = Rect::new(0., 0., 360., 340.);
    w.set_viewport(view);
    let tree = w.layout(r, &ctx);
    let trigger = tree
        .children
        .iter()
        .find(|n| n.label == "Search tabs")
        .unwrap()
        .id;
    assert!(
        w.handle_accessibility_action(trigger, &AccessAction::Press, &ctx)
            .handled
    );
    let tree = w.layout(r, &ctx);
    let field = &tree.children[0];
    assert_eq!(layers.borrow().top_interactive(), Some(field.id));
    assert!(audit_tree(&tree, view, false).is_empty());
    assert!(
        w.handle_accessibility_action(field.id, &AccessAction::SetValueText("pla".into()), &ctx)
            .handled
    );
    let tree = w.layout(r, &ctx);
    let popup = tree.children[0]
        .children
        .iter()
        .find(|n| n.label == "Listbox")
        .unwrap();
    assert!(popup.bounds.bottom() < r.y);
    let row = &popup.children[0];
    assert_eq!(row.label, "Plan");
    assert!(
        w.handle_accessibility_action(row.id, &AccessAction::Press, &ctx)
            .handled
    );
    assert_eq!(w.selected(), Some("b"));
    assert!(!w.is_open() && layers.borrow().top_interactive().is_none());
    press(&mut w, &ctx, Key::ArrowDown);
    pointer(&mut w, &ctx, Point::new(4., 4.), MouseButton::Left, true);
    assert!(!w.is_open() && layers.borrow().top_interactive().is_none());
    assert_eq!(w.selected(), Some("b"));
}

#[test]
fn strip_edges_match_reachable_tabs_even_on_a_one_slot_first_layout() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let c = context(&theme, compact);
            let mut docs = DocumentTabs::new(
                ["Tasks", "Brief", "Sketch"]
                    .map(|s| DocumentTab::new(s, s))
                    .into(),
            )
            .with_selected("Sketch");
            let w = if compact { 230. } else { 156. };
            let b = Rect::new(8., 8., w, c.control_height());
            let root = docs.layout(b, &c);
            assert!(audit_tree(&root, Rect::new(0., 0., 280., 80.), compact).is_empty());
            assert!(!docs.tab_bounds(2).is_empty());
            let ctx = UiContext {
                focused: Some(docs.id()),
                ..c
            };
            for (key, left, right) in [
                (Key::End, true, false),
                (Key::ArrowLeft, true, true),
                (Key::Home, false, true),
            ] {
                press(&mut docs, &ctx, key);
                docs.layout(b, &c);
                let mut image = Pixmap::new(280, 80, 2.);
                docs.paint(&mut image.canvas(), &c);
                let first = (0..3)
                    .find(|&i| !docs.tab_bounds(i).is_empty())
                    .unwrap_or_else(|| panic!("Missing tab"));
                let end = docs.close_bounds(first).right();
                for (edge, d, visible) in [(b.x, 1., left), (end, -1., right)] {
                    // An edge hint spans the whole lane height, even above the
                    // labels. A center-only shadow looks like an inset tab.
                    let alpha = |offset: f32| {
                        image
                            .pixel(((edge + d * offset) * 2.) as u32, ((b.y + 1.) * 2.) as u32)
                            .a
                    };
                    assert_eq!(alpha(1.) > 0, visible, "{key:?} edge {edge}");
                    if visible {
                        assert!(alpha(1.) > alpha(8.) && alpha(8.) > alpha(16.));
                    }
                }
                assert_eq!(
                    image
                        .pixel(((end + 1.) * 2.) as u32, ((b.y + 1.) * 2.) as u32)
                        .a,
                    0
                );
            }
        }
    }
}

#[test]
#[ignore = "2x comparison of the start, middle, end and fully visible strip"]
fn inspect_document_edges() -> std::io::Result<()> {
    std::fs::create_dir_all(".private/evidence")?;
    for (theme, name) in [
        (Theme::default_light(), "light"),
        (Theme::default_dark(), "dark"),
    ] {
        let c = context(&theme, false);
        let mut img = Pixmap::new(540, 224, 2.);
        img.canvas().clear(theme.palette.surface);
        for (i, index) in [0, 2, 4, 0].into_iter().enumerate() {
            let mut strip = DocumentTabs::new(
                [
                    "Index", "Map", "Notes", "Plan", "Tasks", "Brief", "Sketch", "Review", "Note 1",
                ]
                .into_iter()
                .take(if i == 3 { 4 } else { 9 })
                .map(|s| DocumentTab::new(s, s))
                .collect(),
            );
            let r = Rect::new(16., 12. + 56. * i as f32, 508., c.control_height());
            strip.layout(r, &c);
            for _ in 0..index {
                strip.handle_event(
                    &Event::Scroll {
                        pos: r.center(),
                        delta_x: 1.,
                        delta_y: 0.,
                        modifiers: Modifiers::default(),
                    },
                    &c,
                );
            }
            let ctx = UiContext {
                focused: Some(strip.id()),
                ..c
            };
            if i == 2 {
                press(&mut strip, &ctx, Key::End);
            }
            let node = strip.layout(r, &c);
            assert!(audit_tree(&node, r, false).is_empty());
            strip.paint(&mut img.canvas(), &c);
        }
        png::write_png(format!(".private/evidence/document-edges-{name}.png"), &img)?;
    }
    Ok(())
}

#[test]
fn a_finger_going_up_over_document_tabs_moves_the_page_and_a_wheel_moves_the_tabs() {
    let theme = Theme::default_dark();
    for compact in [false, true] {
        let c = context(&theme, compact);
        let names = ["Index", "Map", "Notes", "Plan", "Tasks", "Brief", "Sketch"];
        let mut strip = DocumentTabs::new(names.map(|name| DocumentTab::new(name, name)).to_vec());
        let r = Rect::new(0., 0., 260., c.control_height());
        strip.layout(r, &c);
        let mut scroll = |delta_x, delta_y| {
            let e = Event::Scroll {
                pos: r.center(),
                delta_x,
                delta_y,
                modifiers: Modifiers::default(),
            };
            strip.handle_event(&e, &c).handled
        };
        assert_eq!(scroll(3., 40.), !compact, "up, compact: {compact}");
        assert!(scroll(40., 3.), "sideways, compact: {compact}");
    }
}

#[test]
fn choices_report_their_selection_and_picker_areas_are_sliders() {
    let theme = Theme::default_dark();
    let ctx = context(&theme, false);
    let area = Rect::new(10., 10., 360., 600.);
    let states = |node: &LayoutNode, label: &str| {
        let n = node.children.iter().find(|n| n.label == label).unwrap();
        n.semantics.clone().unwrap()
    };

    let mut segments = SegmentedControl::new(vec![
        SegmentOption::new("a", "List"),
        SegmentOption::new("b", "Grid"),
    ]);
    let node = segments.layout(area, &ctx);
    assert_eq!(states(&node, "List").states.selected, Some(true));
    assert_eq!(states(&node, "Grid").states.selected, Some(false));

    let mut chip = Chip::new("Open").with_selected(true);
    let node = chip.layout(area, &ctx);
    assert!(node.semantics.unwrap().states.pressed.is_some());

    let mut selector = ThemeSelector::new();
    let node = selector.layout(Rect::new(0., 0., 400., 900.), &ctx);
    let radios: Vec<_> = node
        .children
        .iter()
        .filter_map(|n| n.semantics.as_ref())
        .filter(|s| s.role == Some(AccessRole::Radio))
        .collect();
    assert!(radios.iter().any(|s| s.states.selected == Some(true)));
    assert!(radios.iter().any(|s| s.states.selected == Some(false)));

    let mut picker = ColorPicker::new(Color::rgb(255, 0, 0));
    let node = picker.layout(area, &ctx);
    for label in ["Saturation and brightness", "Hue"] {
        let semantics = states(&node, label);
        assert_eq!(semantics.role, Some(AccessRole::Slider));
        assert!(matches!(semantics.value, Some(AccessValue::Number { .. })));
    }
    let hue = node.children.iter().find(|n| n.label == "Hue").unwrap().id;
    picker.handle_accessibility_action(hue, &AccessAction::Increment, &ctx);
    assert!(picker.take_changed());
}

#[test]
fn natural_tabs_follow_their_words_from_the_left_and_wrap() {
    let t = Theme::default_dark();
    let ctx = context(&t, false);
    let names = ["Account", "Required sign-ins", "Theme", "Typography"];
    let item = |n: &&str| TabItem::new(*n, *n);
    let strip = || Tabs::new(names.iter().map(item).collect()).with_natural_widths();
    for (width, rows) in [(700., 1), (260., 2)] {
        let mut w = strip();
        let size = w.measure(Constraints::loose(Size::new(width, 400.)), &ctx);
        assert!((size.height / ctx.control_height()).floor() as usize == rows);
        let r = Rect::new(20., 10., width, size.height);
        assert!(audit_tree(&w.layout(r, &ctx), r, false).is_empty());
        let slots: Vec<_> = (0..4).map(|i| w.tab_bounds(i)).collect();
        assert_eq!(slots[0].x, r.x, "the strip starts at the page's edge");
        assert!(slots[1].width > slots[2].width + 20., "{slots:?}");
        for s in &slots {
            assert!(s.right() <= r.right() + 0.5 && s.bottom() <= r.bottom() + 0.5);
        }
        // The last one still answers the pointer where it is drawn.
        let at = slots[3].center();
        pointer(&mut w, &ctx, at, MouseButton::Left, true);
        pointer(&mut w, &ctx, at, MouseButton::Left, false);
        assert_eq!(w.selected(), Some("Typography"));
    }
}

#[test]
fn a_search_field_keeps_its_words_beside_the_magnifier() {
    let t = Theme::default_dark();
    for compact in [false, true] {
        let ctx = context(&t, compact);
        let mut w = SearchField::new().with_value("Hmmm");
        let r = Rect::new(0., 0., 260., ctx.control_height());
        w.layout(r, &ctx);
        let mut pix = Pixmap::new(260, 48, 2.);
        w.paint(&mut pix.canvas(), &ctx);
        // The empty columns after the icon's own ink, on the middle line of the field.
        let y0 = (r.height * 0.5 - 6.) as u32 * 2;
        let ink = |x: u32| {
            (y0..y0 + 24).any(|y| {
                let c = pix.pixel(x, y);
                let b = t.palette.surface_sunken;
                c.r.abs_diff(b.r)
                    .max(c.g.abs_diff(b.g))
                    .max(c.b.abs_diff(b.b))
                    > 50
            })
        };
        let columns: Vec<u32> = (8..240).filter(|x| ink(*x)).collect();
        let gap = columns.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0);
        assert!(
            (14..=26).contains(&gap),
            "gap of {gap} device pixels, compact={compact}"
        );
    }
}

/// Six choices of different length: each word is whole, a finger finds every one, and a row in
/// which all have room stays even.
#[test]
fn a_segment_is_as_wide_as_its_word_and_a_narrow_phone_gets_two_rows() {
    let theme = Theme::default_light();
    let ctx = context(&theme, true);
    let names = ["Travel", "Body", "Home", "Time", "Free time", "Board"];
    let options = names.map(|n| SegmentOption::new(n, n)).to_vec();
    let mut row = SegmentedControl::new(options);
    for (width, even, rows) in [(600., true, 1), (380., false, 1), (296., true, 2)] {
        let room = Constraints::loose(Size::new(width, 400.));
        let high = row.measure(room, &ctx).height;
        let area = Rect::new(10., 10., width, high);
        row.layout(area, &ctx);
        let slots: Vec<_> = (0..names.len()).map(|i| row.segment_bounds(i)).collect();
        let last = slots[5];
        assert!((last.right() - area.right()).abs() < 0.01, "{slots:?}");
        assert!((last.bottom() - area.bottom()).abs() < 0.01, "{slots:?}");
        assert_eq!(slots.iter().filter(|s| s.y == area.y).count(), 6 / rows);
        assert!(slots.iter().all(|s| s.width > 43.9 && s.height > 43.9));
        assert_eq!((slots[0].width - slots[4].width).abs() < 0.01, even);
        // Pressing each one chooses it.
        for (name, slot) in names.iter().zip(&slots) {
            click(&mut row, &ctx, *slot);
            assert_eq!(row.selected(), Some(*name));
        }
    }
}
