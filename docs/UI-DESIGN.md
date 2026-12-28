# UI design system

A screen should make its primary task, current state and next action clear. Start with the [research and measurements](UI-RESEARCH.md) for the reasoning behind these rules. The [design examples](UI-DESIGN-EXAMPLES.md) show how alignment, hierarchy and fewer outlines improve a real interface. Use the [UI checklist](UI-CHECKLIST.md) to verify a change.

## Color and contrast

Choose semantic tokens from `ctx.theme.palette`. The [theme generator](../src/theme.rs) builds a neutral and an accent scale in OKLCH for each mode. Gamut mapping preserves lightness and hue near the sRGB boundary. The scale steps are starting points. Use the resolved tokens in widgets so contrast adjustments survive changes of preset, mode and accent.

| Steps | Purpose |
| --- | --- |
| 1–5 | Canvas, wells, surfaces and interaction states |
| 6–8 | Divider, structural outline and stronger outline |
| 9–10 | Solid accent and hover fill candidates |
| 11–12 | Muted and primary text |

Reserve one prominent `accent` fill for the main action in a view. Use `accent_text` on that fill, `accent_ink` for colored text on ordinary surfaces and `focus` for keyboard focus. Small active or live indicators can use the accent when their contrast is sufficient. Keep idle chrome neutral. Pair status color with a word, icon or shape.

