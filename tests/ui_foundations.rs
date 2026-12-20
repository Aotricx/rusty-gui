//! Stress each reusable ink across the complete set of ordinary surfaces.
use rusty_gui::*;

#[test]
fn every_builtin_ink_clears_its_threshold_in_every_state() {
    let mut low = [f32::MAX; 10];
    let mut failures = [0; 10];
    let mut count = 0;
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        for preset_index in 0..BUILTIN_PRESETS.len() {
            let theme = ThemeSelection {
                preset_index,
                mode,
                ..ThemeSelection::default()
            }
            .build_theme();
            let p = theme.palette;
            for bg in [
                p.bg,
                p.surface,
                p.surface_control,
                p.surface_sunken,
                p.surface_raised,
                p.surface_overlay,
                p.hover,
                p.press,
                p.selected,
                p.accent_soft,
            ] {
                for (i, ink) in [
                    p.text,
                    p.muted,
                    p.accent_ink,
                    p.success,
                    p.warning,
                    p.danger,
                    p.info,
                    p.focus,
                    p.field_border(false),
                    p.field_border(true),
                ]
                .into_iter()
                .enumerate()
                {
                    let ratio = ink.contrast_ratio(bg);
                    low[i] = low[i].min(ratio);
                    count += 1;
                    failures[i] += usize::from(ratio < if i < 7 { 4.5 } else { 3. });
                }
            }
            assert!(p.accent_text.contrast_ratio(p.accent) >= 4.5);
        }
    }
    println!("{count} pairs, minima {low:.3?}, failures {failures:?}");
    assert_eq!(failures, [0; 10]);
}

#[test]
fn dense_layout_keeps_reading_and_target_minima() {
    for density in [Density::Compact, Density::Comfortable] {
        let theme = ThemeSelection {
            density,
            ..ThemeSelection::default()
        }
        .build_theme();
        let s = theme.spacing;
        let t = theme.type_scale;
        assert!(t.meta >= 12. && t.label >= 12. && t.copy >= 14. && t.copy_lg >= 16.);
        assert!(s.s1 >= 4. && s.s2 >= 8. && s.s2 < s.s4 && s.s4 < s.s6);
        assert!(s.touch_gap >= 8. && theme.control_heights.touch >= 44.);
    }
}

#[test]
fn diagnostics_identify_state_and_ink() {
    let mut theme = Theme::default_light();
    theme.palette.info = theme.palette.selected;
    assert!(
        theme
            .check_contrast()
            .iter()
            .any(|v| v.pair == "info on selected" && v.required == 4.5)
    );
}
