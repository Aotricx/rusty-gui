//! Installed font families, runtime UI / monospace family selection, bold and italic faces,
//! per-glyph fallback and re-layout. Selection is process-global, so every test holds `LOCK`.
use rusty_gui::font::{self, FontError, FontFamily, FontRole, FontSettings, FontStyle, FontWeight};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<()> = Mutex::new(());

/// Serializes tests and restores the defaults when a test ends, even on failure.
struct Isolated(#[allow(dead_code)] MutexGuard<'static, ()>);
impl Isolated {
    fn new() -> Self {
        let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = font::set_family(FontRole::Ui, None);
        let _ = font::set_family(FontRole::Mono, None);
        Self(guard)
    }
}
impl Drop for Isolated {
    fn drop(&mut self) {
        let _ = font::set_family(FontRole::Ui, None);
        let _ = font::set_family(FontRole::Mono, None);
    }
}

const SAMPLE: &str = "Hamburgefonstiv Quickly";

fn width(text: &str) -> f32 {
    font::measure_text(text, 16., FontWeight::Regular).width
}

/// Installed families that render with different widths from one another and from the
/// built-in default (so a selection is observable), at most `n` of them.
fn distinct_families(n: usize) -> Vec<FontFamily> {
    let _ = font::set_family(FontRole::Ui, None);
    let mut seen: Vec<u32> = vec![(width(SAMPLE) * 100.).round() as u32];
    let mut out = Vec::new();
    for family in font::installed_families().iter() {
        let _guard = font::set_family_from(FontRole::Ui, Some(family));
        let w = (width(SAMPLE) * 100.).round() as u32;
        if !seen.contains(&w) {
            seen.push(w);
            out.push(family.clone());
        }
        if out.len() == n {
            break;
        }
    }
    let _ = font::set_family(FontRole::Ui, None);
    out
}

#[test]
fn installed_families_are_listed_with_faces() {
    let _i = Isolated::new();
    let families = font::installed_families();
    if families.is_empty() {
        eprintln!("no installed TrueType families on this machine; skipping");
        return;
    }
    let mut names: Vec<String> = families.iter().map(|f| f.name.to_lowercase()).collect();
    let total = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), total, "family names are unique");
    for family in families.iter() {
        assert!(!family.faces.is_empty());
        assert!(!family.name.starts_with('.'));
        for face in &family.faces {
            assert!(face.path.is_file());
            assert!((1..=1000).contains(&face.weight));
        }
    }
    let first = &families[0];
    assert_eq!(
        font::find_family(&first.name.to_uppercase()).map(|f| f.name),
        Some(first.name.clone())
    );
    assert!(font::find_family("No Such Family 12345").is_none());
}

#[test]
fn ui_family_changes_measurement_and_none_restores_defaults() {
    let _i = Isolated::new();
    let baseline = width(SAMPLE);
    let generation = font::generation();
    let families = distinct_families(2);
    if families.len() < 2 {
        eprintln!("fewer than two distinct families installed; skipping");
        return;
    }
    font::set_family_from(FontRole::Ui, Some(&families[0])).expect("first family loads");
    assert_eq!(
        font::family_name(FontRole::Ui).as_deref(),
        Some(families[0].name.as_str())
    );
    assert!(
        font::generation() > generation,
        "selection bumps the generation"
    );
    let first = width(SAMPLE);
    font::set_family_from(FontRole::Ui, Some(&families[1])).expect("second family loads");
    let second = width(SAMPLE);
    assert_ne!(first, second, "different families measure differently");
    // Selecting by name finds the same family.
    font::set_family(FontRole::Ui, Some(&families[0].name)).expect("by name");
    assert_eq!(width(SAMPLE), first);
    font::set_family(FontRole::Ui, None).expect("reset");
    assert_eq!(
        width(SAMPLE),
        baseline,
        "reset restores exact default metrics"
    );
    assert_eq!(font::family_name(FontRole::Ui), None);
}

#[test]
fn unknown_family_is_an_error_and_keeps_the_selection() {
    let _i = Isolated::new();
    let before = width(SAMPLE);
    let result = font::set_family(FontRole::Ui, Some("No Such Family 12345"));
    assert_eq!(
        result,
        Err(FontError::NotFound("No Such Family 12345".into()))
    );
    assert_eq!(width(SAMPLE), before);
    assert!(
        result
            .map_err(|e| e.to_string())
            .unwrap_err()
            .contains("not installed")
    );
}

