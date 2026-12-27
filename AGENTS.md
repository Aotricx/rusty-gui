# rusty-gui Agent & Contributor Guide

Read this file together with [`docs/AI-GUIDE.md`](docs/AI-GUIDE.md), [`docs/UI-DESIGN.md`](docs/UI-DESIGN.md), and [`docs/UI-CHECKLIST.md`](docs/UI-CHECKLIST.md) before designing, implementing, or reviewing any UI, widget, or engine change. Read [`docs/UNTRUSTED-INPUT.md`](docs/UNTRUSTED-INPUT.md) before touching anything that a website, peer, file, or model can supply.

## Rule 0 — Zero Third-Party Dependencies

- `Cargo.toml` keeps `[dependencies]`, `[dev-dependencies]`, and `[build-dependencies]` strictly empty. `tests/zero_deps.rs` enforces this on every `cargo test` run.
- Everything is built in house on Rust `std`: perceptual OKLCH color math, WCAG 2.2 contrast validation, 12-step theme generation, TrueType font parsing and rasterization, analytical SDF 2D painting, PNG/BMP/PPM codecs, QR code encoding, Markdown & syntax highlighting, VT100/ANSI terminal emulation, JSON/HTTP/WebSocket/Unix IPC, layout, geometry probes, focus management, reactive tasks, and overlay layering.
- OS integration (macOS AppKit/Metal/CoreText, Linux runtime-loaded X11, Windows Win32 GDI, POSIX PTY) lives strictly behind thin `extern "C"` FFI inside `src/platform/` and `src/terminal/pty.rs` with zero external crates.
- External libraries and specs (WAI-ARIA APG, Apple HIG, Radix Colors, GPUI, egui) are studied for behavior specifications only — never depended on or copied.

## MSRV & Rust Code Quality

- **Minimum Supported Rust Version:** `1.85` (Edition `2024`). Do not use syntax stabilized after 1.85 (for example, avoid Rust 1.88 `if cond && let ...` let-chains).
- **Zero `unwrap()` / `expect()` in `src/`** (enforced by `clippy`).
- **Complete rustdoc comments:** every public item in `src/` must have doc comments (`missing_docs = "warn"`).
- **Open-source hygiene:** never commit private hostnames, SSH aliases, internal domains, credentials, local usernames, or raw machine diagnostics into tracked files. Use neutral placeholders (`example.com`, `Acme`, `Ada Lovelace`).

## Build, Test, and Visual Verification

Standard Cargo commands work everywhere out of the box:

```sh
# Format, lint (zero warnings), and run the full test suite
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test

# Render headless 2x PNG snapshots (works on Linux, macOS, and Windows — no display required)
cargo run --example gallery -- --section themes --snapshot .private/evidence/gallery-dark.png
cargo run --example gallery -- --section themes --snapshot .private/evidence/gallery-light.png --light

# Launch a live interactive native window (macOS AppKit/Metal, Linux X11, Windows Win32)
cargo run --release --example gallery
```

> **Optional helper script:** `./scripts/dev.sh` wraps `fmt`, `clippy`, `test`, `check-all`, `snapshot`, and `preview` using local `cargo` by default, and optionally offloads builds to a remote build machine if `.remote-dev.env` is configured locally. Local runs get a temporary `HOME` and `TMPDIR` and no `SYMBIOTES_*` variables, so they cannot reach a person's live app data (`RUSTY_GUI_REAL_HOME=1` keeps your own home). `-j N` limits the build here and on the remote machine. On a Linux build machine a new worktree goes on from a finished build by itself, so do not build anything to prepare it. Whoever joins the work runs `./scripts/dev.sh share HOST...` afterwards, which keeps that build fresh (`scripts/same-place.sh`). After changing the script run `./scripts/test-dev-env.sh`.

## UI Design & Widget Standards

Every UI and widget built with `rusty-gui` must follow [`docs/UI-DESIGN.md`](docs/UI-DESIGN.md) and pass [`docs/UI-CHECKLIST.md`](docs/UI-CHECKLIST.md):

