//! Built-in OKLCH theme seeds, appearance preferences and categorical data colors.

use crate::{Color, CornerStyle, Density, Oklch, Theme, ThemeMode};

/// A named seed for the theme generator, independent of light or dark mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemePreset {
    /// Stable machine-readable identifier.
    pub id: &'static str,
    /// Short display name.
    pub name: &'static str,
    /// Description of the color family.
    pub description: &'static str,
    /// sRGB seed used to derive the OKLCH scales.
    pub accent_hex: &'static str,
    /// Corner style applied when choosing this preset.
    pub default_corners: CornerStyle,
}

/// Built-in appearances in selector order. Lagoon is the default and fallback.
pub const BUILTIN_PRESETS: &[ThemePreset] = &[
    ThemePreset {
        id: "lagoon",
        name: "Lagoon",
        description: "Calm teal on cool slate",
        accent_hex: "#2bb3a8",
        default_corners: CornerStyle::Soft,
    },
    ThemePreset {
        id: "graphite",
        name: "Graphite",
        description: "Monochrome studio slate",
        accent_hex: "#64748b",
        default_corners: CornerStyle::Sharp,
    },
    ThemePreset {
        id: "ocean",
        name: "Ocean",
        description: "Crisp cobalt blue",
        accent_hex: "#3b82f6",
        default_corners: CornerStyle::Soft,
    },
    ThemePreset {
        id: "iris",
        name: "Iris",
        description: "Deep violet accent",
        accent_hex: "#8b5cf6",
        default_corners: CornerStyle::Round,
    },
    ThemePreset {
        id: "ember",
        name: "Ember",
        description: "Warm burnt orange",
        accent_hex: "#ea580c",
        default_corners: CornerStyle::Soft,
    },
    ThemePreset {
        id: "forest",
        name: "Forest",
        description: "Calm pine green",
        accent_hex: "#16a34a",
        default_corners: CornerStyle::Soft,
    },
    ThemePreset {
        id: "moss",
        name: "Moss",
        description: "Earthy olive green",
        accent_hex: "#65a30d",
        default_corners: CornerStyle::Soft,
    },
    ThemePreset {
        id: "honey",
        name: "Honey",
        description: "Golden amber",
        accent_hex: "#eab308",
        default_corners: CornerStyle::Soft,
    },
    ThemePreset {
        id: "rose",
        name: "Rose",
        description: "Refined crimson rose",
        accent_hex: "#e11d48",
        default_corners: CornerStyle::Round,
    },
    ThemePreset {
        id: "sakura",
        name: "Sakura",
        description: "Soft blossom magenta",
        accent_hex: "#ec4899",
        default_corners: CornerStyle::Round,
    },
    ThemePreset {
        id: "slate",
        name: "Slate",
        description: "Clean sky cyan",
        accent_hex: "#0ea5e9",
        default_corners: CornerStyle::Sharp,
    },
];

/// Appearance preferences that can be saved separately from the generated theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeSelection {
    /// Index in [`BUILTIN_PRESETS`]. Unknown indices resolve to Lagoon.
    pub preset_index: usize,
    /// Optional RGB or RRGGBB seed, with or without a leading hash.
    pub custom_accent: Option<String>,
    /// Light or dark appearance.
    pub mode: ThemeMode,
    /// Global corner treatment.
    pub corners: CornerStyle,
    /// Global spacing density, independent of touch target sizing.
    pub density: Density,
    /// Whether animations should land immediately.
    pub reduced_motion: bool,
    /// Opt into additional pointer and entrance transitions.
    pub lively_motion: bool,
}

impl Default for ThemeSelection {
    fn default() -> Self {
        Self {
            preset_index: 0,
            custom_accent: None,
            mode: ThemeMode::Dark,
            corners: BUILTIN_PRESETS[0].default_corners,
            density: Density::Comfortable,
            reduced_motion: false,
            lively_motion: false,
        }
    }
}

pub(crate) fn valid_accent(seed: &str) -> bool {
    let digits = seed.strip_prefix('#').unwrap_or(seed);
    matches!(digits.len(), 3 | 6) && digits.bytes().all(|b| b.is_ascii_hexdigit())
}

impl ThemeSelection {
    /// Generates all tokens, falling back to the preset seed for invalid overrides.
    #[must_use]
    pub fn build_theme(&self) -> Theme {
        let preset = BUILTIN_PRESETS
            .get(self.preset_index)
            .unwrap_or(&BUILTIN_PRESETS[0]);
        let seed = self
            .custom_accent
            .as_deref()
            .filter(|s| valid_accent(s))
            .unwrap_or(preset.accent_hex);
        let mut theme = Theme::generate(
            format!("{} {:?}", preset.name, self.mode),
            seed,
            self.mode,
            self.corners,
            self.density,
        );
        theme.motion.reduced = self.reduced_motion;
        theme.motion.lively = self.lively_motion;
        theme
    }
}

/// Number of distinct series before categorical colors repeat.
pub const DATA_PALETTE_LEN: usize = 8;

/// Returns blue, orange, aqua, yellow, magenta, green, violet or red in cyclic order.
///
/// The mapped sRGB color has at least 3:1 contrast on the theme surface.
#[must_use]
pub fn data_color(theme: &Theme, index: usize) -> Color {
    const HUES: [f32; DATA_PALETTE_LEN] = [255., 55., 190., 98., 335., 145., 295., 22.];
    let hue = HUES[index % DATA_PALETTE_LEN];
    let surface = theme.palette.surface;
    // Preserve hue and chroma as far as the gamut permits. Compare *after*
    // quantization and move toward the higher contrast endpoint on custom surfaces.
    let lightness = match theme.mode {
        ThemeMode::Dark => 0.76,
        ThemeMode::Light => 0.62,
    };
    let mut color = Color::from_oklch(Oklch::new(lightness, 0.17, hue));
    if color.contrast_ratio(surface) >= 3. {
        return color;
    }
    let endpoint = if Color::WHITE.contrast_ratio(surface) > Color::BLACK.contrast_ratio(surface) {
        1.
    } else {
        0.
    };
    for i in 1..=20 {
        let l = lightness + (endpoint - lightness) * (i as f32 / 20.);
        color = Color::from_oklch(Oklch::new(l, 0.17, hue));
        if color.contrast_ratio(surface) >= 3. {
            break;
        }
    }
    color
}