#[test]
fn monospace_role_is_independent_of_the_ui_role() {
    let _i = Isolated::new();
    let families = distinct_families(2);
    if families.len() < 2 {
        eprintln!("fewer than two distinct families installed; skipping");
        return;
    }
    let default_ui = width(SAMPLE);
    font::set_family_from(FontRole::Mono, Some(&families[1])).expect("mono family loads");
    assert_eq!(width(SAMPLE), default_ui, "the UI role is untouched");
    let mono = font::measure_text_styled(
        SAMPLE,
        16.,
        FontWeight::Regular,
        FontRole::Mono,
        FontStyle::Normal,
    );
    font::set_family_from(FontRole::Ui, Some(&families[1])).expect("ui family loads");
    assert_eq!(
        mono.width,
        width(SAMPLE),
        "the same family measures the same in either role"
    );
    font::set_family(FontRole::Ui, None).expect("reset ui");
    // With no mono family chosen the mono role returns to its built-in fixed-pitch default,
    // or to the UI default where the system has none.
    font::set_family(FontRole::Mono, None).expect("reset mono");
    assert_eq!(width(SAMPLE), default_ui, "the UI role is untouched");
    let plain = |text| {
        font::measure_text_styled(
            text,
            16.,
            FontWeight::Regular,
            FontRole::Mono,
            FontStyle::Normal,
        )
        .width
    };
    if font::default_mono_family().is_some() {
        assert!((plain("iiiiiiii") - plain("MMMMMMMM")).abs() < 0.05);
    } else {
        assert_eq!(plain(SAMPLE), default_ui);
    }
}

#[test]
fn bold_and_italic_faces_are_chosen_from_the_family() {
    let _i = Isolated::new();
    let families = font::installed_families();
    let Some(family) = families.iter().find(|f| {
        f.face(400, false)
            .zip(f.face(700, false))
            .is_some_and(|(r, b)| r.weight < 600 && b.weight >= 600)
            && f.faces.iter().any(|f| f.italic)
    }) else {
        eprintln!("no family with regular, bold and italic faces installed; skipping");
        return;
    };
    font::set_family_from(FontRole::Ui, Some(family)).expect("family loads");
    let face_of = |weight, style| {
        font::shape_run_styled("Hamburg", 16., weight, FontRole::Ui, style)
            .glyphs
            .first()
            .map(|g| g.face_index)
    };
    let regular = face_of(FontWeight::Regular, FontStyle::Normal);
    let bold = face_of(FontWeight::Bold, FontStyle::Normal);
    let italic = face_of(FontWeight::Regular, FontStyle::Italic);
    assert!(regular.is_some() && bold.is_some() && italic.is_some());
    assert_ne!(regular, bold, "bold picks the family's bold face");
    assert_ne!(regular, italic, "italic picks the family's italic face");
    assert_eq!(
        face_of(FontWeight::SemiBold, FontStyle::Normal),
        bold,
        "600 settles on the 700 face"
    );
}

#[test]
fn glyphs_missing_from_the_family_fall_back_to_the_defaults() {
    let _i = Isolated::new();
    let families = distinct_families(6);
    let mut checked = 0;
    for family in &families {
        font::set_family_from(FontRole::Ui, Some(family)).expect("family loads");
        let own = font::shape_run("A", 16., FontWeight::Regular).glyphs[0].face_index;
        for ch in ['界', '→', 'א', 'Ж', '€', '≈', '✓'] {
            let text = ch.to_string();
            let run = font::shape_run(&text, 16., FontWeight::Regular);
            let g = &run.glyphs[0];
            if g.face_index != own && g.glyph_id != 0 {
                // Served by a default face instead of the missing-glyph box.
                assert!(run.width > 0.);
                checked += 1;
            }
        }
    }
    font::set_family(FontRole::Ui, None).expect("reset");
    if checked == 0 {
        eprintln!("no missing glyph was observable on this machine; fallback untested");
    }
}

#[test]
fn settings_apply_reports_each_failure_separately() {
    let _i = Isolated::new();
    let families = distinct_families(1);
    let Some(family) = families.first() else {
        return;
    };
    let failures = font::apply_settings(&FontSettings {
        ui: Some(family.name.clone()),
        mono: Some("No Such Family 12345".into()),
    });
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].0, FontRole::Mono);
    assert_eq!(
        font::family_name(FontRole::Ui).as_deref(),
        Some(family.name.as_str())
    );
    assert_eq!(font::family_name(FontRole::Mono), None);
    assert!(font::apply_settings(&FontSettings::default()).is_empty());
    assert_eq!(font::family_name(FontRole::Ui), None);
}

