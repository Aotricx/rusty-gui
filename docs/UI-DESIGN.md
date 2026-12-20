# UI Design System (`rusty-gui`)

`rusty-gui` aims to feel **calm, crisp, legible, and alive** — never noisy, cramped, or ornamental. Every widget inherits one unified visual language owned entirely by the library.

## 1. Color & OKLCH 12-Step Scales

Themes are pure data (`Theme`). Rather than hand-picking brittle hex palettes, themes are generated in perceptual **OKLCH** space (`src/color.rs`, `src/theme.rs`) with binary-search chroma gamut mapping that preserves lightness and hue near the sRGB boundary.

Each generated theme builds two 12-step scales per mode (`Dark` and `Light`):

| Step | Role |
|---|---|
| 1 | App canvas (`bg` in dark) |
| 2 | Recessed background (`surface_sunken` in both modes, `surface_raised` in light) |
| 3 | Default component surface in dark, hover in light |
| 4 | Hover and raised controls in dark, press in light |
| 5 | Pressed / active neutral surface in dark |
| 6 | Quiet inner divider (`border_subtle`) |
| 7 | Standard outer border (`border`) |
| 8 | Strong / hovered border (`border_strong`) |
| 9 | Solid accent fill & default focus ring |
| 10 | Solid accent hover fill |
| 11 | Quiet / muted text (`>= 4.5:1` on surfaces 1–5) |
| 12 | Primary text (`>= 7.0:1` on surfaces 1–5) |

### Accent Budget
- **Allowed uses of `accent`:** the one primary action in a view, active selection indicator, keyboard focus ring (`focus`), and live/running status.
- **Keep neutral:** hover states, borders, icons, headers, card surfaces, and chrome.
- Text drawn directly on `accent` uses `accent_text`. Colored text/indicators on an ordinary surface use `accent_ink` (verified `>= 4.5:1`), never raw `accent`.

## 2. Surfaces & Elevation

In light mode, use **two neutral fills at rest** across all accent presets. The canvas, panels, controls and overlays share white. Input wells, tracks, quiet badges and inset content share one pale gray. Use borders and dividers to group content. Selected segments and pill tabs have a thin edge so they stand out against the track. Reserve darker grays for hover and press.

Use the semantic surface token for each level so themes can share fills without changing widget code.

| Level | Surface | Use |
|---|---|---|
| 0 | `bg` / `surface_sunken` | App canvas, input wells, segmented tracks |
| 1 | `surface` | Resting cards, tiles, panels |
| 2 | `surface_raised` / `surface_control` | Hovered tiles, raised controls on a track |
| 3 | `surface_overlay` | Popovers, menus, tooltips |
| 4 | `surface_overlay` + `scrim` | Modal dialogs and sheets |

In dark mode, subtle surface stepping and crisp borders do the heavy lifting because shadows alone disappear on dark backgrounds.

### Borders

- Framed controls, cards, media and tracks use `theme.border_width()` (1 logical px) and `palette.border`. Use `palette.control_border(hovered)` for a stronger hover edge at the same width.
- Reserve `border_subtle` for dividers, disabled controls and secondary details. Ghost actions remain unframed at rest.
- Focused or invalid inputs use `theme.input_border_width()` (1.5 logical px) with `focus` or `danger`. Keep the outer keyboard focus ring separate.
- Selection marks, pressed controls and live indicators may use stronger strokes. Keep their edges inside their bounds.

## 3. Geometry, Spacing, and Nested Radii

- **4px spacing rhythm** (`theme.spacing`): `2`, `4`, `6`, `8`, `12`, `16`, `20`, `24`, `32`.
- **Corner radii** (`theme.radii`, scaled globally by `CornerStyle`):
  - `xs` 4 · `sm` 6 · `md` 8 (inputs & buttons) · `lg` 12 (menus & tiles) · `xl` 16 (cards) · `xxl` 20 (dialogs) · `pill` 999.
- **Nested radius rule:** any surface, thumb, or overlay seated inside a rounded parent with padding `inset` uses `parent_radii.inner(inset)` (`max(0, r - inset)`). This guarantees mathematically concentric corners with zero visual seams.
- **Control heights** (`theme.control_heights`):
  - Desktop: `xs` 24 · `sm` 28 · `md` 32 (default) · `lg` 36.
  - Compact / touch (`ctx.compact == true`): `touch` 44px minimum hit target on every interactive control, with at least `8px` (`spacing.s2`) between adjacent targets.

## 4. Typography

Named strictly by job (`theme.type_scale`):

| Role | Size | Weight | Use |
|---|---|---|---|
| `meta` | 11px | Regular | Timestamps, counts, helper metadata |
| `label` | 12px | Medium | Single-line UI labels, field labels |
| `copy` | 13px | Regular | Body copy, input values, placeholders |
| `copy_lg` | 15px | Regular | Emphasized copy, compact touch inputs |
| `heading` | 20px | SemiBold | Section / card headings |
| `display` | 26px | SemiBold | Page titles |

Content text never drops below `12px`. Vertically center single-line labels inside controls mathematically using `font::measure_text`, never by hand-tweaking pixel offsets.

## 5. Motion & Responsiveness

- **Calm & alive:** `fast` 120ms (hover/press/color), `normal` 180ms (state transitions), `slow` 240ms (overlays/fills/tweens). Nothing single-shot exceeds 240ms.
- **Zero bounce:** all easing curves (`Motion::ease_enter`, `Motion::ease_exit`) stay strictly within `0.0..=1.0`.
- **Frequency rule:** keyboard navigation, focus moves, caret moves, and text selection are **instant** (zero animation).
- **Reduced motion:** when `theme.motion.reduced` is true, state transitions land immediately and ambient loops freeze onto static glyphs.

## 6. Focus, Keyboard, and Overlays

- **`:focus-visible` discipline:** keyboard navigation (`Tab` / `Shift+Tab`) displays a `theme.focus_width` (`2px`) ring at `theme.focus_offset` (`2px`) in `palette.focus` using `Canvas::draw_focus_ring` (`ctx.is_focus_visible`). Pointer clicks on buttons, tabs, switches, sliders, charts, and cards keep the UI calm without drawing outer focus outlines.
- **Active text inputs:** clicking into a `TextBox`, `TextEditor`, or `SearchField` highlights its own border cleanly in `palette.focus` (`1.5px`) alongside a blinking caret (`|`), reserving the outer focus ring for keyboard focus traversal.
- Press feedback begins on `PointerDown` immediately.
- Every overlay registers on `LayerStack` (`src/widget.rs`): Escape and outside-press dismiss only the topmost layer.