The project requires **4.5:1 for text** including metadata, placeholders and status labels, and **3:1 for necessary non-text cues** against adjacent colors. Check the composited result in each state without rounding up. A line that identifies an empty input carries information. A rule between two already distinct sections can be quieter. See the W3C guidance on [text](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html), [non-text contrast](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html) and [use of color](https://www.w3.org/WAI/WCAG22/Understanding/use-of-color.html).

## Surfaces and borders

Light mode has two resting neutral fills. The canvas, cards, controls and overlays share white. Wells and quiet inset surfaces share pale gray. In dark mode, subtle steps and crisp edges help distinguish levels. Keep semantic roles separate even where their fills coincide.

| Role | Tokens and use |
| --- | --- |
| Canvas and panels | `bg` for the page and `surface` for a card or panel |
| Inset and raised content | `surface_sunken` for tracks and wells, `surface_raised` for raised details, `surface_control` for controls |
| Temporary layers | `surface_overlay` for menus and dialogs, with `scrim` behind a modal |
| Interaction | `hover`, `press` and `selected` give feedback without changing geometry |

Start with space between groups. Add an enclosing frame once. Use an inner divider where it helps the eye follow rows or columns.

| Edge | Color | Geometry |
| --- | --- | --- |
| Divider or secondary detail | `border_subtle` | `theme.border_width()`, normally 1 logical pixel |
| Structural frame or outlined action | `border` or `control_border(hovered)` | Same width on hover. Ghost actions can remain open at rest. |
| Essential field boundary | `field_border(hovered)` | Same 1px stroke. The idle edge uses `field_edge` and hover uses `muted`. |
| Editing or validation | `focus` or `danger` | `theme.input_border_width()`, normally 1.5px, inside the field |
| Keyboard focus | `focus` | External ring using `focus_width` and `focus_offset`, both normally 2px |

## Spacing and geometry

Use logical pixels. The comfortable spacing scale follows a four-unit rhythm with optical half steps. Density adjusts the layout independently of touch mode.

| `theme.spacing` | `s0_5` | `s1` | `s1_5` | `s2` | `s3` | `s4` | `s5` | `s6` | `s8` | `touch_gap` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Comfortable | 2 | 4 | 6 | 8 | 12 | 16 | 20 | 24 | 32 | 8 |
| Compact | 2 | 4 | 6 | 8 | 10 | 12 | 16 | 20 | 24 | 8 |

Keep a label closer to its value than to the next group. Start with `s1` between related lines, `s1_5` to `s2` between an icon and text, `s2` to `s3` between actions, `s3` to `s5` inside panels and `s4` to `s6` between sections. Shrink the outer gutter first on small screens.

Use `ctx.control_height()` for the current input mode. Desktop heights are 24, 28, 32 and 36, with 32 as the default. When `ctx.compact` is true, maintain **44 × 44** minimum targets with **8** units of separation using `spacing.touch_gap`. These product defaults exceed the [WCAG 2.2 minimum target size](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html) for ordinary web controls.

1. Compute the available content width after padding, fixed end actions, indentation and one gap between each pair of visible siblings. A lone item has zero sibling gaps.
2. Measure text inside that width. Reuse the same widths, row heights and gaps for wrapping, layout, paint, scrolling, keyboard reveal and hit testing. Use `Rect::contains_half_open` at shared boundaries. A click in a gap should miss both controls.
3. Keep related commands together when wrapping. Reserve space for sort indicators, dismiss buttons and counts. Align table headers with their cells and draw one continuous divider below the last header line. A tab underline includes its close control. Fade only an edge with more tabs beyond it.
4. Let a long attachment become a bounded preview with a count or pill. Preserve the full name in semantics and make the full item reachable. Limit tree indentation before it obscures a name or status marker.

Use `theme.radii` for corners. The Soft scale runs from `xs` through `xxl` at 4, 6, 8, 12, 16 and 20. For single-line controls, `radii.control()` honors `CornerStyle::Circle` with semicircular ends. Derive an inset shape with `parent_radii.inner(inset)` so both arcs share a center. Check the hover fill and focus ring against the same outline.

## Typography

| `theme.type_scale` | Default | Typical weight | Use |
| --- | ---: | --- | --- |
| `meta` | 12px | Regular | Times, counts, secondary metadata |
| `label` | 12px | Medium | Field labels, compact control names |
| `copy` | 14px | Regular | Values, product copy, placeholders, rows |
| `copy_lg` | 16px | Regular | Reading passages and larger inputs |
| `heading` | 20px | SemiBold | Section and card headings |
| `display` | 26px | SemiBold | Page titles |

Measure the actual size and weight with `font::measure_text`. Center short labels in their targets using the measured line box. Use `font::line_height` to plan multiline content and leave room between paragraphs. Keep the minimum at 12px in both densities. Reflow descriptions, reasoning and mail bodies. For a constrained single-line label, truncate at a grapheme boundary with a visible ellipsis and expose the original text to assistive technology.

## Focus and overlays

Show press feedback immediately on `PointerDown`. Use `Canvas::draw_focus_ring` when `ctx.is_focus_visible(self.id())` is true. A pointer-focused editor keeps its active border and caret. Non-text pointer clicks leave the keyboard ring hidden. Screen readers take the control under the last ring of a frame for the one with the keyboard, so never draw a ring as an ornament, and call `Canvas::mark_focus` when focus shows in another way, as for the marked row of an open list. A list that lays out only the rows in view says which row of how many each is with `Semantics::with_place`, and a tree adds `with_level`. Reveal focused controls above sticky headers and software keyboards. Aim to show the entire ring. See [focus not obscured](https://www.w3.org/WAI/WCAG22/Understanding/focus-not-obscured-minimum.html).

Provide keyboard and pointer access to every action. Tab always goes on. Only code may keep it to indent, and then Escape followed by Tab leaves and the description says so. Keep field labels visible when values replace placeholders. Register overlays with `LayerStack`, handle Escape and outside presses at the topmost layer, and restore focus to its opener on dismissal.

## Motion

Use `theme.motion` for 120ms local feedback, 180ms state changes and 240ms entrances or larger transitions. Interpolate from the current sample on reversal. Use elapsed time and bounded easing in `0.0..=1.0`. Keep hit regions stable. Keyboard focus, caret placement and text selection update immediately.

Combine the application's reduced-motion choice with the system preference. Keep the user's choice when the system changes. Consult `motion.is_lively()` for enhanced transitions and `motion.reduced` for the immediate path. Finish in-flight transitions, hold the caret steady and keep activity legible with static icons or text. Request another tick only for visible work that still needs time. Verify that completed and hidden animations stop requesting frames. See [animation from interactions](https://www.w3.org/WAI/WCAG22/Understanding/animation-from-interactions.html).

## Zoom and contrast

`platform::set_zoom` draws all windows larger or smaller. A window has fewer points then, so a layout that works in a small window works at 200 percent. Offer it in the settings with the usual keys. The text size a person set on Windows or a Linux desktop comes on top by itself, up to 300 percent together. In text larger than usual, controls write a caption smaller, down to its usual size, before they cut it. Give words of your own a second line first where there is room for one. When `platform::more_contrast()` is true, wear `theme.with_more_contrast()` and leave out pictures behind words. When `platform::reduced_transparency()` is true, keep panels solid and leave artwork in the gaps. Ask again when a window gets the focus, because the choice changes while a program runs.

## Browser and device checks

[Semantic pages](SITES.md) should reflow at 320 CSS pixels. Exercise [text-spacing overrides](https://www.w3.org/WAI/WCAG22/Understanding/text-spacing.html) and increased root font sizes. A genuinely two-dimensional table can scroll locally while surrounding actions remain reachable. See [WCAG reflow](https://www.w3.org/WAI/WCAG22/Understanding/reflow.html).

For [interactive browser surfaces](PORTABLE.md), check canvas rendering, the DOM accessibility tree, editor position and pointer coordinates at the same zoom. Verify forced colors, reduced motion, keyboard traversal and pinch zoom. Repeat focus, touch and assistive-technology checks on each target device. A passing token matrix or geometry probe covers only what it measures.