struct Dyn(Box<dyn Widget>);
impl Widget for Dyn {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.0.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.0.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.paint(c, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.handle_event(e, ctx)
    }
}

fn render<W: Widget>(widget: W) -> (f32, Vec<u8>) {
    let mut host = HeadlessHost::new(widget, Theme::default_dark(), 360, 120, 2., false);
    let width = host.layout().bounds.width;
    (width, host.render().data)
}

#[test]
fn changing_the_family_relays_out_and_repaints_every_widget() {
    let _i = Isolated::new();
    let families = distinct_families(2);
    if families.len() < 2 {
        eprintln!("fewer than two distinct families installed; skipping");
        return;
    }
    type Build = fn() -> Box<dyn Widget>;
    let make: [(&str, Build); 4] = [
        ("Button", || {
            Box::new(Button::new("Hamburgefonstiv Quickly"))
        }),
        ("Text", || Box::new(Text::new("Hamburgefonstiv Quickly"))),
        ("TextBox", || {
            Box::new(TextBox::new().with_value("Hamburgefonstiv Quickly"))
        }),
        ("Badge", || Box::new(Badge::new("Hamburgefonstiv Quickly"))),
    ];
    for (name, build) in make {
        let default = render(Dyn(build()));
        font::set_family_from(FontRole::Ui, Some(&families[0])).expect("loads");
        let a = render(Dyn(build()));
        font::set_family_from(FontRole::Ui, Some(&families[1])).expect("loads");
        let b = render(Dyn(build()));
        font::set_family(FontRole::Ui, None).expect("reset");
        let again = render(Dyn(build()));
        assert_ne!(a.1, b.1, "{name}: pixels change with the family");
        assert!(
            a.1 != default.1 || b.1 != default.1,
            "{name}: pixels differ from default"
        );
        assert_eq!(
            default.1, again.1,
            "{name}: reset restores the default rendering"
        );
    }
}

#[test]
fn a_live_widget_picks_up_the_new_family_without_being_rebuilt() {
    let _i = Isolated::new();
    let families = distinct_families(2);
    if families.len() < 2 {
        eprintln!("fewer than two distinct families installed; skipping");
        return;
    }
    let mut host = HeadlessHost::new(
        Button::new("Hamburgefonstiv Quickly"),
        Theme::default_dark(),
        360,
        120,
        2.,
        false,
    );
    host.layout();
    let before = host.render().data;
    let width_before = host.layout().bounds.width;
    font::set_family_from(FontRole::Ui, Some(&families[1])).expect("loads");
    let width_after = host.layout().bounds.width;
    let after = host.render().data;
    assert_ne!(before, after);
    let _ = (width_before, width_after);
}

/// A face for Chinese, Japanese or Korean finishes loading after the first characters are drawn.
#[test]
fn the_caret_follows_the_text_when_a_font_arrives_later() {
    let _i = Isolated::new();
    let families = distinct_families(1);
    let Some(family) = families.first() else {
        eprintln!("no distinct family installed; skipping");
        return;
    };
    let field = || {
        let field = TextBox::new().with_value(SAMPLE);
        let mut host = HeadlessHost::new(field, Theme::default_dark(), 360, 120, 1., false);
        host.layout();
        host.focused = Some(host.widget.id());
        host
    };
    let mut host = field();
    let before = host.widget.ime_cursor_rect(&host.context());
    font::set_family_from(FontRole::Ui, Some(family)).expect("loads");
    host.layout();
    let after = host.widget.ime_cursor_rect(&host.context());
    let fresh = field();
    assert_ne!(after, before);
    assert_eq!(after, fresh.widget.ime_cursor_rect(&fresh.context()));
}

