//! A computer far away, as far as a sample needs one: it answers a few words and keeps no secrets.
use super::parts::{Place, watch};
use rusty_gui::prelude::*;

const PROMPT: &str = "\x1b[1;36m~/atlas\x1b[0m $ ";

#[derive(Default)]
struct Shell {
    line: String,
    past: Vec<String>,
    at: usize,
    /// What an arrow has sent so far.
    escape: String,
}
impl Shell {
    fn answer(&mut self) -> String {
        let line = std::mem::take(&mut self.line);
        let words = line.trim();
        if !words.is_empty() {
            self.past.push(words.to_owned());
        }
        self.at = self.past.len();
        let (word, rest) = words.split_once(' ').unwrap_or((words, ""));
        let said = match word {
            "" => String::new(),
            "ls" => {
                "\x1b[1;34mdocs\x1b[0m   \x1b[1;34msrc\x1b[0m   notes.md   README.md\r\n".into()
            }
            "echo" => format!("{rest}\r\n"),
            "test" => "running 3 tests\r\n\
                 wrap_lines     \x1b[32mok\x1b[0m\r\n\
                 align_columns  \x1b[32mok\x1b[0m\r\n\
                 compose_frame  \x1b[32mok\x1b[0m\r\n\
                 \x1b[1;32mAll passed\x1b[0m\r\n"
                .into(),
            "count" => (1..=200).map(|n| format!("line {n}\r\n")).collect(),
            "clear" => "\x1b[H\x1b[2J".into(),
            "help" => "ls, echo, test, count, clear\r\n".into(),
            other => format!("{other}: not known here, try help\r\n"),
        };
        format!("\r\n{said}{PROMPT}")
    }
    fn show(&mut self, line: String) -> String {
        self.line = line;
        format!("\r\x1b[K{PROMPT}{}", self.line)
    }
    fn typed(&mut self, c: char) -> String {
        if !self.escape.is_empty() {
            self.escape.push(c);
            let arrow = match self.escape.as_str() {
                "\x1b[" => return String::new(),
                "\x1b[A" => self.at.checked_sub(1),
                "\x1b[B" => Some((self.at + 1).min(self.past.len())),
                _ => None,
            };
            self.escape.clear();
            return arrow.map_or_else(String::new, |at| {
                self.at = at;
                let line = self.past.get(at).cloned().unwrap_or_default();
                self.show(line)
            });
        }
        match c {
            '\r' | '\n' => self.answer(),
            '\x03' => {
                self.line.clear();
                format!("^C\r\n{PROMPT}")
            }
            '\x7f' | '\x08' if self.line.pop().is_some() => "\x08\x1b[K".into(),
            '\t' => {
                let more = ["ls", "echo", "test", "count", "clear", "help"];
                let line = self.line.clone();
                let found = more
                    .iter()
                    .find(|w| w.starts_with(&line) && !line.is_empty());
                found.map_or_else(String::new, |w| self.show(format!("{w} ")))
            }
            '\x1b' => {
                self.escape.push(c);
                String::new()
            }
            c if !c.is_control() => {
                self.line.push(c);
                c.into()
            }
            _ => String::new(),
        }
    }
}

/// The computer at home, with the keys a phone does not have.
pub fn computer() -> impl Widget {
    let mut terminal = Terminal::new();
    let hello = "\x1b[2mA pretend computer. Type help.\x1b[0m\r\n";
    terminal.feed_bytes(format!("{hello}{PROMPT}").as_bytes());
    let mut shell = Shell::default();
    let answers = watch(KeyBar::terminal(terminal), move |bar, _, _| {
        let sent = bar.child.take_input();
        if sent.is_empty() {
            return EventResponse::IGNORED;
        }
        let said: String = String::from_utf8_lossy(&sent)
            .chars()
            .map(|c| shell.typed(c))
            .collect();
        bar.child.feed_bytes(said.as_bytes());
        EventResponse::HANDLED_REPAINT
    });
    Place::new("Terminal", answers)
}
