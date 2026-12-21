//! The monospace role uses a fixed-pitch system family when none is selected.
use rusty_gui::font::{self, FontRole, FontStyle, FontWeight};

#[test]
fn unselected_mono_role_is_fixed_pitch_and_ui_role_is_unchanged() {
    assert_eq!(font::family_name(FontRole::Mono), None);
    let width = |role, text| {
        font::measure_text_styled(text, 14., FontWeight::Regular, role, FontStyle::Normal).width
    };
    let Some(name) = font::default_mono_family() else {
        // A system with none of the known monospace faces keeps the interface face.
        assert_eq!(width(FontRole::Mono, "iiii"), width(FontRole::Ui, "iiii"));
        return;
    };
    assert!(!name.is_empty());
    let (narrow, wide) = (
        width(FontRole::Mono, "iiiiiiii"),
        width(FontRole::Mono, "MMMMMMMM"),
    );
    assert!(
        narrow > 0. && (narrow - wide).abs() < 0.05,
        "{name}: {narrow} vs {wide}"
    );
    // A monospace M is about 0.6em; the proportional interface M is much wider than its i.
    assert!(wide / 8. < 14. * 0.7, "{name}: {wide}");
    assert!(width(FontRole::Ui, "MMMMMMMM") > width(FontRole::Ui, "iiiiiiii") * 1.5);
    // Bold and italic still measure on the same grid.
    let bold = font::measure_text_styled(
        "MMMMMMMM",
        14.,
        FontWeight::Bold,
        FontRole::Mono,
        FontStyle::Italic,
    )
    .width;
    assert!(
        (bold - wide).abs() < 0.5,
        "{name}: bold italic {bold} vs {wide}"
    );
}
