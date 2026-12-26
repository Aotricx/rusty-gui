//! What one key costs in a long text, in every editor and with everything that can be on.
//!
//! `cargo run --release --example long_text` and the same without `--release`, `-- [characters]`
//! for another length, and a word after it for the editors whose name begins with it. The times are those of the processor on Linux and of the clock elsewhere.
use rusty_gui::{
    platform::headless::HeadlessHost,
    richtext::{Block, BlockKind, Doc, Marks, Run},
    spelling::{self, Checker},
    *,
};
use std::{ops::Range, time::Instant};

/// Finds words with an `x`, to have marks to draw.
struct Words;
impl Checker for Words {
    fn misspelled(&mut self, text: &str) -> Vec<Range<usize>> {
        let found = text.match_indices('x');
        found.map(|(at, x)| at..at + x.len()).collect()
    }
    fn suggestions(&mut self, _: &str, _: Range<usize>) -> Vec<String> {
        Vec::new()
    }
    fn learn(&mut self, _: &str) {}
    fn ignore(&mut self, _: &str) {}
}

/// Milliseconds this thread was on a processor.
fn now(start: Instant) -> f64 {
    let own = std::fs::read_to_string("/proc/thread-self/schedstat").ok();
    let own = own.and_then(|s| s.split(' ').next()?.parse::<f64>().ok());
    own.map_or_else(|| start.elapsed().as_secs_f64() * 1e3, |ns| ns / 1e6)
}

const SENTENCE: &str = "The quick brown fox jumps over the lazy dog and does it once more. ";

fn paragraph(length: usize) -> String {
    let text = SENTENCE.repeat(length / SENTENCE.len() + 1);
    text[..length].to_owned()
}

/// Presses keys in the middle of `field` and prints the average time of each step.
fn run<W: Widget>(name: &str, field: W, middle: impl Fn(&mut W)) {
    if std::env::args()
        .nth(2)
        .is_some_and(|part| !name.starts_with(&part))
    {
        return;
    }
    let mut host = HeadlessHost::new(field, Theme::default_dark(), 800, 600, 1., false);
    let id = host.widget.id();
    host.focused = Some(id);
    host.layout();
    middle(&mut host.widget);
    host.record_scene();
    let start = Instant::now();
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let ctrl = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    let key = |key, modifiers| Event::KeyDown {
        key,
        modifiers,
        keypad: false,
    };
    let preedit = |text: &str| {
        Event::Ime(ImeEvent::Preedit {
            text: text.into(),
            selection: None,
            replacement: None,
        })
    };
    let steps: [(&str, Vec<Event>); 7] = [
        ("letter", vec![Event::TextInput("a".into()); 3]),
        (
            "backspace",
            vec![key(Key::Backspace, Modifiers::default()); 3],
        ),
        ("new line", vec![key(Key::Enter, Modifiers::default()); 3]),
        ("arrow", vec![key(Key::ArrowDown, Modifiers::default()); 3]),
        ("select", vec![key(Key::ArrowDown, shift); 3]),
        ("undo", vec![key(Key::Character('z'), ctrl); 3]),
        (
            "compose",
            ["k", "ka", "kan", "kanj", "kanji"].map(preedit).to_vec(),
        ),
    ];
    print!("{name:<28}");
    for (_, events) in steps {
        let mut cost = [0.; 3];
        for event in &events {
            let marks = [
                now(start),
                {
                    host.dispatch(event);
                    now(start)
                },
                {
                    host.layout();
                    now(start)
                },
                {
                    host.record_scene();
                    now(start)
                },
            ];
            for (cost, pair) in cost.iter_mut().zip(marks.windows(2)) {
                *cost += (pair[1] - pair[0]) / events.len() as f64;
            }
        }
        print!(" {:>6.2}+{:>5.2}+{:>5.2}", cost[0], cost[1], cost[2]);
    }
    println!();
}

fn main() {
    let length: usize = std::env::args()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .unwrap_or(200_000);
    println!("{length} characters, milliseconds for: event + layout + picture");
    println!(
        "{:<28} {:>18} {:>18} {:>18} {:>18} {:>18} {:>18} {:>18}",
        "", "letter", "backspace", "new line", "arrow", "select", "undo", "compose"
    );
    let shapes = [
        ("lines of 40", 40),
        ("of 400", 400),
        ("one paragraph", length),
    ];
    for checked in [false, true] {
        if checked {
            spelling::use_checker(Words);
            println!("with spell checking");
        }
        for (shape, each) in shapes {
            let text = vec![paragraph(each); length / each].join("\n");
            run(
                &format!("TextEditor, {shape}"),
                TextEditor::new().with_value(text.as_str()),
                |f| f.set_caret(length / 2),
            );
        }
        for (shape, each) in shapes {
            let bold = Marks {
                bold: true,
                ..Marks::default()
            };
            let text = paragraph(each);
            let half = each / 2;
            let runs = vec![
                Run {
                    text: text[..half].into(),
                    marks: Marks::default(),
                },
                Run {
                    text: text[half..].into(),
                    marks: bold,
                },
            ];
            let mut block = Block::new(BlockKind::Paragraph);
            block.runs = runs;
            let blocks = vec![block; length / each];
            let mut field = RichTextEditor::new();
            field.set_doc(Doc { blocks });
            run(&format!("RichTextEditor, {shape}"), field, |f| {
                let doc = f.doc();
                let middle = doc.pos_at(length / 2);
                f.editor_mut()
                    .set_selection(richtext::Selection::caret(middle));
            });
        }
    }
}