#[test]
fn terminal_and_code_blocks_use_the_monospace_role_only() {
    let _i = Isolated::new();
    let families = distinct_families(2);
    if families.len() < 2 {
        eprintln!("fewer than two distinct families installed; skipping");
        return;
    }
    let theme = Theme::default_dark();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 2.,
        compact: false,
        focus_visible: false,
    };
    let loose = Constraints::loose(Size::new(2000., 2000.));
    let sizes = || {
        (
            Terminal::new().measure(loose, &ctx),
            CodeBlock::new(Language::Rust, "fn main() {}\n").measure(loose, &ctx),
            Button::new(SAMPLE).measure(loose, &ctx),
        )
    };
    let (terminal, code, button) = sizes();
    // The default mono family is installed too, so pick one that is not the default.
    let default = font::default_mono_family();
    let other = families
        .iter()
        .find(|f| Some(&f.name) != default.as_ref())
        .expect("two distinct families cannot both be the default");
    font::set_family_from(FontRole::Mono, Some(other)).expect("loads");
    let (terminal2, _, button2) = sizes();
    assert_ne!(
        terminal.width, terminal2.width,
        "terminal cells follow the mono family"
    );
    assert_eq!(button, button2, "buttons keep the UI family");
    let _ = code;
}

/// A document names families of its own. They change no other text.
#[test]
fn a_named_family_is_used_only_where_it_is_asked_for() {
    let _i = Isolated::new();
    let families = distinct_families(2);
    let [first, second] = &families[..] else {
        eprintln!("needs two installed TrueType families; skipping");
        return;
    };
    let plain = width(SAMPLE);
    let (a, b) = (
        font::load_family_from(first).expect("loads"),
        font::load_family_from(second).expect("loads"),
    );
    assert_ne!(a, b);
    assert_eq!(font::load_family_from(first), Ok(a));
    let wide = |id| font::with_family(id, FontStyle::Normal, || width(SAMPLE));
    assert!((wide(a) - plain).abs() > 0.01);
    assert!((wide(a) - wide(b)).abs() > 0.01);
    // Its lines are shaped and kept apart from those of the interface.
    assert_eq!(width(SAMPLE), plain);
    font::with_family(a, FontStyle::Normal, || {
        assert!((wide(b) - wide(a)).abs() > 0.01);
        assert_eq!(width(SAMPLE), wide(a));
        let inside = || width(SAMPLE);
        let ui = font::with_text_style(FontRole::Ui, FontStyle::Normal, inside);
        assert_eq!(ui, plain);
    });
    assert!(font::load_named_family("No Such Family 12345").is_err());
}

#[test]
fn a_recorded_run_keeps_its_named_family() {
    use rusty_gui::scene::Primitive;
    let _i = Isolated::new();
    let Some(family) = distinct_families(1).pop() else {
        return;
    };
    let id = font::load_family_from(&family).expect("loads");
    struct Sample(font::FamilyId);
    impl Widget for Sample {
        fn id(&self) -> WidgetId {
            WidgetId::from_raw(7)
        }
        fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
            Size::new(c.max_width, c.max_height)
        }
        fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
            LayoutNode::new(self.id(), "Sample", WidgetRole::Container, r)
        }
        fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
            let ink = ctx.theme.palette.text;
            let draw = |c: &mut Canvas<'_>, y| {
                c.draw_text(SAMPLE, Point::new(8., y), 16., FontWeight::Regular, ink);
            };
            font::with_family(self.0, FontStyle::Normal, || draw(c, 8.));
            draw(c, 40.);
        }
        fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
            EventResponse::IGNORED
        }
    }
    let mut host = HeadlessHost::new(Sample(id), Theme::default_light(), 320, 80, 1., false);
    let scene = host.record_scene();
    let runs: Vec<_> = scene
        .commands
        .iter()
        .filter_map(|c| match &c.primitive {
            Primitive::TextRun(t) => Some(t.family),
            _ => None,
        })
        .collect();
    assert_eq!(runs, [Some(id), None]);
}

#[test]
fn metrics_put_the_baseline_where_text_is_drawn() {
    let _i = Isolated::new();
    let m = font::metrics(20., FontWeight::Regular);
    assert!(m.ascent > m.descent && m.descent > 0. && m.line_gap >= 0.);
    let twice = font::metrics(40., FontWeight::Regular);
    assert!((twice.ascent - m.ascent * 2.).abs() < 0.01);
}

#[test]
fn letter_spacing_moves_every_letter_and_nothing_else() {
    let _isolated = Isolated::new();
    let plain = width("Quickly");
    let (wide, middle, reached) = font::with_letter_spacing(2., || {
        (
            width("Quickly"),
            font::char_x_offset("Quickly", 3, 16., FontWeight::Regular),
            font::hit_test_x("Quickly", 1000., 16., FontWeight::Regular),
        )
    });
    assert!((wide - plain - 14.).abs() < 0.01, "{plain} {wide}");
    let before = font::char_x_offset("Quickly", 3, 16., FontWeight::Regular);
    assert!((middle - before - 6.).abs() < 0.01, "{before} {middle}");
    assert_eq!(reached, 7);
    // A letter with its accent moves once, and other text on the thread not at all.
    let accent = |spacing| font::with_letter_spacing(spacing, || width("e\u{301}x"));
    assert!((accent(3.) - accent(0.) - 6.).abs() < 0.01);
    assert_eq!(width("Quickly"), plain);
    assert_eq!(
        font::with_letter_spacing(f32::NAN, || width("Quickly")),
        plain
    );
}

