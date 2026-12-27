//! Design system tokens, 12-step OKLCH theme generation, typography/spacing/radius scales,
//! motion curves (120-240ms, zero overshoot), and automated WCAG 2.2 contrast validation.

use crate::color::{Color, Oklch};

/// Color mode for a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    /// Dark appearance.
    Dark,
    /// Light appearance.
    Light,
}

impl ThemeMode {
    /// [`Self::Dark`] if `dark`, else [`Self::Light`], for [`Theme::generate`].
    #[must_use]
    pub const fn dark_if(dark: bool) -> Self {
        if dark { Self::Dark } else { Self::Light }
    }
}

/// Global corner style presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CornerStyle {
    /// Completely sharp corners (factor `0.0`).
    Square,
    /// Crisp, subtle rounding (factor `0.5`).
    Sharp,
    /// Default balanced rounding (factor `1.0`).
    Soft,
    /// Generous pill-leaning rounding (factor `1.5`).
    Round,
    /// Full semicircular ends on controls, generous rounding on panels.
    Circle,
}

impl CornerStyle {
    /// Multiplier applied to the base `soft` radius scale.
    #[must_use]
    pub const fn factor(self) -> f32 {
        match self {
            Self::Square => 0.0,
            Self::Sharp => 0.5,
            Self::Soft => 1.0,
            Self::Round | Self::Circle => 1.5,
        }
    }
}

/// UI density presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Density {
    /// Default spacious density.
    Comfortable,
    /// Tighter spacing for high-density workspaces.
    Compact,
}

/// A 12-step perceptual color scale (indices `0..12` represent steps `1..=12`).
///
/// Step roles follow the standard 12-step UI convention:
/// - 1: App background
/// - 2: Subtle background
/// - 3: Component surface
/// - 4: Hovered component
/// - 5: Pressed / selected component
/// - 6: Quiet border / hairline
/// - 7: Standard border
/// - 8: Strong / hovered border
/// - 9: Solid fill / focus ring
/// - 10: Solid hover fill
/// - 11: Quiet / muted text (>= 4.5:1)
/// - 12: Primary text (>= 7:1)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scale(pub [Color; 12]);

impl Scale {
    /// Returns step `1..=12` (clamped).
    #[must_use]
    pub fn step(&self, step: usize) -> Color {
        self.0[step.clamp(1, 12) - 1]
    }
}

/// Generates a 12-step OKLCH scale for a given hue, chroma, mode, and contrast factor.
#[must_use]
pub fn generate_scale(hue: f32, chroma: f32, mode: ThemeMode, contrast: f32) -> Scale {
    // Perceptual lightness tables tuned for calm, legible surfaces and crisp hierarchy.
    const L_DARK: [f32; 12] = [
        0.165, 0.195, 0.235, 0.268, 0.302, 0.345, 0.405, 0.490, 0.620, 0.665, 0.780, 0.945,
    ];
    const L_LIGHT: [f32; 12] = [
        0.992, 0.976, 0.950, 0.924, 0.896, 0.864, 0.818, 0.745, 0.545, 0.500, 0.475, 0.255,
    ];
    // Chroma eases gently toward the lightest/darkest ends so backgrounds stay calm.
    const C_MULT: [f32; 12] = [
        0.16, 0.24, 0.38, 0.50, 0.62, 0.70, 0.80, 0.90, 1.00, 1.00, 0.92, 0.55,
    ];

    let base_l = match mode {
        ThemeMode::Dark => L_DARK,
        ThemeMode::Light => L_LIGHT,
    };
    let k = contrast.clamp(0.85, 1.25);
    let mut colors = [Color::BLACK; 12];

    for i in 0..12 {
        let mut l = if i >= 5 {
            let delta = base_l[i] - base_l[0];
            (base_l[0] + delta * k).clamp(0.05, 0.995)
        } else {
            base_l[i]
        };

        // Yellow / amber solids (70..=115 deg) keep a lighter step 9 so they read golden, not brown.
        if i == 8 && (70.0..=115.0).contains(&hue.rem_euclid(360.0)) && chroma > 0.05 {
            l = 0.80;
        }
        let c = chroma * C_MULT[i];
        colors[i] = Color::from_oklch(Oklch::new(l, c, hue));
    }

    // Guarantee WCAG AA (4.5:1) for step 11 and AAA (7.0:1) for step 12 against surfaces 1..=5.
    let surfaces = [colors[0], colors[1], colors[2], colors[3], colors[4]];
    colors[10] = nudge_for_contrast(hue, chroma * C_MULT[10], base_l[10], mode, &surfaces, 4.6);
    colors[11] = nudge_for_contrast(hue, chroma * C_MULT[11], base_l[11], mode, &surfaces, 7.2);

    Scale(colors)
}

