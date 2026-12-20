//! Theme generation, live selector interaction, and headless layout checks.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::theme_presets::{BUILTIN_PRESETS, DATA_PALETTE_LEN, ThemeSelection, data_color};
use rusty_gui::widgets::theme_selector::ThemeSelector;
use rusty_gui::{
    Constraints, CornerStyle, Density, Event, Insets, Key, Modifiers, MouseButton, Point, Size,
    Theme, ThemeMode, Widget, audit_tree,
};

#[test]
fn presets_generate_distinct_verified_themes_and_series() {
    assert_eq!(BUILTIN_PRESETS.len(), 11);
    assert_eq!(DATA_PALETTE_LEN, 8);
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let mut accents = Vec::new();
        for (preset_index, preset) in BUILTIN_PRESETS.iter().enumerate() {
            let theme = ThemeSelection {
                preset_index,
                corners: preset.default_corners,
                mode,
                ..Default::default()
            }
            .build_theme();
            assert_eq!(theme.mode, mode);
            assert_eq!(preset.id, preset.name.to_ascii_lowercase());
            assert!(!accents.contains(&theme.palette.accent));
            accents.push(theme.palette.accent);
            if preset.id == "honey" {
                assert!(theme.palette.accent.to_oklch().l > 0.75);
            }
            let violations = theme.check_contrast();
            assert!(
                violations.is_empty(),
                "{} {mode:?} {violations:?}",
                preset.id
            );
            let mut colors = Vec::new();
            for index in 0..DATA_PALETTE_LEN {
                let color = data_color(&theme, index);
                assert!(color.contrast_ratio(theme.palette.surface) >= 3.);
                assert!(!colors.contains(&color));
                colors.push(color);
                assert_eq!(color, data_color(&theme, index + DATA_PALETTE_LEN));
            }
        }
    }
}

#[test]
fn selection_applies_preferences_and_handles_bad_saved_values() {
    let mut selection = ThemeSelection {
        preset_index: usize::MAX,
        custom_accent: Some("🦀ab".into()),
        reduced_motion: true,
        ..Default::default()
    };
    let theme = selection.build_theme();
    assert_eq!(theme.palette, Theme::default_dark().palette);
    assert!(theme.motion.reduced);
    selection.preset_index = 2;
    selection.corners = CornerStyle::Square;
    selection.density = Density::Compact;
    let ocean = selection.build_theme();
    assert_eq!(ocean.radii.md, 0.);
    assert_eq!(
        ocean.spacing,
        rusty_gui::Spacing::for_density(Density::Compact)
    );
    assert_eq!(
        ocean.palette,
        Theme::generate(
            "Ocean",
            "#3b82f6",
            selection.mode,
            selection.corners,
            selection.density
        )
        .palette
    );
}

type Host = HeadlessHost<ThemeSelector>;

fn host(mode: ThemeMode, compact: bool, width: u32) -> Host {
    let widget = ThemeSelector::new().with_selection(ThemeSelection {
        mode,
        ..Default::default()
    });
    let theme = widget.active_theme();
    let mut host = Host::new(widget, theme, width, 1000, 2., compact).with_padding(Insets::all(8.));
    let size = host.widget.measure(
        Constraints::loose(Size::new((width - 16) as f32, 1000.)),
        &host.context(),
    );
    host.height = size.height.ceil() as u32 + 16;
    host.layout();
    host
}

fn target(host: &mut Host, label: &str) -> Point {
    host.layout()
        .children
        .iter()
        .find(|n| n.interactive && n.label.contains(label))
        .unwrap_or_else(|| panic!("missing {label}"))
        .bounds
        .center()
}

