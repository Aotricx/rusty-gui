# Designing readable, responsive interfaces in Rusty GUI

**Field guide · 19 December 2026**
For desktop, mobile and web. The measurements below are from Rusty GUI. The linked standards define accessibility criteria for the web. Native sizes, color roles and timings are product decisions that we can test against the same principles.

## What matters most

A good screen makes the next action easy to find, keeps related information together and stays usable when the user changes the environment. Start by removing a fill, widening the gap between groups or clarifying the label. Give a border more weight when the user depends on that edge to discover a control. Keep text readable under all of those changes.

To review a screen, try to identify the title, primary task, current state and exit at a glance. Then use only the keyboard, try a long value, narrow the window, switch themes and turn off motion. A screenshot of an empty form misses most of these failure modes.

## 1. Proximity, rhythm and density

[Fluent layout](https://fluent2.microsoft.design/layout) organizes space on a four-unit rhythm. [Atlassian spacing](https://atlassian.design/foundations/spacing/) uses an eight-unit base with fractional steps. [Carbon](https://carbondesignsystem.com/elements/spacing/overview/) includes fine adjustments and larger structural jumps. [GOV.UK](https://design-system.service.gov.uk/styles/spacing/) distinguishes responsive gaps from fixed ones. These systems agree on relationships even where their scales differ. [Nielsen Norman Group on proximity](https://www.nngroup.com/articles/gestalt-proximity/) explains why neighboring things read as a group.

| Relationship | Starting gap in logical pixels | Review question |
| --- | ---: | --- |
| Optical adjustment | 2 | Is an icon visually centered? |
| Label to help or value | 4 | Is it closer to its own value than the next one? |
| Icon to label | 6–8 | Does the label read as part of that control? |
| Neighboring actions | 8–12 | Are their hit regions independent? |
| Inside a panel | 12–20 | Does the first line clear the frame and focus ring? |
| Between sections | 16–24 | Could the gap replace a divider? |
| Outer desktop gutter | 24–32 | Can it shrink before the content does? |

Use the same gap token in measurement, layout, hit testing and painting. Apply a gap only between present siblings. For a row of n visible items, subtract (n − 1) gaps plus padding and fixed end actions from available width before measuring text. Reserve a close button, count or disclosure indicator first. Wrap or collapse whole controls before reducing text. Keep the full value available when a preview becomes a pill. Adjacent hit regions use half-open edges.

**A concrete width budget.** At 320 logical pixels, two 16-unit page margins and two 12-unit panel insets leave 264. Two 44-unit actions and two 8-unit gaps leave 160 for the label. Measuring the label against 264 and clipping the row later loses up to 104 units. A nested file tree must also charge indentation against those 160 units. Cap indentation before it pushes the file name off screen.

## 2. Typography and reading

[Fluent typography](https://fluent2.microsoft.design/typography) uses 14/20 for routine interface copy and 12/16 for captions. [Carbon type sets](https://carbondesignsystem.com/elements/typography/type-sets/) distinguish dense productive interfaces from expressive reading. [USWDS typography](https://designsystem.digital.gov/components/typography/) recommends an effective 16px starting point for most body content. They solve different tasks.

| Role | Default | Application |
| --- | ---: | --- |
| Metadata and compact labels | 12 | Times, counts, quiet secondary labels |
| Product copy | 14 | Form values, actions, tables and lists |
| Reading copy | 16 | Longer passages and large inputs |
| Heading | 20 | Section grouping |
| Display | 26 | Page title |

Measure the chosen font. Similar nominal sizes can have different x-heights and advances. Use line boxes around 1.4–1.5 times the font size for copy, more space between paragraphs, and a bounded reading column. Keep short actions single-line when they fit. Wrap reasoning, descriptions and email bodies. Use weight and proximity to express hierarchy before adding another size. Never reduce a font to compensate for an unbounded row.

[WCAG text spacing](https://www.w3.org/WAI/WCAG22/Understanding/text-spacing.html) tests whether content survives overrides to line height (1.5×), paragraph spacing (2×), letter spacing (0.12em) and word spacing (0.16em). These are stress conditions. They do not prescribe a default design. [WCAG reflow](https://www.w3.org/WAI/WCAG22/Understanding/reflow.html) calls for an ordinary vertical document to work at 320 CSS pixels without horizontal scrolling. A genuinely two-dimensional table can scroll locally. Its page and surrounding actions should still reflow.

## 3. Contrast, surfaces and borders

[WCAG text contrast](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html) sets an AA floor of 4.5 to 1 for normal text and 3 to 1 for large text. Use the stricter threshold for every copy token, including captions, placeholders and colored status labels. [Non-text contrast](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html) requires 3 to 1 for necessary visual information against adjacent colors, including the edge of an otherwise invisible input. Pure grouping dividers need less emphasis. Test final colors after compositing. Never round a near miss up to a pass.

[Radix color steps](https://www.radix-ui.com/colors/docs/palette-composition/understanding-the-scale) separate surfaces, borders, fills and ink. [Fluent color](https://fluent2.microsoft.design/color) ties color to purpose. [Atlassian elevation](https://atlassian.design/foundations/elevation/) makes depth meaningful through paired surfaces and shadows. Adopt the role separation and measure each result independently.

- Keep a continuous paper surface in light mode. Use a restrained recessed well for a track or inset. Reserve floating elevation for content that really overlaps something else.
- Keep the default frame and divider neutral and one logical pixel wide. A field uses a distinct, measured neutral edge. Hover changes the edge color without moving the contents. Editing uses a stronger inner edge. Keyboard focus adds an external ring.
- Derive inner radii by subtracting the inset from the outer radius, clamped at zero. A pill uses half the shorter dimension at each end. Check the focus ring and pressed fill against the same geometry.
- Use one prominent primary action. Pair a selected background with an indicator. A tab underline spans the tab including its close affordance. Pair status color with text or an icon per [WCAG use of color](https://www.w3.org/WAI/WCAG22/Understanding/use-of-color.html).
- Keep the brand fill separate from link ink and focus. A golden fill can support dark lettering while disappearing as a thin line on white. Test the line against the page separately.

### Original experiment across all presets

At baseline revision `706cd3e`, I measured 11 presets × two modes × ten surfaces × ten roles, or 2,200 role combinations. The surfaces were canvas, panel, control, recessed, raised, overlay, hover, press, selected and soft accent. Several share the same RGB values by design. Each comparison uses relative luminance of the generated colors. This is a stress matrix of reusable roles, not a count of visible defects.

| Role | Worst ratio, rounded for reporting | Below floor out of 220 |
| --- | ---: | ---: |
| Main text | 11.480 | 0 |
| Secondary text | 5.237 | 0 |
| Accent ink | 5.012 | 0 |
| Success text | 4.400 | 7 |
| Warning text | 4.777 | 0 |
| Danger text | 5.043 | 0 |
| Information text | 4.668 | 0 |
| Focus | 3.335 | 0 |
| Ordinary frame used as a required field boundary | 1.380 | 220 |
| Hover frame used as a required field boundary | 1.778 | 209 |

The main ink was already strong. Darkening every card would add clutter. The more targeted intervention is a dedicated field edge, contrast correction for status ink against all states and a diagnostic that names both roles. Compute the colors when the theme is built. Keep the draw path cheap. Separately test solid action text against its own fill. This experiment does not measure antialiasing, image backgrounds or partially transparent overlays. Inspect those in the rendered UI.

## 4. Interaction and hierarchy

[Target size minimum](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html) sets a 24 CSS pixel AA baseline with exceptions. Use at least 24 logical units on desktop and 44 plus 8 between touch controls here. [Android guidance](https://developer.android.com/guide/topics/ui/accessibility/apps) recommends 48dp for touch. Prefer the larger target on Android. Logical pixels, CSS pixels and physical pixels are distinct. Dense spacing must leave the touch budget intact.

[Focus not obscured](https://www.w3.org/WAI/WCAG22/Understanding/focus-not-obscured-minimum.html) requires the focused item to remain at least partially visible at AA. Aim for the entire indicator in view. [Focus appearance](https://www.w3.org/WAI/WCAG22/Understanding/focus-appearance.html) adds a stronger AAA area and contrast test. Use a two-unit outer ring, two-unit clearance and a visible change against the unfocused pixels. Keep text editing feedback clear with a 1.5-unit inner stroke. Check focus near rounded corners, the first and last scroll rows, sticky headers, popovers and the software keyboard.

- **Tabs.** Follow [APG tabs](https://www.w3.org/WAI/ARIA/apg/patterns/tabs/) for arrow navigation and focus. Reveal the active tab on keyboard movement. Show a fade only where content is hidden. Keep the close target distinct from selection.
- **Data.** [Carbon table style](https://carbondesignsystem.com/components/data-table/style/) shows how alignment and row structure support scanning. Align header and body padding. Give the header a continuous lower rule and reserve the sorting affordance. Keep dates and numbers comparable across rows.
- **Forms and overlays.** Retain a visible label when the value replaces a placeholder. Provide a specific error and recovery. Escape dismisses the top layer. Restore focus to its opener. Never trap keyboard focus in a background layer.
- **Files, mail and activity.** Reserve space for actions and type information. Offer a readable summary when an attachment is too large. Expose the full content through a deliberate action. Test long names, missing metadata, multiline text and deep indentation.

## 5. Motion that explains change

[Carbon motion](https://carbondesignsystem.com/elements/motion/overview/) and [Fluent motion](https://fluent2.microsoft.design/motion) emphasize purposeful transitions. Use a quick change for local feedback, a slightly longer one for changing context and a restrained entrance for a layer. Rusty GUI uses 120, 180 and 240 milliseconds. These are design decisions. Show press feedback immediately. Keep keyboard focus, caret placement and selection synchronous.

Interpolate from the current value on reversal. Use elapsed time, bound progress to zero through one and settle exactly on the destination. Request another frame only while visible work remains. A sleeping window and a completed tween should need no animation frames. In the browser, [web.dev](https://web.dev/articles/animations-guide) recommends favoring transform and opacity when appropriate. Measure painting and layout separately. For canvas, an opacity change inside a full redraw still costs a redraw.

System and application reductions combine. Turning the system preference off should restore the user's choice. Reduced motion should finish transitions, hold a steady caret and leave progress understandable through text. [Animation from interactions](https://www.w3.org/WAI/WCAG22/Understanding/animation-from-interactions.html) addresses disabling nonessential triggered motion at AAA. [Pause, stop, hide](https://www.w3.org/WAI/WCAG22/Understanding/pause-stop-hide.html) addresses automatic movement lasting over five seconds alongside other content and separately covers auto-updating information. Provide controls when those conditions apply.

## 6. Repeatable review

1. Probe every section in light and dark, desktop and touch, both densities. Include a 320-wide phone, a common phone, the desktop breakpoint, mid-scroll and both scroll limits.
2. Inspect 2× images. Check gap ownership, optical centering, text baselines, edge thickness, focus clearance, clipping and how many surfaces compete for attention.
3. Operate by keyboard, pointer and touch. Try a long value, empty state, error, disabled action, loading state and an open popup. Reverse motion mid-transition and change the OS preference while the popup owns focus.
4. Test actual browser reflow, zoom, forced colors and reduced motion separately from native probes. Check reading order and labels with assistive technology on target devices.
5. Record the build, viewport, inputs, measured result and unresolved limitations. A geometry pass cannot establish readability, and a color matrix cannot certify a whole application.

This is a synthesis of published standards, comparative design-system review and a reproducible code-level experiment. It is not a usability study with participants.