fn nudge_for_contrast(
    hue: f32,
    chroma: f32,
    start_l: f32,
    mode: ThemeMode,
    surfaces: &[Color],
    min_ratio: f32,
) -> Color {
    let mut l = start_l;
    let step = match mode {
        ThemeMode::Dark => 0.015,
        ThemeMode::Light => -0.015,
    };
    let mut color = Color::from_oklch(Oklch::new(l, chroma, hue));
    for _ in 0..45 {
        if surfaces
            .iter()
            .all(|&bg| color.contrast_ratio(bg) >= min_ratio)
        {
            return color;
        }
        l = (l + step).clamp(0.0, 1.0);
        color = Color::from_oklch(Oklch::new(l, chroma, hue));
    }
    color
}

/// Picks the best contrasting ink (`white` or near-black) on a solid fill, nudging the fill if needed.
fn solid_and_text(solid: Color, hue: f32, chroma: f32) -> (Color, Color) {
    let light_ink = Color::rgb(250, 251, 253);
    let dark_ink = Color::rgb(16, 18, 22);
    let best_ink = |bg: Color| {
        if bg.contrast_ratio(light_ink) >= bg.contrast_ratio(dark_ink) {
            light_ink
        } else {
            dark_ink
        }
    };
    let mut bg = solid;
    let mut ink = best_ink(bg);
    if bg.contrast_ratio(ink) >= 4.5 {
        return (bg, ink);
    }
    let oklch = bg.to_oklch();
    let dir = if ink == light_ink { -0.02 } else { 0.02 };
    let mut l = oklch.l;
    for _ in 0..25 {
        l = (l + dir).clamp(0.05, 0.95);
        bg = Color::from_oklch(Oklch::new(l, chroma, hue));
        ink = best_ink(bg);
        if bg.contrast_ratio(ink) >= 4.5 {
            break;
        }
    }
    (bg, ink)
}

/// Semantic color tokens for a theme variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// Application canvas background (elevation 0).
    pub bg: Color,
    /// Primary card / panel surface (elevation 1-2).
    pub surface: Color,
    /// Sunken well surface (tracks, inputs, footers).
    pub surface_sunken: Color,
    /// Raised emphasis surface (dark mode hover/cards).
    pub surface_raised: Color,
    /// Control surface sitting inside a track (selected segment, secondary button).
    pub surface_control: Color,
    /// Floating overlay surface (popovers, menus, dialogs).
    pub surface_overlay: Color,
    /// Primary body text.
    pub text: Color,
    /// Secondary / quiet text (captions, placeholders, metadata).
    pub muted: Color,
    /// Standard outer border.
    pub border: Color,
    /// Stronger hover / active border.
    pub border_strong: Color,
    /// Neutral boundary for fields that need a visible edge on every surface.
    pub field_edge: Color,
    /// Subtle inner divider / hairline.
    pub border_subtle: Color,
    /// Neutral hover fill.
    pub hover: Color,
    /// Neutral press fill.
    pub press: Color,
    /// Selected surface tint (accent-soft).
    pub selected: Color,
    /// Primary accent fill (reserved for primary action, selection, focus, live state).
    pub accent: Color,
    /// Text drawn on top of `accent`.
    pub accent_text: Color,
    /// Accent ink drawn directly on ordinary surfaces (>= 4.5:1).
    pub accent_ink: Color,
    /// Soft accent wash surface.
    pub accent_soft: Color,
    /// Keyboard focus ring color (>= 3:1 on bg and surface).
    pub focus: Color,
    /// Modal backdrop scrim.
    pub scrim: Color,
    /// Semantic success indicator.
    pub success: Color,
    /// Semantic warning indicator.
    pub warning: Color,
    /// Semantic danger / destructive indicator.
    pub danger: Color,
    /// Semantic informational indicator.
    pub info: Color,
    /// Full 12-step neutral scale.
    pub neutral_scale: Scale,
    /// Full 12-step accent scale.
    pub accent_scale: Scale,
}

