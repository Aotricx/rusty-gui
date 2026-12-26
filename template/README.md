# my-app

An app to start from: a list with a form, a question before something is deleted, and settings that are remembered. Change the name in `Cargo.toml`, in `src/lib.rs` and in `src/main.rs`.

| | |
| --- | --- |
| `cargo run` | Opens the window |
| `cargo test` | Uses the app without a window |
| `cargo run --bin web -- --serve` | Builds it for browsers and shows it on this computer. Needs `rustup target add wasm32-unknown-unknown` once |
| `cargo build --release` | The program to give to others, on macOS, Linux and Windows |

The folder `target/web` holds the finished web page after the third command. Any web server can deliver it.
