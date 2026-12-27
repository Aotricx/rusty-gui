//! Rich text editor: notes, mail and message composers.
//!
//! Live window: `cargo run --release --example rich_editor`.
//! Audited 2x PNG: `cargo run --example rich_editor -- --snapshot out.png [--light] [--compact]
//! [--empty] [--mention]`.

use std::{env, process};

use FormatCommand::{Block, Clear, Toggle};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::richtext::{BlockKind, ClearScope, Mark};
use rusty_gui::widgets::rich_editor::{Mention, RichTextEditor};
use rusty_gui::{WindowConfig, run_window};

const NOTE: &str = "# Release notes\n\nThe **editor** keeps *italic*, ~~strike~~, `code` and [links](https://example.com/docs) while you type.\n\n> Select text and press Cmd+B, Cmd+I or Cmd+K.\n\n- Bullets nest with Tab\n  - like this\n- [x] Tasks tick with a click\n- [ ] and stay in the list\n\n1. Numbers follow\n2. the same way\n\n```rust\nfn main() {\n    println!(\"hello\");\n}\n```\n\nPing @Ada Lovelace when it ships.";

fn mention(id: &str, label: &str) -> Mention {
    Mention {
        id: id.into(),
        label: label.into(),
    }
}

fn people() -> Vec<Mention> {
    vec![
        mention("ada", "Ada Lovelace"),
        mention("alan", "Alan Turing"),
        mention("grace", "Grace Hopper"),
    ]
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let theme = if flag("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let compact = flag("--compact");
    let mut editor = RichTextEditor::new()
        .with_placeholder("Write a note")
        .with_people(people());
    if !flag("--empty") {
        editor.set_markdown(NOTE);
    }
    if flag("--plain") {
        println!(
            "{}",
            rusty_gui::richtext::plain::render(editor.doc(), Default::default())
        );
        return;
    }
    let commands = [
        Toggle(Mark::Bold),
        Toggle(Mark::Italic),
        Toggle(Mark::Underline),
        Block(BlockKind::Bullet),
        Block(BlockKind::Numbered),
        Block(BlockKind::Quote),
        Clear(ClearScope::All),
    ];
    let bar =
        FormatBar::new(commands.into_iter().filter(|cmd| {
            !compact || !matches!(cmd, Block(BlockKind::Numbered | BlockKind::Quote))
        }));
    let editor = bar.with_editor(editor);
    if let Some(path) = args
        .iter()
        .position(|a| a == "--snapshot")
        .and_then(|i| args.get(i + 1))
    {
        let (w, h) = if compact { (360, 760) } else { (760, 640) };
        let mut host = HeadlessHost::new(editor, theme, w, h, 2., compact);
        host.layout();
        host.press_key(Key::Tab);
        host.press_key(Key::Tab);
        if flag("--mention") {
            host.widget.editor_mut().editor_mut().insert_text("\n");
            host.dispatch(&Event::TextInput("@a".into()));
            host.layout();
        }
        let findings = host.audit();
        if !findings.is_empty() {
            eprintln!("audit failed: {findings:?}");
            process::exit(1);
        }
        if let Err(e) = host.render_to_png(path) {
            eprintln!("{e}");
            process::exit(1);
        }
        return;
    }
    let config = WindowConfig::desktop("Rich text editor", 760, 640, theme);
    if let Err(e) = run_window(config, editor) {
        eprintln!("{e}");
        process::exit(1);
    }
}
