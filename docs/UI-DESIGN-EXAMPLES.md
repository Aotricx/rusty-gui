# Designer advice from X applied to Rusty GUI

**19 December 2026** · Companion to the [UI design field guide](UI-RESEARCH.md)

I opened the individual X posts below and compared each suggestion with the field guide, our theme measurements and actual component constraints. These posts are practitioner advice. They do not establish accessibility thresholds.

| Original post | What to try | How to check it here |
| --- | --- | --- |
| [Steve Schoger on alignment](https://x.com/steveschoger/status/875427320147972098) | Give repeated data a shared edge so it scans quickly. | Keep agent names and their current steps on one axis. Right-align elapsed times in a reserved column. Recheck with an hour-long clock and a long name. |
| [Schoger on type hierarchy](https://x.com/steveschoger/status/870679289624092673) | Adjust contrast as well as size and weight. | Use primary ink for names, quiet ink for time and the current step. In the 22 built-in theme variants, the lowest secondary text ratio across our ten surface roles was 5.237 to 1. |
| [Schoger on vertical rhythm](https://x.com/steveschoger/status/885514519182802944) | Choose spacing from a small related scale. | Keep a four-unit base and allow two-unit optical adjustments. Shrink large panel insets before touching the eight-unit gaps between compact actions. |
| [Schoger on button hierarchy](https://x.com/steveschoger/status/892848474768629764) | Make the main action easiest to locate. | Keep Stop and Retry subordinate to the main task. Make the control's accessible name include the agent being affected. Use a separate explicit action to try again. |
| [Schoger on border density](https://x.com/steveschoger/status/897849211110273024) | Remove competing outlines where a gap would communicate the group. | Use one enclosing frame. Inside it, rely on spacing and a quiet rule below the header. Keep a visible outline on an empty input where the outline is the main clue that the field exists. |

[Emil Kowalski's motion example](https://x.com/emilkowalski/status/1901689149154869746) combines clipping and CSS transitions. For a native toolkit the transferable idea is to separate the visual transition from the actual input target. Keep hit regions fixed and clip animated visuals to the allocated area. Preserve instant keyboard response and a reduced-motion path. The post demonstrates a technique, without evidence that every control benefits from animation.

## Follow-up measurements

The same 2,200 comparisons as the initial guide produced zero below-threshold combinations after separating field edges from card borders and correcting status ink against all surfaces. The minimum required input edge changed from 1.380 to 3.148. The hover edge changed from 1.778 to 5.237. The minimum success text ratio rose from 4.400 to 4.701. Main text, secondary text, accent ink and focus retained their original minima. These are generated token ratios, before any application-specific compositing.

For review, run `./scripts/dev.sh test --test ui_foundations -- --nocapture`, then inspect rendered fields alongside structural panels in both modes. The [W3C non-text contrast guidance](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html) explains why a quiet structural frame and a stronger field boundary can coexist.

## Overflow and tab strips

[HeroUI scroll shadows](https://heroui.com/en/docs/react/components/scroll-shadow) identify directions with hidden content. [Horizontal scroll fades](https://www.shadcn.io/ui/radix/scroll-fade) illustrate the same behavior. Test the visible range rather than the position of the selected item. When the first tab is visible, only the right edge can fade. In the middle, both edges fade. With the last tab visible, only the left edge can fade. Remove both cues when everything fits or a search field replaces the strip. Keep the close icon, selection underline and fixed actions legible.