impl Palette {
    /// High-contrast input outline. Structural frames use [Self::control_border].
    #[must_use]
    pub const fn field_border(&self, hovered: bool) -> Color {
        if hovered { self.muted } else { self.field_edge }
    }

    /// Outline for an enabled, neutral control. Hover changes only its color.
    #[must_use]
    pub const fn control_border(&self, hovered: bool) -> Color {
        if hovered {
            self.border_strong
        } else {
            self.border
        }
    }
}

/// Radius scale tokens in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radii {
    /// Extra-small radius (default `4.0`).
    pub xs: f32,
    /// Small radius (default `6.0`).
    pub sm: f32,
    /// Standard control radius (default `8.0`).
    pub md: f32,
    /// Popover / menu / tile radius (default `12.0`).
    pub lg: f32,
    /// Card radius (default `16.0`).
    pub xl: f32,
    /// Dialog / sheet radius (default `20.0`).
    pub xxl: f32,
    /// Full pill radius (`999.0`).
    pub pill: f32,
    /// Whether individual controls use the full pill radius.
    pub circle: bool,
}

impl Radii {
    /// Radius for single-line controls, clamped to the control size by the painter.
    #[must_use]
    pub fn control(self) -> f32 {
        if self.circle { self.pill } else { self.md }
    }

    /// Computes the radius scale for a given global corner factor (`0.0..=2.0`).
    #[must_use]
    pub fn from_factor(factor: f32) -> Self {
        let f = factor.clamp(0.0, 2.0);
        Self {
            xs: 4.0 * f,
            sm: 6.0 * f,
            md: 8.0 * f,
            lg: 12.0 * f,
            xl: 16.0 * f,
            xxl: 20.0 * f,
            pill: 999.0,
            circle: false,
        }
    }
}

/// Spacing scale tokens in logical pixels (4px base rhythm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    /// 2px hairline gap.
    pub s0_5: f32,
    /// 4px tight gap.
    pub s1: f32,
    /// 6px inner control gap.
    pub s1_5: f32,
    /// 8px default sibling gap.
    pub s2: f32,
    /// 12px control horizontal padding / compact card padding.
    pub s3: f32,
    /// 16px section gap / default card padding.
    pub s4: f32,
    /// 20px comfortable card padding.
    pub s5: f32,
    /// 24px major section spacing.
    pub s6: f32,
    /// 32px page gutter.
    pub s8: f32,
    /// Minimum separation between adjacent interactive touch/compact targets (`8.0px`).
    pub touch_gap: f32,
}

impl Spacing {
    /// Computes spacing tokens for a density mode.
    #[must_use]
    pub const fn for_density(density: Density) -> Self {
        match density {
            Density::Comfortable => Self {
                s0_5: 2.0,
                s1: 4.0,
                s1_5: 6.0,
                s2: 8.0,
                s3: 12.0,
                s4: 16.0,
                s5: 20.0,
                s6: 24.0,
                s8: 32.0,
                touch_gap: 8.0,
            },
            Density::Compact => Self {
                s0_5: 2.0,
                s1: 4.0,
                s1_5: 6.0,
                s2: 8.0,
                s3: 10.0,
                s4: 12.0,
                s5: 16.0,
                s6: 20.0,
                s8: 24.0,
                touch_gap: 8.0,
            },
        }
    }
}

/// Typography roles named by job (content text never drops below 12px).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeScale {
    /// Metadata, timestamps, counts (`12px`).
    pub meta: f32,
    /// Single-line UI labels (`12px`).
    pub label: f32,
    /// Body / input copy (`14px`).
    pub copy: f32,
    /// Large body copy (`16px`).
    pub copy_lg: f32,
    /// Section headings (`20px`).
    pub heading: f32,
    /// Page display titles (`26px`).
    pub display: f32,
}

impl Default for TypeScale {
    fn default() -> Self {
        Self {
            meta: 12.0,
            label: 12.0,
            copy: 14.0,
            copy_lg: 16.0,
            heading: 20.0,
            display: 26.0,
        }
    }
}

