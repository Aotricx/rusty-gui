# Themes and tokens

A theme is generated from one accent color. The generator works in OKLCH, a perceptual color space, so steps that look evenly spaced are evenly spaced, and a hue keeps its character from the darkest step to the lightest. Each semantic token is then adjusted until it meets its contrast target.

This page is styled by those tokens. Choose a preset and every swatch, value and corner below updates, along with the live demo.

## Presets

Eleven presets ship with the library. Each has a seed color and a default corner style. Both appearances are generated from the same seed.

```tokens
presets
```

```demo
route: themes
title: Theme controls
size: l
```

The gallery's Themes section goes further than the presets: it changes corners, density and motion, and builds a theme from any color you pick.

## Scales

Two twelve-step scales are generated for each appearance. The steps are starting points. Widgets read the semantic tokens in the next section, which stay correct when the preset, appearance or accent changes.

```tokens
scales
```

## Semantic colors

`ctx.theme.palette` holds the colors widgets actually use. Each has one job.

```tokens
palette
```

Reserve the `accent` fill for the single primary action in a view, the selected item and live status. Idle chrome, hover fills and borders stay neutral.

## Measured contrast

The library requires 4.5:1 for text, including captions and placeholders, and 3:1 for the boundaries and indicators that identify a control. These are the measured ratios for every preset, rounded down.

```tokens
contrast
```

Check a theme of your own the same way:

```rust
use rusty_gui::prelude::*;

let theme = Theme::generate(
    "Ember",
    "#ea580c",
    ThemeMode::Dark,
    CornerStyle::Soft,
    Density::Comfortable,
);
assert!(theme.check_contrast().is_empty());
assert!(theme.palette.text.contrast_ratio(theme.palette.bg) >= 4.5);
```

## Data colors

`data_color` returns eight categorical colors for charts. They are generated per theme and cycle when a chart has more series. Pair them with labels, patterns or position so a chart still reads without color.

```tokens
data
```

## Corners

Radii scale with the corner style: square, sharp, soft, round or circle. A nested shape uses the outer radius minus the inset between them, which keeps the two curves concentric. `CornerRadii::inner` computes it.

```tokens
radii
```

```rust
use rusty_gui::prelude::*;

let theme = Theme::default_dark();
let card = CornerRadii::all(theme.radii.lg);
let thumb = card.inner(theme.spacing.s2);
assert!(thumb.top_left < card.top_left);
```

## Spacing

Spacing follows a four-pixel rhythm with two optical half steps. Density changes the scale without changing touch behavior.

```tokens
spacing
```

## Type

Six sizes cover an interface. Content text never goes below 12 px.

```tokens
type
```

## Control heights

Desktop controls are 32 px by default and never smaller than 24 px. In compact mode every target is at least 44 px with 8 px between neighbors.

```tokens
heights
```

## Motion

Three durations and no overshoot. Transitions run only while something changes, and they collapse to an instant change when the reader asks for reduced motion. Keyboard navigation, the caret and selection never animate.

```tokens
motion
```

## Icons

The icon set is drawn with the canvas, at any size and in any color. These are recorded from that drawing routine.

```tokens
icons
```

```rust
use rusty_gui::prelude::*;

let add = IconButton::new(IconName::Plus, "Add project");
```

## Code colors

Syntax colors are derived from the theme and checked against the surface that code is drawn on. `CodeBlock` and `MarkdownView` use them, and so do the listings on this site.

```rust
/// Greets one person.
fn greet(name: &str, times: u32) -> String {
    let mut line = String::new();
    for _ in 0..times {
        line.push_str(&format!("Hello, {name}! "));
    }
    line // 12 px is the smallest content size
}
```

## Use a theme

Pass a theme to the window. Widgets read it through the context:

```rust,no_run
use rusty_gui::prelude::*;

fn main() -> Result<(), String> {
    let theme = ThemeSelection {
        preset_index: 4, // Ember
        mode: ThemeMode::Light,
        ..Default::default()
    }
    .build_theme();

    let survey = WindowRoot::new(Text::new("How was your day?"));
    run_window(WindowConfig::desktop("Survey", 960, 640, theme), survey)
}
```

`WindowRoot::set_theme` changes it while the window is open. `ThemeSelector` is a ready-made widget that lets people choose a preset, appearance, corner style, density and motion. The [design system](../UI-DESIGN.md) explains the rules behind these values.