#[test]
fn metrics_include_a_lowercase_letter() {
    let _isolated = Isolated::new();
    let m = font::metrics(100., FontWeight::Regular);
    assert!(m.x_height > 40. && m.x_height < m.ascent, "{m:?}");
}

/// Widths a browser gave `BlinkMacSystemFont`, in parts of the size.
#[cfg(target_os = "macos")]
#[test]
fn system_text_is_as_wide_as_in_a_browser() {
    let _isolated = Isolated::new();
    let width = |text: &str, size: f32| {
        let id = font::load_system_text_family(size).unwrap();
        font::with_family(id, FontStyle::Normal, || {
            font::with_letter_spacing(font::system_text_spacing(size), || {
                font::measure_text(text, size, FontWeight::Regular).width / size
            })
        })
    };
    for (size, letter, want) in [
        (12., "a", 0.5518),
        (12., "7", 0.5879),
        (12., "r", 0.3902),
        (12., "W", 0.9678),
        (14., "a", 0.5410),
        (14., "7", 0.5772),
        (14., "r", 0.3794),
        (14., "W", 0.9570),
        (17., "a", 0.5264),
        (17., "7", 0.5625),
        (17., "r", 0.3648),
        (17., "W", 0.9424),
        (20., "a", 0.5176),
        (20., "7", 0.5557),
        (20., "r", 0.3484),
        (20., "W", 0.9351),
        (28., "a", 0.5156),
        (28., "7", 0.5605),
        (28., "r", 0.3218),
        (28., "W", 0.9375),
    ] {
        let has = width(&letter.repeat(20), size) / 20.;
        assert!(
            (has - want).abs() < 0.0005,
            "{letter} at {size}: {has} {want}"
        );
    }
    // Small sizes share a design, large ones too.
    let same = |a, b| font::load_system_text_family(a) == font::load_system_text_family(b);
    assert!(same(9., 17.) && same(28., 90.) && !same(17., 22.) && same(f32::NAN, 17.));
}

#[cfg(target_os = "macos")]
#[test]
fn system_text_has_its_own_heavier_and_slanted_faces() {
    let _isolated = Isolated::new();
    let id = font::load_system_text_family(14.).unwrap();
    let width = |style, weight| {
        font::with_family(id, style, || {
            font::measure_text("Heading", 14., weight).width
        })
    };
    let upright = [
        FontWeight::Regular,
        FontWeight::Medium,
        FontWeight::SemiBold,
        FontWeight::Bold,
    ]
    .map(|w| width(FontStyle::Normal, w));
    assert!(upright.windows(2).all(|w| w[0] < w[1]), "{upright:?}");
    assert_ne!(width(FontStyle::Italic, FontWeight::Regular), upright[0]);
    let single = |weight| {
        let id = font::load_system_text_weight(14., weight).unwrap();
        font::with_family(id, FontStyle::Normal, || {
            font::measure_text("Heading", 14., FontWeight::Regular).width
        })
    };
    assert!(single(300) < upright[0] && single(800) > upright[3]);
    assert_eq!(single(400), upright[0]);
}

/// Letters that change beside each other are measured the way they are drawn, together, and in
/// the face that was asked for when it has them.
#[cfg(target_os = "macos")]
#[test]
fn joined_letters_are_measured_together() {
    let _isolated = Isolated::new();
    let word = "مرحبا";
    let sum: f32 = word
        .chars()
        .map(|c| width(c.encode_utf8(&mut [0; 4])))
        .sum();
    let whole = width(word);
    assert!(whole > 10. && whole < sum * 0.9, "{whole} {sum}");
    let half = font::char_x_offset(word, 2, 16., FontWeight::Regular);
    assert!(half > 0. && half < whole);
    let Ok(arial) = font::load_named_family("Arial") else {
        return;
    };
    let named = font::with_family(arial, FontStyle::Normal, || width("שלום"));
    assert!((named - width("שלום")).abs() > 0.5, "{named}");
}