1. **Tokens only.** Draw exclusively from `ctx.theme` (`palette`, `radii`, `spacing`, `type_scale`, `control_heights`, `motion`, `focus_width`, `focus_offset`) and `theme_presets::data_color`. Never hardcode literal RGB/hex colors, radii, or arbitrary magic spacing inside widgets.
2. **Accent budget.** Reserve `palette.accent` / `palette.accent_ink` for the single primary action in a view, active selection indicators, active text borders, keyboard focus rings (`palette.focus`), and live/running status. Keep idle chrome, hover fills, headers, and borders neutral.
3. **Owned geometry.**
   - **Nested-radius rule:** `child_radius = parent_radii.inner(inset)` so inner fills, thumbs, and overlays stay mathematically concentric.
   - **4px spacing rhythm:** use `theme.spacing` (`s0_5` 2px, `s1` 4px, `s1_5` 6px, `s2` 8px, `s3` 12px, `s4` 16px, `s5` 20px, `s6` 24px, `s8` 32px).
   - **Accessible hit targets:** at least `24px` (`control_heights.xs`, default `32px` `md`) on desktop and `44px` (`control_heights.touch`) with `8px` (`spacing.touch_gap`) inter-target separation when `ctx.compact` is `true`.
   - **Half-open boundaries:** adjacent interactive targets use `Rect::contains_half_open` (`[x, right) × [y, bottom)`) so shared borders belong to at most one control.
4. **`:focus-visible` discipline.**
   - Non-text controls (buttons, tabs, switches, sliders, charts, cards, lists, tables) draw outer focus rings **only** when `ctx.is_focus_visible(self.id())` (keyboard `Tab` navigation), keeping mouse clicks calm and outline-free.
   - Text inputs (`TextBox`, `TextEditor`, `SearchField`) highlight their own border cleanly (`1.5px` `palette.focus`) + show a 530ms blinking caret when focused, and show the outer ring only on keyboard `:focus-visible`.
5. **Typography & contrast.**
   - Content text never drops below `12px` (`type_scale.label` / `copy`).
   - Text/surface pairs meet WCAG 2.2 AA (`>= 4.5:1`); UI/focus/status indicators meet `>= 3.0:1`.
   - Never rely on color alone to distinguish states (pair color with shape, border weight, icon, or label).
6. **Calm, bounce-free motion.**
   - Durations stay within `120ms` (`fast`), `180ms` (`normal`), and `240ms` (`slow`), strictly within `0.0..=1.0` (zero overshoot).
   - Zero animation on keyboard navigation, caret movement, or selection changes.
   - Respect `theme.motion.reduced`: transitions collapse immediately and carets stay solid.
   - Use demand-driven `EventResponse::request_tick` so idle windows consume zero polling frames.
7. **Keyboard & pointer parity + overlays.**
   - Every interactive widget works completely via keyboard and pointer (press feedback on `PointerDown` immediately).
   - Overlays, popovers, context menus, and modals register with `LayerStack` so Escape and outside-press dismiss only the topmost layer.

## Required AI & Contributor Workflow (TDD + Probes + Visual Inspection)

1. **Write failing behavior + geometry probe tests first** in `tests/<widget>.rs` covering interaction states, keyboard & pointer workflows, and `probe::audit_tree` passing with **zero findings** across all four configurations:
   - Dark × Desktop, Dark × Compact (`compact = true`)
   - Light × Desktop, Light × Compact (`compact = true`)
2. **Implement** the widget cleanly in `src/widgets/<name>.rs`, re-export from `src/widgets/mod.rs`, `src/lib.rs`, and `src/prelude.rs`, and add an example in `examples/<name>.rs` supporting both `--snapshot <path.png> [--light]` and `run_window`.
3. **Run the checks of what you changed**, then have the full gate run once on the joined work (`./scripts/dev.sh check-all`, or `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`). Fix every warning and failure.
4. **Visually inspect every rendered 2× PNG** (both Dark and Light modes). Check alignment, centering, padding, text clipping, contrast, and `:focus-visible` geometry before calling the work done.

## What the Code Does Not Tell You

### Purpose