/// Standard interactive control heights in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlHeights {
    /// Extra-small icon/inline control (`24px`).
    pub xs: f32,
    /// Small control (`28px`).
    pub sm: f32,
    /// Standard desktop control (`32px`).
    pub md: f32,
    /// Large control (`36px`).
    pub lg: f32,
    /// Minimum touch / compact hit target (`44px`).
    pub touch: f32,
}

impl Default for ControlHeights {
    fn default() -> Self {
        Self {
            xs: 24.0,
            sm: 28.0,
            md: 32.0,
            lg: 36.0,
            touch: 44.0,
        }
    }
}

/// Motion timing constants (calm 120-240ms range, zero bounce/overshoot).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    /// Hover and color feedback (`120ms`).
    pub fast_ms: f32,
    /// Standard state transition (`180ms`).
    pub normal_ms: f32,
    /// Overlays, fills, and numeric tweens (`240ms`).
    pub slow_ms: f32,
    /// Whether reduced motion is active (transitions collapse to instant).
    pub reduced: bool,
    /// Enables additional pointer and entrance transitions.
    pub lively: bool,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            fast_ms: 120.0,
            normal_ms: 180.0,
            slow_ms: 240.0,
            reduced: false,
            lively: false,
        }
    }
}

impl Motion {
    /// Reduced motion always takes precedence over enhanced transitions.
    #[must_use]
    pub fn is_lively(self) -> bool {
        self.lively && !self.reduced
    }

    /// Critically damped ease-out curve with zero overshoot (y strictly within `0..=1`).
    #[must_use]
    pub fn ease_enter(t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        1.0 - inv * inv * inv
    }

    /// Gentle accelerate curve for exiting elements (y strictly within `0..=1`).
    #[must_use]
    pub fn ease_exit(t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        t * t
    }
}

/// A contrast violation detected by `Theme::check_contrast`.
#[derive(Debug, Clone, PartialEq)]
pub struct ContrastViolation {
    /// Human-readable token pair description.
    pub pair: &'static str,
    /// Measured WCAG contrast ratio.
    pub actual: f32,
    /// Required minimum ratio (`4.5` or `3.0`).
    pub required: f32,
}

/// Complete theme data driving every widget's visual presentation.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    /// Theme name.
    pub name: String,
    /// Light or dark color mode.
    pub mode: ThemeMode,
    /// Resolved semantic color palette.
    pub palette: Palette,
    /// Corner radius scale.
    pub radii: Radii,
    /// Spacing rhythm scale.
    pub spacing: Spacing,
    /// Typography sizes.
    pub type_scale: TypeScale,
    /// Standard control heights.
    pub control_heights: ControlHeights,
    /// Motion timing and reduced-motion flag.
    pub motion: Motion,
    /// Focus ring stroke width (`2.0`).
    pub focus_width: f32,
    /// Focus ring outward offset (`2.0`).
    pub focus_offset: f32,
}

impl Theme {
    /// Standard inner stroke for framed controls and surfaces, 1 logical px by default.
    #[must_use]
    pub fn border_width(&self) -> f32 {
        self.focus_width * 0.5
    }

    /// Active editing or validation stroke, 1.5 logical px by default.
    #[must_use]
    pub fn input_border_width(&self) -> f32 {
        self.focus_width * 0.75
    }

    /// The same theme with text `factor` times as large, for a person who set a text size in the
    /// system. Controls grow with their text where it needs the room. No text gets smaller than
    /// 12px.
    #[must_use]
    pub fn with_text_scale(mut self, factor: f32) -> Self {
        if !factor.is_finite() || factor <= 0. {
            return self;
        }
        let t = &mut self.type_scale;
        for size in [
            &mut t.meta,
            &mut t.label,
            &mut t.copy,
            &mut t.copy_lg,
            &mut t.heading,
            &mut t.display,
        ] {
            *size = (*size * factor * 2.).round() * 0.5;
            *size = size.max(12.);
        }
        let room = 1. + (factor - 1.).max(0.) * 0.75;
        let h = &mut self.control_heights;
        for height in [&mut h.xs, &mut h.sm, &mut h.md, &mut h.lg, &mut h.touch] {
            *height = (*height * room).round();
        }
        self
    }

