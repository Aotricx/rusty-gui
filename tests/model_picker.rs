//! Staged model and reasoning choices across desktop and handheld layouts.
use rusty_gui::{platform::headless::HeadlessHost, *};
type Host = HeadlessHost<ModelPicker>;
fn sample(compact: bool, light: bool, width: u32) -> Host {
    let choices = vec![
        ModelRoute::new("one", "Atlas", "a", "Atlas Small"),
        ModelRoute::new("two", "Aurora", "b", "Aurora Pro")
            .effort("low", "Low", "Quick answers")
            .effort("high", "High", "Complex problems"),
        ModelRoute::new("two", "Aurora", "c", "Aurora Lite"),
    ];
    let mut picker = ModelPicker::new(choices);
    picker.set_viewport(Rect::new(0., 0., width as f32, 520.));
    picker.set_selection("one", "a", "");
    Host::new(
        picker,
        if light {
            Theme::default_light()
        } else {
            Theme::default_dark()
        },
        width,
        520,
        2.,
        compact,
    )
}
fn find(n: &LayoutNode, label: &str) -> Option<Rect> {
    if n.label == label {
        Some(n.bounds)
    } else {
        n.children.iter().find_map(|x| find(x, label))
    }
}
fn click(h: &mut Host, label: &str) {
    let pos = find(&h.layout(), label)
        .unwrap_or_else(|| panic!("missing {label}"))
        .center();
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    h.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    h.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
}
fn key(h: &mut Host, key: Key) {
    h.dispatch(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
        keypad: false,
    });
}
#[test]
fn staged_clicks_and_audited_cards() {
    for (width, compact) in [(860, false), (390, true), (320, true)] {
        for light in [true, false] {
            let mut h = sample(compact, light, width);
            for (step, label) in ["Model picker", "Aurora", "Aurora Pro"].iter().enumerate() {
                click(&mut h, label);
                assert!(h.widget.take_changed().is_none());
                assert!(h.audit().is_empty(), "{width} {step} {:?}", h.audit());
                if let Ok(dir) = std::env::var("PICKER_SHOTS") {
                    h.render_to_png(format!("{dir}/{width}-{light}-{step}.png"))
                        .unwrap();
                }
            }
            click(&mut h, "High");
            let picked = h.widget.take_changed().unwrap();
            assert_eq!(
                (
                    picked.provider.as_str(),
                    picked.model.as_str(),
                    picked.effort.as_str()
                ),
                ("two", "b", "high")
            );
            assert!(!h.widget.is_open());
        }
    }
}
#[test]
fn keyboard_back_and_dismiss_do_not_commit() {
    let mut h = sample(true, false, 320);
    click(&mut h, "Model picker");
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Enter);
    key(&mut h, Key::Enter);
    assert!(find(&h.layout(), "High").is_some());
    key(&mut h, Key::ArrowLeft);
    assert!(find(&h.layout(), "Aurora Lite").is_some());
    key(&mut h, Key::Escape);
    assert!(!h.widget.is_open());
    assert!(h.widget.take_changed().is_none());
    click(&mut h, "Model picker");
    key(&mut h, Key::Enter);
    key(&mut h, Key::Enter);
    assert_eq!(h.widget.take_changed().unwrap().model, "a");
}

#[test]
fn short_lists_shrink_search_and_outside_cancel() {
    let mut h = sample(true, true, 390);
    click(&mut h, "Model picker");
    h.dispatch(&Event::TextInput("Aur".into()));
    let tree = h.layout();
    assert!(find(&tree, "Atlas").is_none());
    click(&mut h, "Aurora");
    click(&mut h, "Aurora Pro");
    h.layout();
    assert!(h.widget.overlay_bounds().unwrap().height < 240.);
    h.dispatch(&Event::PointerDown {
        pos: Point::new(0., 0.),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    assert!(!h.widget.is_open());
    assert_eq!(h.widget.selection().model, "a");
    h.widget.set_disabled(true);
    click(&mut h, "Model picker");
    assert!(!h.widget.is_open());
}

#[test]
fn keyboard_reveals_last_option_and_scopes_effort() {
    let mut h = sample(false, true, 860);
    h.widget.set_options(
        (0..40)
            .map(|i| {
                ModelRoute::new("one", "Atlas", &format!("{i}"), &format!("Variant {i}"))
                    .effort("low", "Low", "")
                    .effort("high", "High", "")
                    .default_effort("high")
            })
            .collect(),
    );
    click(&mut h, "Model picker");
    key(&mut h, Key::End);
    assert!(find(&h.layout(), "Variant 39").is_some());
    key(&mut h, Key::Enter);
    key(&mut h, Key::Enter);
    let selection = h.widget.take_changed().unwrap();
    assert_eq!(selection.model, "39");
    assert_eq!(selection.effort, "high");
}

#[test]
fn fractional_trigger_origin_keeps_the_final_row_visible() {
    for top in (1..380).map(|i| i as f32 * 0.7) {
        let mut h = sample(false, false, 860).with_padding(Insets {
            top,
            ..Insets::ZERO
        });
        click(&mut h, "Model picker");
        assert!(
            find(&h.layout(), "Aurora").is_some(),
            "missing last provider at y={top}"
        );
    }
}

#[test]
fn widths_follow_the_spacing_tokens() {
    let width = |scale: f32| {
        let mut theme = Theme::default_dark();
        theme.spacing.s4 *= scale;
        theme.spacing.s8 *= scale;
        let h = Host::new(ModelPicker::new(Vec::new()), theme, 800, 520, 2., false);
        h.widget
            .measure(Constraints::loose(Size::new(2000., 200.)), &h.context())
            .width
    };
    assert_eq!(width(1.), 240.);
    assert_eq!(width(2.), 480.);
}
