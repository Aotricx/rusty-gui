# Security Policy

## Reporting a Vulnerability

Because `rusty-gui` includes pure-Rust parsers (TrueType, PNG/BMP/PPM, JSON, HTTP/1.1, WebSocket, Markdown, VT100) and thin OS FFI bridges, we take memory safety, integer overflow, and denial-of-service bugs seriously.

Use [GitHub private vulnerability reporting](https://github.com/Aotricx/rusty-gui/security/advisories/new) when available. Include a minimal reproduction, the affected version and module, and the expected and actual behavior.

If private reporting is unavailable, [open an issue](https://github.com/Aotricx/rusty-gui/issues/new) asking [@Aotricx](https://github.com/Aotricx) for a private contact channel. Keep vulnerability details, logs and reproduction steps out of public issues.

## Design

[Untrusted input and remote features](docs/UNTRUSTED-INPUT.md) lists what faces outward, how each surface is protected, and how to add one safely.