    /// The same theme for a person who asked the system for more contrast: words in black or
    /// white, quiet words and coloured ones easy to read, a line around everything that has an
    /// edge, and a wider ring around what has the keyboard.
    #[must_use]
    pub fn with_more_contrast(mut self) -> Self {
        const WORDS: f32 = 7.;
        const LINES: f32 = 3.;
        let p = &mut self.palette;
        let ink = match self.mode {
            ThemeMode::Dark => Color::WHITE,
            ThemeMode::Light => Color::BLACK,
        };
        let grounds = [
            p.bg.with_alpha(1.),
            p.surface.with_alpha(1.),
            p.surface_sunken,
            p.surface_raised,
            p.surface_control,
            p.surface_overlay,
        ];
        let clear = |color: Color, least: f32| {
            (0..=20)
                .map(|step| color.mix(ink, step as f32 / 20.))
                .find(|c| grounds.iter().all(|g| c.contrast_ratio(*g) >= least))
                .unwrap_or(ink)
        };
        p.text = ink;
        p.muted = clear(p.muted, WORDS);
        for word in [
            &mut p.accent_ink,
            &mut p.success,
            &mut p.warning,
            &mut p.danger,
            &mut p.info,
        ] {
            *word = clear(*word, WORDS);
        }
        for line in [
            &mut p.border,
            &mut p.border_subtle,
            &mut p.border_strong,
            &mut p.field_edge,
            &mut p.focus,
        ] {
            *line = clear(line.with_alpha(1.), LINES);
        }
        self.focus_width = self.focus_width.max(3.);
        self
    }

    /// How much larger controls are for larger text, 1 without.
    pub(crate) fn growth(&self) -> f32 {
        (self.control_heights.xs / ControlHeights::default().xs).max(1.)
    }

    /// Generates a complete contrast-verified theme from a single accent hex color.
    #[must_use]
    pub fn generate(
        name: impl Into<String>,
        accent_hex: &str,
        mode: ThemeMode,
        corners: CornerStyle,
        density: Density,
    ) -> Self {
        let seed = Color::from_hex(accent_hex)
            .unwrap_or(Color::rgb(43, 179, 168))
            .to_oklch();
        let accent_hue = seed.h;
        let accent_chroma = seed.c.clamp(0.08, 0.22);

        let accent_scale = generate_scale(accent_hue, accent_chroma, mode, 1.0);
        // Keep the light canvas and its recessed surfaces stable across accent changes.
        let neutral_chroma = match mode {
            ThemeMode::Dark => 0.010,
            ThemeMode::Light => 0.,
        };
        let neutral_scale = generate_scale(accent_hue, neutral_chroma, mode, 1.0);

        let (bg, surface, surface_sunken, surface_raised, surface_control, surface_overlay) =
            match mode {
                ThemeMode::Dark => (
                    neutral_scale.step(1),
                    neutral_scale.step(3),
                    neutral_scale.step(2),
                    neutral_scale.step(4),
                    neutral_scale.step(4),
                    neutral_scale.step(3),
                ),
                ThemeMode::Light => {
                    let paper = Color::WHITE;
                    let inset = neutral_scale.step(2);
                    (paper, paper, inset, inset, paper, paper)
                }
            };

        let (hover, press) = match mode {
            ThemeMode::Dark => (neutral_scale.step(4), neutral_scale.step(5)),
            ThemeMode::Light => (neutral_scale.step(3), neutral_scale.step(4)),
        };

        let (accent, accent_text) = solid_and_text(accent_scale.step(9), accent_hue, accent_chroma);
        let accent_soft = accent_scale.step(3);
        let selected = accent_scale.step(4);
        // Resolve contrast once per theme, including tinted and interactive backgrounds.
        let surfaces = [
            bg,
            surface,
            surface_control,
            surface_sunken,
            surface_raised,
            surface_overlay,
            hover,
            press,
            selected,
            accent_soft,
        ];
        let field_edge = nudge_for_contrast(
            accent_hue,
            neutral_chroma * 0.9,
            neutral_scale.step(8).to_oklch().l,
            mode,
            &surfaces,
            3.05,
        );
        let accent_ink = nudge_for_contrast(
            accent_hue,
            accent_chroma * 0.9,
            accent_scale.step(11).to_oklch().l,
            mode,
            &surfaces,
            4.6,
        );
        let focus = if surfaces.iter().all(|&bg| accent.contrast_ratio(bg) >= 3.1) {
            accent
        } else {
            accent_ink
        };

        let status = |hue: f32| {
            let start_l = match mode {
                ThemeMode::Dark => 0.72,
                ThemeMode::Light => 0.50,
            };
            nudge_for_contrast(hue, 0.14, start_l, mode, &surfaces, 4.6)
        };

        let palette = Palette {
            bg,
            surface,
            surface_sunken,
            surface_raised,
            surface_control,
            surface_overlay,
            text: neutral_scale.step(12),
            muted: neutral_scale.step(11),
            field_edge,
            border: neutral_scale.step(7),
            border_strong: neutral_scale.step(8),
            border_subtle: neutral_scale.step(6),
            hover,
            press,
            selected,
            accent,
            accent_text,
            accent_ink,
            accent_soft,
            focus,
            scrim: match mode {
                ThemeMode::Dark => Color::rgba(0, 0, 0, 150),
                ThemeMode::Light => Color::rgba(15, 20, 28, 96),
            },
            success: status(150.0),
            warning: status(75.0),
            danger: status(25.0),
            info: status(245.0),
            neutral_scale,
            accent_scale,
        };

        Self {
            name: name.into(),
            mode,
            palette,
            radii: Radii {
                circle: corners == CornerStyle::Circle,
                ..Radii::from_factor(corners.factor())
            },
            spacing: Spacing::for_density(density),
            type_scale: TypeScale::default(),
            control_heights: ControlHeights::default(),
            motion: Motion::default(),
            focus_width: 2.0,
            focus_offset: 2.0,
        }
    }