fn press(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

fn release(pos: Point) -> Event {
    Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

fn click(host: &mut Host, label: &str) {
    let pos = target(host, label);
    assert!(host.dispatch(&press(pos)).request_focus);
    assert!(host.dispatch(&release(pos)).handled);
}

fn changed(host: &mut Host) {
    assert!(host.widget.take_changed());
    assert!(!host.widget.take_changed());
    host.theme = host.widget.active_theme();
    host.layout();
}

fn key(host: &mut Host, key: Key) {
    assert!(
        host.dispatch(&Event::KeyDown {
            keypad: false,
            key,
            modifiers: Modifiers::default()
        })
        .handled,
        "{key:?}"
    );
}

#[test]
fn clicks_update_each_preference_and_reset_only_the_override() {
    let mut h = host(ThemeMode::Dark, false, 600);
    assert!(!h.widget.take_changed());
    click(&mut h, "Iris");
    changed(&mut h);
    assert_eq!(h.widget.selection().preset_index, 3);
    assert_eq!(h.widget.selection().corners, CornerStyle::Round);
    click(&mut h, "Light");
    changed(&mut h);
    assert_eq!(h.theme.mode, ThemeMode::Light);
    click(&mut h, "Sharp");
    changed(&mut h);
    assert_eq!(h.widget.selection().corners, CornerStyle::Sharp);
    click(&mut h, "Compact");
    changed(&mut h);
    assert_eq!(h.widget.selection().density, Density::Compact);
    let before = h.theme.clone();
    click(&mut h, "TextBox");
    h.dispatch(&Event::TextInput("#ea580c".into()));
    changed(&mut h);
    assert_ne!(before.palette, h.theme.palette);
    click(&mut h, "Reset");
    changed(&mut h);
    assert_eq!(h.theme, before);
    click(&mut h, "Dark");
    changed(&mut h);
    assert_eq!(h.theme.mode, ThemeMode::Dark);
}

#[test]
fn keyboard_roves_groups_edits_hex_and_activates_reset() {
    let mut h = host(ThemeMode::Light, true, 360);
    h.focused = Some(h.widget.id());
    for (k, index) in [
        (Key::End, 10),
        (Key::ArrowRight, 0),
        (Key::ArrowLeft, 10),
        (Key::Home, 0),
    ] {
        key(&mut h, k);
        changed(&mut h);
        assert_eq!(h.widget.selection().preset_index, index);
    }
    key(&mut h, Key::Tab);
    key(&mut h, Key::ArrowLeft);
    changed(&mut h);
    assert_eq!(h.theme.mode, ThemeMode::Dark);
    key(&mut h, Key::Tab);
    key(&mut h, Key::Home);
    changed(&mut h);
    assert_eq!(h.widget.selection().corners, CornerStyle::Square);
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    key(&mut h, Key::End);
    changed(&mut h);
    assert_eq!(h.widget.selection().density, Density::Compact);
    key(&mut h, Key::Tab);
    h.dispatch(&Event::TextInput("🦀ab".into()));
    assert!(!h.widget.take_changed());
    key(&mut h, Key::Escape);
    for ch in "#16a34a".chars() {
        h.dispatch(&Event::TextInput(ch.to_string()));
    }
    changed(&mut h);
    assert_eq!(
        h.widget.selection().custom_accent.as_deref(),
        Some("#16a34a")
    );
    key(&mut h, Key::Tab);
    key(&mut h, Key::Enter);
    changed(&mut h);
    assert_eq!(h.widget.selection().custom_accent, None);
}

#[test]
fn cancelled_presses_and_disabled_controls_do_not_change_the_theme() {
    let mut h = host(ThemeMode::Dark, false, 600);
    let pos = target(&mut h, "Ember");
    assert!(h.dispatch(&Event::PointerMove(pos)).needs_repaint);
    assert!(h.dispatch(&press(pos)).needs_repaint);
    assert!(!h.widget.take_changed());
    h.dispatch(&release(Point::new(0., 0.)));
    assert!(!h.widget.take_changed());
    h.dispatch(&press(pos));
    h.dispatch(&Event::FocusLost);
    h.dispatch(&release(pos));
    assert!(!h.widget.take_changed());
    h.widget.set_disabled(true);
    assert!(!h.dispatch(&press(pos)).handled);
    h.dispatch(&release(pos));
    assert!(!h.widget.take_changed());
    assert!(h.layout().children.iter().all(|child| !child.interactive));
}

#[test]
fn full_card_exposes_all_targets_and_passes_probes() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for (compact, width) in [(false, 600), (true, 320)] {
            let mut h = host(mode, compact, width);
            h.focused = Some(h.widget.id());
            let root = h.layout();
            assert_eq!(target(&mut h, "Round").y, target(&mut h, "Circle").y);
            assert_eq!(root.children.iter().filter(|n| n.interactive).count(), 25);
            assert!(
                root.children
                    .iter()
                    .all(|n| n.bounds.bottom() <= root.bounds.bottom())
            );
            assert!(
                audit_tree(&root, h.viewport(), compact).is_empty(),
                "{:?}",
                h.audit()
            );
        }
    }
}

