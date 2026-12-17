# Contributing to `rusty-gui`

Thank you for your interest in contributing to `rusty-gui`! Whether you are contributing by hand or pairing with an AI coding agent, please read [`AGENTS.md`](AGENTS.md), [`docs/AI-GUIDE.md`](docs/AI-GUIDE.md), and [`docs/UI-DESIGN.md`](docs/UI-DESIGN.md) before opening a pull request.

## Non-Negotiable Ground Rules

1. **Rule 0 — Zero Third-Party Dependencies:** `[dependencies]`, `[dev-dependencies]`, and `[build-dependencies]` in `Cargo.toml` must remain strictly empty. `tests/zero_deps.rs` enforces this automatically.
2. **MSRV 1.85 (Edition 2024):** Do not use Rust features stabilized after 1.85 (for example, avoid Rust 1.88 `if cond && let ...` let-chains).
3. **Zero `unwrap()` / `expect()` in `src/`:** Handle all errors and edge cases cleanly; `clippy` enforces this.
4. **Document every public item:** `missing_docs = "warn"` is enforced under `-D warnings`.
5. **Tokens only & `:focus-visible`:** Widgets draw strictly from `ctx.theme` tokens, obey `CornerRadii::inner` and `Rect::contains_half_open`, and show outer focus rings only on keyboard `:focus-visible` (`ctx.is_focus_visible`).

## Development Workflow

```sh
# 1. Write failing behavior + geometry probe tests first
cargo test --test <your_test>

# 2. Implement cleanly in src/ and wire an example in examples/

# 3. Run the full quality gate (must pass with 0 warnings)
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test

# 4. For visual changes, render and visually inspect both Dark & Light 2x PNGs
cargo run --example <name> -- --snapshot .private/evidence/<name>-dark.png
cargo run --example <name> -- --snapshot .private/evidence/<name>-light.png --light
```

## Pull Request Checklist

- [ ] Zero third-party dependencies added (`tests/zero_deps.rs` passes)
- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` all pass
- [ ] New/changed widgets pass `probe::audit_tree` with zero findings across Dark/Light × Desktop/Compact
- [ ] Both Dark and Light 2× PNG snapshots visually inspected (attach before/after screenshots to your PR for visual changes)
- [ ] Neutral example data only (no private hostnames, emails, credentials, or local machine paths)

## Licensing

By contributing to `rusty-gui`, you agree that your contributions will be dual-licensed under the MIT License and the Apache License, Version 2.0, as specified in `Cargo.toml`.