    /// Default calm dark theme (Lagoon teal accent on cool slate neutrals).
    #[must_use]
    pub fn default_dark() -> Self {
        Self::generate(
            "Lagoon Dark",
            "#2bb3a8",
            ThemeMode::Dark,
            CornerStyle::Soft,
            Density::Comfortable,
        )
    }

    /// [`Self::default_dark`] if `dark`, else [`Self::default_light`], for a switch between them.
    ///
    /// ```
    /// use rusty_gui::Theme;
    /// assert!(Theme::dark_if(true).is_dark());
    /// assert_eq!(Theme::dark_if(false), Theme::default_light());
    /// ```
    #[must_use]
    pub fn dark_if(dark: bool) -> Self {
        if dark {
            Self::default_dark()
        } else {
            Self::default_light()
        }
    }

    /// Whether this is a dark theme.
    #[must_use]
    pub fn is_dark(&self) -> bool {
        self.mode == ThemeMode::Dark
    }

    /// Default calm light theme (Lagoon teal accent on crisp cool neutrals).
    #[must_use]
    pub fn default_light() -> Self {
        Self::generate(
            "Lagoon Light",
            "#2bb3a8",
            ThemeMode::Light,
            CornerStyle::Soft,
            Density::Comfortable,
        )
    }

    /// Audits every semantic token pair against WCAG 2.2 AA contrast thresholds.
    #[must_use]
    pub fn check_contrast(&self) -> Vec<ContrastViolation> {
        let p = &self.palette;
        let mut violations = Vec::new();
        let mut check = |pair, fg: Color, bg: Color, required| {
            let actual = fg.contrast_ratio(bg);
            if actual < required {
                violations.push(ContrastViolation {
                    pair,
                    actual,
                    required,
                });
            }
        };
        // Preserve precise diagnostics without allocating strings on successful checks.
        macro_rules! check_surface {
            ($bg:ident, $($ink:ident = $threshold:literal),+) => {
                $(check(concat!(stringify!($ink), " on ", stringify!($bg)), p.$ink, p.$bg, $threshold);)+
            };
        }
        macro_rules! audit {
            ($($surface:ident),+) => {
                $(check_surface!($surface, text=4.5, muted=4.5, accent_ink=4.5,
                    success=4.5, warning=4.5, danger=4.5, info=4.5, focus=3.0, field_edge=3.0);)+
            };
        }
        audit!(
            bg,
            surface,
            surface_sunken,
            surface_raised,
            surface_control,
            surface_overlay,
            hover,
            press,
            selected,
            accent_soft
        );
        check("accent_text on accent", p.accent_text, p.accent, 4.5);
        violations
    }
}
