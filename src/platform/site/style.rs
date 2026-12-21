use super::{Page, Theme};
use crate::ThemeMode;
use std::fmt::Write;

impl Page {
    /// Returns the shared theme tokens and layout rules for this page.
    #[must_use]
    pub fn stylesheet(&self) -> String {
        let mut css = String::new();
        if let Some(theme) = &self.theme {
            tokens(&mut css, theme);
        } else {
            tokens(&mut css, &Theme::default_light());
            css.push_str("@media (prefers-color-scheme: dark){");
            tokens(&mut css, &Theme::default_dark());
            css.push('}');
        }
        // HTML parsing turns CRLF into LF, which would break the policy's style hash.
        css.push_str(&include_str!("site.css").replace("\r\n", "\n"));
        css
    }
}

fn tokens(css: &mut String, t: &Theme) {
    let mode = match t.mode {
        ThemeMode::Dark => "dark",
        ThemeMode::Light => "light",
    };
    let _ = write!(css, ":root{{color-scheme:{mode};");
    let p = t.palette;
    for (name, color) in [
        ("bg", p.bg),
        ("panel", p.surface),
        ("inset", p.surface_sunken),
        ("text", p.text),
        ("muted", p.muted),
        ("edge", p.border),
        ("strong", p.field_border(false)),
        ("field-hover", p.field_border(true)),
        ("hover", p.hover),
        ("press", p.press),
        ("focus", p.focus),
        ("accent", p.accent),
        ("on-accent", p.accent_text),
    ] {
        let _ = write!(css, "--{name}:{}{:02x};", color.to_hex(), color.a);
    }
    let s = t.spacing;
    let ty = t.type_scale;
    for (name, px) in [
        ("xs", s.s1),
        ("sm", s.s2),
        ("gap", s.touch_gap),
        ("md", s.s3),
        ("lg", s.s4),
        ("xl", s.s6),
        ("xxl", s.s8),
        ("control", t.radii.control()),
        ("radius", t.radii.xl),
        ("touch", t.control_heights.touch),
        ("label", ty.label),
        ("copy", ty.copy_lg),
        ("heading", ty.heading),
        ("display", ty.display),
    ] {
        let _ = write!(css, "--{name}:{}rem;", px / 16.);
    }
    let speed = if t.motion.reduced {
        0.
    } else {
        t.motion.fast_ms
    };
    let _ = write!(
        css,
        "--stroke:{}px;--input-stroke:{}px;--ring:{}px;--offset:{}px;--speed:{speed}ms;}}",
        t.border_width(),
        t.input_border_width(),
        t.focus_width,
        t.focus_offset
    );
}
