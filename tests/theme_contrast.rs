//! Verifies OKLCH color math, sRGB gamut mapping, 12-step theme generation across hues,
//! WCAG 2.2 AA contrast guarantees, and zero-overshoot motion curves.

use rusty_gui::{Color, CornerStyle, Density, Motion, Oklch, Theme, ThemeMode};

#[test]
fn oklch_roundtrip_preserves_srgb_colors() {
    let samples = [
        "#2bb3a8", "#f2a65a", "#3b82f6", "#e11d48", "#84cc16", "#18181b", "#f8fafc",
    ];
    for hex in samples {
        let orig = Color::from_hex(hex).expect("valid hex");
        let back = Color::from_oklch(orig.to_oklch());
        assert!(
            (i16::from(orig.r) - i16::from(back.r)).abs() <= 2
                && (i16::from(orig.g) - i16::from(back.g)).abs() <= 2
                && (i16::from(orig.b) - i16::from(back.b)).abs() <= 2,
            "roundtrip drifted for {hex}: orig={orig:?}, back={back:?}"
        );
    }
    assert_eq!(Color::from_hex("🦀ab"), None);
    assert_eq!(Color::from_hex("#🦀1234"), None);
}

#[test]
fn gamut_mapping_keeps_lightness_and_hue_fixed() {
    let out_of_gamut = Oklch::new(0.70, 0.45, 145.0);
    assert!(!out_of_gamut.in_srgb_gamut());
    let mapped = out_of_gamut.to_srgb_gamut();
    assert!(mapped.in_srgb_gamut());
    assert!((mapped.l - 0.70).abs() < 1e-4);
    assert!((mapped.h - 145.0).abs() < 1e-4);
    assert!(mapped.c > 0.0 && mapped.c < out_of_gamut.c);
}

#[test]
fn generated_themes_pass_wcag_contrast_across_24_hues_and_both_modes() {
    for step in 0..24 {
        let hue = (step as f32) * 15.0;
        let accent = Color::from_oklch(Oklch::new(0.62, 0.15, hue)).to_hex();
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let theme = Theme::generate(
                format!("Hue-{step}"),
                &accent,
                mode,
                CornerStyle::Soft,
                Density::Comfortable,
            );
            let violations = theme.check_contrast();
            assert!(
                violations.is_empty(),
                "contrast violations for hue={hue} ({accent}) mode={mode:?}: {violations:#?}"
            );
        }
    }
}

#[test]
fn motion_curves_never_overshoot() {
    for i in 0..=100 {
        let t = (i as f32) / 100.0;
        let enter = Motion::ease_enter(t);
        let exit = Motion::ease_exit(t);
        assert!(
            (0.0..=1.0).contains(&enter),
            "ease_enter({t}) overshot: {enter}"
        );
        assert!(
            (0.0..=1.0).contains(&exit),
            "ease_exit({t}) overshot: {exit}"
        );
    }
}
