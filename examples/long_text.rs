//! What one key costs in a long text, in every editor and with everything that can be on.
//!
//! `cargo run --release --example long_text` and the same without `--release`, `-- [characters]`
//! for another length, and a word after it for the editors whose name begins with it. The times are those of the
//! processor.
use rusty_gui::{
    platform::{headless::HeadlessHost, portable::PortableHost},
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

/// Milliseconds this thread was on a processor, or of the clock where that is not told.
fn now(start: Instant) -> f64 {
    #[cfg(all(unix, target_pointer_width = "64"))]
    {
        unsafe extern "C" {
            fn clock_gettime(clock: i32, time: *mut [i64; 2]) -> i32;
        }
        let clock = if cfg!(target_os = "macos") { 16 } else { 3 };
        let mut time = [0; 2];
        // SAFETY: a `timespec` is two 64-bit numbers here, and `time` outlives the call.
        if unsafe { clock_gettime(clock, &mut time) } == 0 {
            return time[0] as f64 * 1e3 + time[1] as f64 / 1e6;
        }
    }
    start.elapsed().as_secs_f64() * 1e3
}

const WORDS: &str = "a the fox jumps over extraordinary lazy dogs, and I do it once more. Six quick \
    brown boxes; in winter nobody understands why his neighbourhood sleeps (so long)";

fn paragraph(length: usize) -> String {
    let words: Vec<_> = WORDS.split_whitespace().collect();
    let (mut text, mut seed) = (String::new(), 5_u64);
    while text.len() < length {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        text.push_str(words[(seed >> 33) as usize % words.len()]);
        text.push(' ');
    }
    text.truncate(length);
    text
}

/// Presses keys in the middle of `field` and prints the average time of each step.
fn run<W: Widget>(name: &str, field: impl Fn() -> W, middle: impl Fn(&mut W)) {
    if std::env::args()
        .nth(2)
        .is_some_and(|part| !name.starts_with(&part))
    {
        return;
    }
    let mut host = HeadlessHost::new(field(), Theme::default_dark(), 800, 600, 1., false);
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
        ("letter", vec![Event::TextInput("a".into()); 4]),
        (
            "backspace",
            vec![key(Key::Backspace, Modifiers::default()); 4],
        ),
        ("new line", vec![key(Key::Enter, Modifiers::default()); 4]),
        ("arrow", vec![key(Key::ArrowDown, Modifiers::default()); 4]),
        ("select", vec![key(Key::ArrowDown, shift); 4]),
        ("undo", vec![key(Key::Character('z'), ctrl); 4]),
        (
            "compose",
            ["k", "ka", "kan", "kanj", "kanji"].map(preedit).to_vec(),
        ),
    ];
    print!("{name:<28}");
    for (_, events) in steps {
        let mut cost = [0.; 4];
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
    println!(" {:>6.2}", page(field()));
}

/// The same letter in a page or on a phone, whose host also describes the screen after every key.
fn page<W: Widget>(field: W) -> f64 {
    let mut app = PortableHost::new(field, Theme::default_dark());
    app.resize(800., 600., 1., false);
    app.frame();
    app.host.focused = Some(app.host.widget.id());
    app.event(15, 0., 0., 0., 0., 0);
    app.frame();
    let start = Instant::now();
    let before = now(start);
    for _ in 0..4 {
        app.buffer(1)[0] = b'a';
        app.event(9, 0., 0., 0., 0., 0);
        app.frame();
    }
    (now(start) - before) / 4.
}

fn main() {
    let length: usize = std::env::args()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .unwrap_or(200_000);
    println!("{length} characters, milliseconds for: event + layout + picture");
    println!(
        "{:<28} {:>18} {:>18} {:>18} {:>18} {:>18} {:>18} {:>18} {:>6}",
        "", "letter", "backspace", "new line", "arrow", "select", "undo", "compose", "page"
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
                || TextEditor::new().with_value(text.as_str()),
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
            let field = || {
                let mut field = RichTextEditor::new();
                let blocks = blocks.clone();
                field.set_doc(Doc { blocks });
                field
            };
            run(&format!("RichTextEditor, {shape}"), field, |f| {
                let doc = f.doc();
                let middle = doc.pos_at(length / 2);
                f.editor_mut()
                    .set_selection(richtext::Selection::caret(middle));
            });
        }
    }
}