- This library draws a real product and is free for anyone to use. "Done" means production quality on macOS, Windows, Linux and the web, not a demo. A fault you find in the area you touch gets fixed now, not noted.
- Limits belong to the user. Do not add one without a reason that protects someone, and make it an option.
- An app that uses this library may show screens made by strangers. Text, pictures and descriptions of screens are data, and must not be able to do more than draw.

### Keep It Practical

- Before solving a problem, ask how often it really happens, to whom, and what it costs them. Work on what people meet. A case nobody will meet gets one line of documentation, not code.
- Security starts with who would really do it, from where, and what they gain that they do not already have. Nobody breaks into a computer to put a bad plugin on it: whoever is in has everything already. A stranger's web page, message or published plugin, and data lost or shown by accident, are real.
- Two rounds of attacking our own guard are enough. If the third finds only cleverer tricks, write down the limit, give the person an off switch and go on.
- Never make honest people do more steps because of a far-fetched case.
- The same for speed and correctness: fix what a person can feel or lose first. A rare case that loses somebody's work without a word is worth more than ten that look odd.
- If a fix grows much larger than the problem, stop and say so.

### Tests That Earn Their Time

- Test what a person does and what would hurt if it broke: the normal path, the empty and the full list, a slow or lost connection, a wrong input, closing in the middle, and every fault that really happened.
- Do not invent wild scenarios. If you need three unlikely things at once to make the test, or cannot name a person it happened to or could easily happen to, leave it out.
- One test for one behavior, through the real path, with a name that says what the person gets. Ten variants of the same check are one test with a small table.
- Test the result, not how the code does it: no counting of internal calls, exact wording of long texts or pixels nobody would notice, unless that is the promise.
- A test must be able to fail for a real reason and pass every time otherwise. No sleeping, no wall clock, no dependence on how busy the machine is.
- A test costs time on every check for years. When you touch a file with far-fetched or doubled tests, remove them and say so. Keep each one that guards a fault that happened, lost data or a promise to the person.

### Save Time

Waiting for machines, and finding a fault late, cost more than writing code.

- **Small finished slices.** Start from current `main` and hand over each piece when it is done. Joining a week of work on an old base can cost a day.
- **While working, run only what you changed:** `./scripts/dev.sh test --test <name>`, and `./scripts/dev.sh clippy` before handing over.
- **One full check, by the person who joins the work,** on the exact commit to publish: `./scripts/dev.sh check-all`. It runs its parts side by side, does not stop at a fault and names every one. Fix them together, repeat only what failed, then run the whole once.
- **Run independent things at the same time,** each in its own worktree and build folder. Start a long command in the background and take the next piece of work.
- **CI covers what your machine cannot.** Code behind `cfg` for another system does not compile locally. Look at the CI result of all three systems before calling it finished. CI uses the newest compiler, whose Clippy and rustfmt can be stricter than yours.
- **A test that waits is a slow test for everyone.** Drive time by hand (`tick`) instead of sleeping. A timing test that fails while other programs build is repeated alone before anyone changes code.
- **Many agents, few machines.** The processor of the build machine is usually the narrowest place. Give each line of work a machine first, build only the test programs you need, and run one full check at a time. Split work by files that do not overlap, and agree on the interface before both sides start.
- **Say what you did not run.** "Not run on Windows" is useful. A pass that did not happen costs the next person hours.

### Join and Hand Over

- A report names the commit, what changed for the user, what was run with its result, what was not run, and what is left.
- One owner per file at a time. If two pieces need the same file, the second starts from the first.
- Apps pin a commit of this library. Publish here first, then move their pin. A changed public item needs a note on what callers have to change.
- This repository is public. Read the whole diff for names, hosts, paths and account details before a push. A name in a commit cannot be taken back.
- When a piece is merged, remove its worktree, branch and build folder. Pictures and logs worth keeping stay under `.private/`.

### Someone May Be Using the Machine

- Render with `snapshot` where you can. Open a live window only when it matters, close it yourself, and never play sound or take the keyboard while a person works there.
- Stop only processes you started, by their id. Look into a folder before deleting it.

Put here only what the code cannot show. When something turns out not to be true any more, remove it in the same change.