#[test]
fn short_card_scrolls_to_keyboard_focus_and_rejects_clipped_clicks() {
    let mut h = host(ThemeMode::Light, true, 320);
    h.height = 232;
    h.focused = Some(h.widget.id());
    h.layout();
    assert!(h.audit().is_empty());
    let offscreen = target(&mut h, "Reset");
    assert!(!h.viewport().contains(offscreen));
    assert!(!h.dispatch(&press(offscreen)).handled);
    h.focused = Some(h.widget.id());
    for name in [
        "Light",
        "Soft",
        "Standard",
        "Comfortable",
        "TextBox",
        "Reset",
    ] {
        key(&mut h, Key::Tab);
        let pos = target(&mut h, name);
        assert!(h.viewport().contains(pos), "{name}");
    }
    let scroll = Event::Scroll {
        pos: h.viewport().center(),
        delta_y: -1000.,
        delta_x: 0.,
        modifiers: Modifiers::default(),
    };
    assert!(h.dispatch(&scroll).handled);
    assert!(h.viewport().contains(target(&mut h, "Lagoon")));
    let clipped = h
        .layout()
        .children
        .into_iter()
        .find(|n| {
            n.interactive
                && n.bounds.y < h.height as f32 - 8.
                && n.bounds.bottom() > h.height as f32 - 8.
        })
        .unwrap_or_else(|| panic!("expected a partially clipped row"));
    let x = clipped.bounds.center().x;
    assert!(
        h.dispatch(&press(Point::new(x, h.height as f32 - 10.)))
            .handled
    );
    h.dispatch(&release(Point::new(x, h.height as f32 - 2.)));
    assert!(!h.widget.take_changed());
}

#[test]
fn selection_and_focus_rings_are_visible_at_double_scale() {
    for (mode, compact, width) in [(ThemeMode::Dark, false, 600), (ThemeMode::Light, true, 320)] {
        let mut h = host(mode, compact, width);
        h.focused = Some(h.widget.id());
        if compact {
            click(&mut h, "Honey");
            changed(&mut h);
        }
        let name = if compact { "Honey" } else { "Lagoon" };
        let tile = h
            .layout()
            .children
            .into_iter()
            .find(|n| n.label == name)
            .unwrap_or_else(|| panic!("missing selected preset"))
            .bounds;
        let pixels = h.render();
        let scale = h.scale_factor;
        let sample = |pixels: &rusty_gui::Pixmap, x: f32| {
            pixels.pixel((x * scale) as u32, (tile.center().y * scale) as u32)
        };
        assert_eq!(
            sample(&pixels, tile.x + h.theme.focus_width * 0.5),
            h.theme.palette.accent
        );
        if compact {
            // Pointer click highlights selection without drawing a keyboard focus ring.
            assert_ne!(
                sample(
                    &pixels,
                    tile.x - h.theme.focus_offset - h.theme.focus_width * 0.5
                ),
                h.theme.palette.focus
            );
            // Keyboard focus traversal enables the outer focus ring on the active tile.
            h.dispatch(&Event::KeyDown {
                keypad: false,
                key: Key::Tab,
                modifiers: Modifiers::default(),
            });
            h.dispatch(&Event::KeyDown {
                keypad: false,
                key: Key::Tab,
                modifiers: Modifiers {
                    shift: true,
                    ..Default::default()
                },
            });
            let tabbed = h.render();
            assert_eq!(
                sample(
                    &tabbed,
                    tile.x - h.theme.focus_offset - h.theme.focus_width * 0.5
                ),
                h.theme.palette.focus
            );
        } else {
            assert_eq!(
                sample(
                    &pixels,
                    tile.x - h.theme.focus_offset - h.theme.focus_width * 0.5
                ),
                h.theme.palette.focus
            );
        }
    }
}

#[test]
fn data_colors_also_adapt_to_replaced_surfaces() {
    let mut theme = Theme::default_dark();
    for channel in 0..=255 {
        theme.palette.surface = rusty_gui::Color::rgb(channel, channel, channel);
        for index in 0..DATA_PALETTE_LEN {
            assert!(data_color(&theme, index).contrast_ratio(theme.palette.surface) >= 3.);
        }
    }
}

#[test]
fn invalid_draft_preserves_the_last_valid_color_and_preset_change_clears_it() {
    let mut h = host(ThemeMode::Dark, false, 600);
    click(&mut h, "TextBox");
    h.dispatch(&Event::TextInput("f0a".into()));
    changed(&mut h);
    h.dispatch(&Event::TextInput("!".into()));
    assert!(!h.widget.take_changed());
    assert_eq!(h.widget.selection().custom_accent.as_deref(), Some("f0a"));
    key(&mut h, Key::Escape);
    assert!(
        h.dispatch(&Event::KeyDown {
            keypad: false,
            key: Key::Tab,
            modifiers: Modifiers {
                shift: true,
                ..Default::default()
            }
        })
        .handled
    );
    key(&mut h, Key::End);
    changed(&mut h);
    assert_eq!(h.widget.selection().density, Density::Compact);
    click(&mut h, "Ocean");
    changed(&mut h);
    assert_eq!(h.widget.selection().custom_accent, None);
    click(&mut h, "Ocean");
    assert!(!h.widget.take_changed());
}

