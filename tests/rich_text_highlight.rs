//! External selection and highlight spans on `RichText` (search matches, transcript selection).

use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::text::TextPosition;

const TEXT: &str = "Find the needle in a haystack with another needle";

fn rich() -> RichText {
    RichText::new([TextSpan::new(TEXT)])
}

fn host(w: RichText, theme: Theme, compact: bool) -> HeadlessHost<RichText> {
    HeadlessHost::new(w, theme, 360, 120, 2.0, compact)
}

/// Finds the first pixel in the widget's first line that equals `color`.
fn has_color(p: &Pixmap, color: Color) -> bool {
    p.data
        .chunks_exact(4)
        .any(|px| px[0] == color.r && px[1] == color.g && px[2] == color.b)
}

fn needles() -> Vec<std::ops::Range<usize>> {
    TEXT.match_indices("needle")
        .map(|(i, m)| i..i + m.len())
        .collect()
}

#[test]
fn external_selection_is_clamped_snapped_and_reported() {
    let mut w = rich();
    assert_eq!(w.plain_text(), TEXT);
    w.set_selection(9..15);
    assert_eq!(w.selection(), 9..15);
    assert_eq!(w.selected_text(), "needle");
    w.set_selection(5..10_000);
    assert_eq!(w.selection(), 5..TEXT.len());
    let (late, early) = (20, 4);
    w.set_selection(late..early);
    assert_eq!(w.selection(), 4..20, "reversed ranges are ordered");
    w.clear_selection();
    assert!(w.selection().is_empty());
    let w = RichText::new([TextSpan::new("héllo 🌍 world")]).with_selection(2..9);
    let sel = w.selection();
    assert!(w.plain_text().is_char_boundary(sel.start) && w.plain_text().is_char_boundary(sel.end));
}

#[test]
fn selection_paints_with_the_theme_selected_color_without_focus() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        let selected = theme.palette.selected;
        let mut plain = host(rich(), theme.clone(), false);
        assert!(!has_color(&plain.render(), selected));
        let mut sel = host(rich().with_selection(9..15), theme.clone(), false);
        assert!(has_color(&sel.render(), selected), "selection fill drawn");
    }
}

#[test]
fn highlights_paint_distinct_match_and_active_backgrounds() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        let m = theme.palette.bg.mix(theme.palette.warning, 0.28);
        let a = theme.palette.bg.mix(theme.palette.warning, 0.55);
        let r = needles();
        let mut w = host(
            rich().with_highlights([Highlight::new(r[0].clone()), Highlight::new(r[1].clone())]),
            theme.clone(),
            false,
        );
        let px = w.render();
        assert!(has_color(&px, m));
        assert!(!has_color(&px, a));
        let mut w = host(
            rich().with_highlights([
                Highlight::new(r[0].clone()),
                Highlight::new(r[1].clone()).active(),
            ]),
            theme.clone(),
            false,
        );
        let px = w.render();
        assert!(has_color(&px, m) && has_color(&px, a));
        let mut none = host(rich(), theme.clone(), false);
        assert!(!has_color(&none.render(), m));
    }
}

#[test]
fn highlight_ranges_are_sanitized() {
    let mut w = rich();
    w.set_highlights([
        Highlight::new(5..5),
        Highlight::new(40..9_999),
        Highlight::new(2_000..3_000),
    ]);
    assert_eq!(w.highlights().len(), 1);
    assert_eq!(w.highlights()[0].range, 40..TEXT.len());
    w.clear_highlights();
    assert!(w.highlights().is_empty());
}

#[test]
fn highlighted_and_selected_text_pass_all_probes_in_every_configuration() {
    let r = needles();
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let w = rich()
                .with_highlights([
                    Highlight::new(r[0].clone()),
                    Highlight::new(r[1].clone()).active(),
                ])
                .with_selection(0..4);
            let mut h = host(w, theme.clone(), compact);
            let findings = h.audit();
            assert!(findings.is_empty(), "{findings:?}");
        }
    }
}

#[test]
fn highlight_text_keeps_aa_contrast() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for amount in [0.28, 0.55] {
            let bg = theme.palette.bg.mix(theme.palette.warning, amount);
            assert!(
                theme.palette.text.contrast_ratio(bg) >= 4.5,
                "amount {amount}"
            );
        }
    }
}

#[test]
fn application_can_hit_test_through_the_exposed_layout() {
    let mut h = host(rich(), Theme::default_dark(), false);
    h.layout();
    let layout = h.widget.text_layout();
    assert_eq!(layout.text(), TEXT);
    let caret = layout.caret_rect(TextPosition::at(9), 1.0);
    let hit = layout.hit_test(Point::new(caret.x + 0.25, caret.y + 2.0));
    assert_eq!(hit.byte, 9);
}
