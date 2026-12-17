# UI Checklist

Run this checklist for every new widget, screen, and visual change before calling the work done.

## Automated Gates (zero warnings / zero findings)

- [ ] `cargo fmt --check` clean
- [ ] `cargo clippy --all-targets -- -D warnings` clean (zero `unwrap`/`expect` in `src/`, zero `missing_docs`, MSRV 1.85 compatible)
- [ ] `cargo test` green, including `tests/zero_deps.rs` and `tests/theme_contrast.rs`
- [ ] `probe::audit_tree` returns **zero findings** across all four combinations:
  - Dark mode (`Theme::default_dark()`) × Desktop (`compact = false`)
  - Dark mode (`Theme::default_dark()`) × Compact (`compact = true`, verifying `>= 44px` hit targets & `>= 8px` gaps)
  - Light mode (`Theme::default_light()`) × Desktop (`compact = false`)
  - Light mode (`Theme::default_light()`) × Compact (`compact = true`)

## Geometry, Focus & Visual Rules

1. **Tokens only.** No literal colors, radii, or magic spacing — draw everything from `ctx.theme` and `theme_presets::data_color`.
2. **Mathematical centering.** Center text and icons via `font::measure_text` and `Rect` math — never guessed offsets.
3. **Concentric nested corners.** Inner fills, selection highlights, thumbs, and overlays use `CornerRadii::inner(inset)`.
4. **Clear state hierarchy.** Idle, hovered, active/pressed, focused, disabled, and error states are visibly distinct and never rely on color alone.
5. **`:focus-visible` discipline.** Draw outer focus rings (`2px` at `2px` offset in `palette.focus`) only when `ctx.is_focus_visible(self.id())` (keyboard traversal), never on mouse clicks for non-text controls. Text inputs highlight their own border (`1.5px` `palette.focus`) + blinking caret on pointer focus.
6. **Half-open adjacent hit testing.** Use `Rect::contains_half_open` for adjacent rows, cells, tabs, and segments.
7. **Clean text clipping.** Long text clips strictly inside its padded content box (`canvas.push_clip` / `pop_clip`) and scrolls cleanly — never bleeds over borders.
8. **Breathing room.** Adjacent rounded controls keep explicit token gaps (`spacing.s1`–`s2` on desktop, `spacing.touch_gap` on compact); indicators never collide with rounded corner curves or text descenders.

## Visual Inspection (Mandatory)

- [ ] Render both Dark and Light 2× PNG snapshots (`cargo run --example <name> -- --snapshot .private/evidence/<name>-dark.png` and `--light`).
- [ ] **Open and inspect every rendered PNG** (do not just check exit status):
  - crisp anti-aliased typography and icons
  - balanced horizontal & vertical padding
  - zero overlapping elements, corner notches, clipped text, or clipped focus rings
  - clean contrast in both dark and light modes
- [ ] Verify interactive behavior via pointer + keyboard tests (and live native preview `cargo run --release --example <name>` where applicable).