#[test]
fn circle_controls_and_motion_can_be_changed_independently() {
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        for compact in [false, true] {
            let mut h = host(mode, compact, 620);
            click(&mut h, "Circle");
            changed(&mut h);
            assert_eq!(h.theme.radii.control(), h.theme.radii.pill);
            assert!(h.theme.radii.xl < h.theme.radii.pill);
            for (name, lively, reduced) in [
                ("Lively", true, false),
                ("Off", false, true),
                ("Standard", false, false),
            ] {
                click(&mut h, name);
                changed(&mut h);
                assert_eq!(h.theme.motion.is_lively(), lively);
                assert_eq!(h.theme.motion.reduced, reduced);
                h.theme.motion.reduced = true;
                assert!(!h.theme.motion.is_lively());
                h.theme = h.widget.active_theme();
            }
        }
    }
}

#[test]
fn light_presets_share_two_resting_fills_and_distinct_interaction_states() {
    let base = Theme::default_light().palette;
    for preset_index in 0..BUILTIN_PRESETS.len() {
        let theme = ThemeSelection {
            preset_index,
            mode: ThemeMode::Light,
            ..Default::default()
        }
        .build_theme();
        let p = theme.palette;
        for fill in [p.bg, p.surface, p.surface_overlay, p.surface_control] {
            assert_eq!(fill, base.surface);
        }
        assert_eq!(p.surface_sunken, base.surface_sunken);
        assert_eq!(p.surface_raised, base.surface_sunken);
        let steps = [p.surface, p.surface_sunken, p.hover, p.press];
        for pair in steps.windows(2) {
            assert!(pair[0].to_oklch().l > pair[1].to_oklch().l);
        }
        for fill in steps {
            assert_eq!(fill.r, fill.g);
            assert_eq!(fill.g, fill.b);
            assert!(p.muted.contrast_ratio(fill) >= 4.5);
        }
        let mut badge = rusty_gui::Badge::new("Local preview");
        let ctx = rusty_gui::UiContext {
            theme: &theme,
            scale_factor: 2.,
            compact: false,
            focused: None,
            focus_visible: false,
        };
        let node = badge.layout(rusty_gui::Rect::new(0., 0., 160., 32.), &ctx);
        assert_eq!(node.contrast.unwrap().bg, p.surface_sunken);
    }
}

#[test]
fn scrolled_selector_paints_only_complete_headings_and_reveals_them_with_focus() {
    use rusty_gui::scene::Primitive;

    fn shows_density(host: &mut Host) -> bool {
        host.record_scene().commands.iter().any(
            |command| matches!(&command.primitive, Primitive::TextRun(run) if run.text == "Density"),
        )
    }

    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for compact in [false, true] {
            let mut h = host(mode, compact, 380);
            let card = h.layout();
            let heading = card
                .children
                .iter()
                .find(|n| n.label == "Density")
                .unwrap()
                .bounds;
            h.height = (heading.center().y + h.padding.bottom).ceil() as u32;
            assert!(h.audit().is_empty());
            assert!(!shows_density(&mut h));
            h.focused = Some(h.widget.id());
            for _ in 0..4 {
                key(&mut h, Key::Tab);
            }
            assert!(shows_density(&mut h));
            let target = target(&mut h, "Comfortable");
            assert!(h.viewport().contains(target));
            h.height = 164;
            let card = h.layout();
            let heading = card
                .children
                .iter()
                .find(|n| n.label == "Density")
                .unwrap()
                .bounds;
            // A wheel can land midway through a label at either end of the card.
            h.dispatch(&Event::Scroll {
                pos: card.bounds.center(),
                delta_y: heading.center().y - card.bounds.y,
                delta_x: 0.,
                modifiers: Modifiers::default(),
            });
            let scrolled = h.layout();
            let top = scrolled
                .children
                .iter()
                .find(|n| n.label == "Density")
                .unwrap()
                .bounds;
            assert!(top.y < card.bounds.y && top.bottom() > card.bounds.y);
            assert!(!shows_density(&mut h));
            key(&mut h, Key::Tab);
            h.dispatch(&Event::KeyDown {
                keypad: false,
                key: Key::Tab,
                modifiers: Modifiers {
                    shift: true,
                    ..Modifiers::default()
                },
            });
            assert!(shows_density(&mut h));
            assert!(h.audit().is_empty());
        }
    }
}
