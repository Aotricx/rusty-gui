# UI checklist

Use this for every widget, screen and visual change. The [design system](UI-DESIGN.md) defines the tokens and [research guide](UI-RESEARCH.md) explains the decisions.

## Behavior and geometry

- [ ] Write failing interaction and geometry tests first. Cover the action, cancellation, disabled state, keyboard path and focus restoration.
- [ ] Run `probe::audit_tree` with zero findings for dark and light themes, each with `compact` false and true. Repeat density-sensitive layouts with `Density::Comfortable` and `Density::Compact`. Density and touch mode are independent.
- [ ] Test the narrowest supported width, wrapping breakpoint and wide layout. Include 320 and 390 logical pixels for phone layouts. Try the first, middle and last scroll positions, an open overlay and an onscreen keyboard.
- [ ] Check target width **and** height. Use at least 24px on desktop and 44px on touch. Assert the 8px `spacing.touch_gap` explicitly. The geometry probe checks size and overlap but cannot infer every intended gap.
- [ ] Verify that adjacent targets use `Rect::contains_half_open`, a gap activates neither neighbor and the final action still works after wrapping or scrolling. Check visible content in scroll viewports separately.

## Appearance

- [ ] Use theme tokens for colors, sizes, corners, motion and spacing. Check 12px metadata and labels, 14px product copy and 16px reading copy. Measure the actual font and weight. Center short text and icons in their bounds.
- [ ] Reserve fixed actions, badges, sort indicators, indentation and gaps before measuring the label. Try long names, missing metadata, multiline content and a short message with large attachments. Keep full values accessible when previews collapse.
- [ ] Align table headers and cells, with a continuous rule below the last header line. Separate rounded rows. Extend the active underline across its tab and close action. Show scroll fades only where content remains hidden.
- [ ] Keep resting light surfaces to paper and inset fills. Prefer one enclosing frame. Use `control_border(hovered)` for a structural outline, `field_border(hovered)` for an essential input edge and `border_subtle` for quiet rules. Check 1px default strokes and 1.5px active field strokes.
- [ ] Inspect `radii.control()` with Circle selected. Use `parent_radii.inner(inset)` for inset shapes. Check that press feedback stays inside the outline.
- [ ] Check actual composited text at 4.5:1 or higher and essential UI cues at 3:1 or higher. Distinguish selection, active, disabled, invalid and loading states with cues beyond color.

## Interaction and motion

- [ ] Show press feedback on pointer down. Keep focus, selection and caret moves immediate. Show the 2px outer ring at 2px offset on keyboard focus. Check that a pointer-focused input retains its editing edge.
- [ ] Verify Tab and Shift+Tab, arrow keys, Escape, outside presses and focus return. Check the first and last items in clipped panels. Confirm the active control is visible above overlays and the keyboard.
- [ ] Reverse a transition midway. Check 120/180/240ms timing, bounded progress and exact completion. Verify that idle or hidden animations request no more frames.
- [ ] Look at the screen at a zoom of 2 (`platform::set_zoom(2.)`) and in `theme.with_more_contrast()`.
- [ ] Walk the screen with Tab and Shift+Tab to its end. Every stop shows a ring and has a name in `accessibility_tree()`, and the last one lets the keyboard go on.
- [ ] Try Off, Standard and Lively. Change system reduced motion during a transition and with a modal open. Confirm immediate completion, steady carets, readable static progress and restoration of the application choice.

## Verification and evidence

- [ ] Run the relevant focused checks first. See the [builder guide](AI-GUIDE.md) for coverage by test target.
- [ ] Run `./scripts/dev.sh check-all` before integration. Require clean formatting, warning-free Clippy and passing tests, including `zero_deps`. Keep Rust 1.85 compatibility, document public APIs and avoid `unwrap` and `expect` in `src/`.
- [ ] Render dark and light 2× PNGs via `./scripts/dev.sh snapshot <example> --snapshot .private/evidence/<example>-dark.png`. Repeat with a distinct light filename and `--light`. Include compact layouts where supported.
- [ ] Open **every** rendered PNG. Inspect alignment, spacing, typography, borders, contrast, clipped descenders, focus rings and visible scroll edges. Exercise the live desktop example with `./scripts/dev.sh preview <example>` where applicable.
- [ ] For web changes run the [browser checks](PORTABLE.md#site-delivery-and-validation) in ordinary and adaptive modes. Inspect zoom, reflow, text spacing, forced colors, keyboard access and the [semantic HTML page](SITES.md). Verify native touch and assistive technology on target devices where applicable.
- [ ] Record the viewport, theme, density, inputs, evidence and any unverified platforms or states. Identify which results came from probes, screenshots, a browser or a physical device.
