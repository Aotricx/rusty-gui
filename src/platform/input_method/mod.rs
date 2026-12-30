//! Composed typing on X11: dead keys, compose sequences and the input methods for Chinese,
//! Japanese, Korean and other scripts.
//!
//! A pressed key goes to IBus or Fcitx first when one runs and a text field has the focus. What
//! the framework does not use goes through the compose table, and the rest is an ordinary key.
//! The framework draws its candidate window itself, at the caret this side reports.
//!
//! Other frameworks, which only speak the older XIM protocol, are not supported. A field with a
//! secret never reaches an input method.

mod bus;
mod compose;

use crate::{
    Event,
    input::{Composition, utf8_to_utf16},
};
use bus::{Client, Heard};
use compose::{Compose, Step};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// A framework that takes longer for a key has hung. The key then counts as not used by it.
const PATIENCE: Duration = Duration::from_secs(3);
/// Control, Alt and Super. Keys with them are commands and never part of a sequence.
const COMMAND: u32 = 4 | 8 | 64;

/// A key event as X reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Press {
    /// The X key symbol.
    pub symbol: u32,
    /// The X key code.
    pub code: u32,
    /// Modifiers and locks.
    pub state: u32,
    pub release: bool,
    pub time: u32,
    /// The text of the key, when Xlib or the layout knows one.
    pub text: Option<String>,
}

/// What the window has to do, in order.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Act {
    /// Give this event to the widgets.
    Event(Event),
    /// Handle the key like one without an input method.
    Key(Press),
}

/// Where typing goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Target {
    /// No text field has the focus.
    #[default]
    Nowhere,
    /// A text field with its caret on the screen, in pixels: x, y, width and height.
    Field([i32; 4]),
    /// A field whose text no input method may see.
    Secret,
}

/// A key offered to the framework, or one that has to wait for such a key.
struct Waiting {
    /// The call that has to be answered.
    serial: Option<u32>,
    press: Press,
    since: Instant,
}

struct Ready {
    compose: Option<Compose>,
    client: Option<Client>,
}

/// The typing of one process. Only the focused window uses it.
pub(super) struct Typing {
    wake: Arc<dyn Fn() + Send + Sync>,
    starting: Option<Receiver<Ready>>,
    client: Option<Client>,
    compose: Option<Compose>,
    composition: Composition,
    /// Leaving the field commits the composed text instead of dropping it.
    keep: bool,
    /// The composition was ended here. What the framework still says about it is old.
    quiet: bool,
    target: Target,
    queue: VecDeque<Waiting>,
    /// Pressed keys the widgets never saw, so they do not see the release either.
    hidden: Vec<u32>,
}

impl Typing {
    /// `wake` interrupts the event loop from any thread.
    pub(super) fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            wake,
            starting: None,
            client: None,
            compose: None,
            composition: Composition::default(),
            keep: false,
            quiet: false,
            target: Target::Nowhere,
            queue: VecDeque::new(),
            hidden: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(super) fn with_compose() -> Option<Self> {
        Some(Self {
            compose: Some(Compose::for_locale("en_US.UTF-8")?),
            ..Self::new(Arc::new(|| {}))
        })
    }

    #[cfg(test)]
    pub(super) fn preedit(&mut self, text: &str) -> Vec<Act> {
        let mut acts = Vec::new();
        self.heard(
            Heard::Preedit {
                text: text.to_owned(),
                caret: text.len(),
                keep: true,
            },
            &mut acts,
        );
        acts
    }

    /// Looks for a framework on a worker unless one is connected. `again` is how often to repeat
    /// it, once a second.
    pub(super) fn connect(&mut self, again: u32) {
        if self.client.is_some() || self.starting.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let wake = Arc::clone(&self.wake);
        let table = self.compose.is_none();
        // Without a thread the sender is dropped, which reads as "nothing found".
        let _ = std::thread::Builder::new()
            .name("rusty-gui-input-method".into())
            .spawn(move || {
                let compose = table.then(Compose::load).flatten();
                let mut client = Client::connect();
                for _ in 0..again {
                    if client.is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                    client = Client::connect();
                }
                let _ = tx.send(Ready { compose, client });
                wake();
            });
        self.starting = Some(rx);
    }

    /// The descriptor to poll and whether to poll it for writing too.
    pub(super) fn poll_fd(&self) -> Option<(i32, bool)> {
        self.client.as_ref().map(|c| (c.raw_fd(), c.wants_write()))
    }

    /// Whether knowing the caret is of any use.
    pub(super) fn wants_target(&self) -> bool {
        self.client.is_some()
    }

    /// How long the oldest key may still wait.
    pub(super) fn deadline(&self) -> Option<Duration> {
        self.queue
            .front()
            .map(|w| PATIENCE.saturating_sub(w.since.elapsed()))
    }

    /// Takes one key event.
    pub(super) fn key(&mut self, press: Press, acts: &mut Vec<Act>) {
        if matches!(self.target, Target::Field(_)) {
            if let Some(client) = self.client.as_mut() {
                match client.offer(&press) {
                    Ok(serial) => {
                        self.quiet = false;
                        self.wait(Some(serial), press);
                        return;
                    }
                    Err(_) => self.lose(acts),
                }
            }
        }
        if self.queue.is_empty() {
            self.plain(press, acts);
        } else {
            self.wait(None, press);
        }
    }

    fn wait(&mut self, serial: Option<u32>, press: Press) {
        self.queue.push_back(Waiting {
            serial,
            press,
            since: Instant::now(),
        });
    }

    /// Handles everything the framework said since the last call.
    pub(super) fn pump(&mut self, acts: &mut Vec<Act>) {
        if let Some(starting) = &self.starting {
            match starting.try_recv() {
                Ok(ready) => {
                    self.starting = None;
                    self.compose = self.compose.take().or(ready.compose);
                    self.adopt(ready.client);
                }
                Err(TryRecvError::Disconnected) => self.starting = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let Some(client) = self.client.as_mut() else {
            return;
        };
        let Ok(heard) = client.hear() else {
            return self.lose(acts);
        };
        for heard in heard {
            self.heard(heard, acts);
            if self.client.is_none() {
                return;
            }
        }
        if self.deadline().is_some_and(|left| left.is_zero()) {
            self.lose(acts);
        }
    }

    fn adopt(&mut self, client: Option<Client>) {
        self.client = client;
        let target = std::mem::take(&mut self.target);
        self.aim(target, &mut Vec::new());
    }

    /// The framework ended or hung. Nothing typed is lost, and it is looked for again.
    fn lose(&mut self, acts: &mut Vec<Act>) {
        self.client = None;
        acts.extend(self.composition.unmark().into_iter().map(Act::Event));
        for waiting in std::mem::take(&mut self.queue) {
            self.plain(waiting.press, acts);
        }
        self.connect(5);
    }

    fn cancel(&mut self, acts: &mut Vec<Act>) {
        acts.extend(self.composition.cancel().into_iter().map(Act::Event));
    }

    fn commit(&mut self, text: String, acts: &mut Vec<Act>) {
        if text.is_empty() {
            return self.cancel(acts);
        }
        let events = self.composition.insert(text, None);
        acts.extend(events.into_iter().map(Act::Event));
    }

    fn show(&mut self, text: String, caret: usize, acts: &mut Vec<Act>) {
        let selection = utf8_to_utf16(&text, caret..caret);
        let events = self.composition.mark(text, selection, None);
        acts.extend(events.into_iter().map(Act::Event));
    }

    fn heard(&mut self, heard: Heard, acts: &mut Vec<Act>) {
        match heard {
            Heard::Preedit { .. } | Heard::Commit(_) if self.quiet => {}
            Heard::Preedit { text, caret, keep } => {
                // A framework that clears its own empty text does not mean a pending accent.
                let ours = self.compose.as_ref().is_some_and(Compose::pending);
                if !(ours && text.is_empty()) {
                    self.keep = keep;
                    self.show(text, caret, acts);
                }
            }
            Heard::Commit(text) => self.commit(text, acts),
            Heard::Key(press) => acts.push(Act::Key(press)),
            Heard::Gone => self.lose(acts),
            Heard::Answer { serial, used } => {
                let Some(at) = self.queue.iter().position(|w| w.serial == Some(serial)) else {
                    return;
                };
                self.queue[at].serial = None;
                if used {
                    if let Some(waiting) = self.queue.remove(at) {
                        self.hide(&waiting.press);
                    }
                }
                while self.queue.front().is_some_and(|w| w.serial.is_none()) {
                    if let Some(waiting) = self.queue.pop_front() {
                        self.plain(waiting.press, acts);
                    }
                }
            }
        }
    }

    /// The widgets do not learn of this key.
    fn hide(&mut self, press: &Press) {
        self.hidden.retain(|code| *code != press.code);
        if !press.release {
            self.hidden.push(press.code);
        }
    }

    /// A key no framework used.
    fn plain(&mut self, press: Press, acts: &mut Vec<Act>) {
        if press.release {
            if self.hidden.contains(&press.code) {
                self.hide(&press);
            } else {
                acts.push(Act::Key(press));
            }
            return;
        }
        let Some(compose) = self.compose.as_mut() else {
            return acts.push(Act::Key(press));
        };
        if press.state & COMMAND != 0 {
            if compose.pending() {
                compose.reset();
                self.cancel(acts);
            }
            return acts.push(Act::Key(press));
        }
        let typed = press.text.as_deref().and_then(|text| text.chars().next());
        match compose.feed(press.symbol, typed.filter(|c| !c.is_control())) {
            Step::Pass => acts.push(Act::Key(press)),
            Step::Pending(text) => {
                self.hide(&press);
                if self.target != Target::Nowhere {
                    self.keep = false;
                    let caret = text.len();
                    self.show(text, caret, acts);
                }
            }
            Step::Done(text) => {
                self.hide(&press);
                self.commit(text, acts);
            }
            // Backspace and Escape take the accent back.
            Step::Broken(text) if !text.is_empty() && ![0xff08, 0xff1b].contains(&press.symbol) => {
                self.commit(text, acts);
                acts.push(Act::Key(press));
            }
            Step::Broken(_) => {
                self.hide(&press);
                self.cancel(acts);
            }
        }
    }

    /// Tells the framework where typing goes now.
    pub(super) fn aim(&mut self, target: Target, acts: &mut Vec<Act>) {
        if target == self.target {
            return;
        }
        let was = std::mem::replace(&mut self.target, target);
        let told = match (self.client.as_mut(), was, target) {
            (None, ..) => Ok(()),
            (Some(client), Target::Field(_), Target::Field(spot)) => client.place(spot),
            (Some(client), _, Target::Field(spot)) => {
                client.focus(true).and_then(|()| client.place(spot))
            }
            (Some(client), Target::Field(_), _) => client.focus(false),
            _ => Ok(()),
        };
        if told.is_err() {
            return self.lose(acts);
        }
        let field = |target| matches!(target, Target::Field(_));
        if field(was) && !field(target) {
            if let Some(compose) = self.compose.as_mut() {
                compose.reset();
            }
            self.cancel(acts);
        }
    }

    /// Ends the composition because the person goes elsewhere, with a click or to another window.
    /// Call it before the widgets learn of that, so the text stays where it was typed.
    pub(super) fn leave(&mut self, acts: &mut Vec<Act>) {
        if let Some(compose) = self.compose.as_mut() {
            compose.reset();
        }
        if self.composition.marked().is_none() {
            return;
        }
        if self.keep {
            acts.extend(self.composition.unmark().into_iter().map(Act::Event));
        } else {
            self.cancel(acts);
        }
        self.quiet = true;
        if self.client.as_mut().is_some_and(|c| c.reset().is_err()) {
            self.lose(acts);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::bus::{
        Framework,
        tests::{ibus_string, pair, say},
    };
    use super::*;
    use crate::{
        ImeEvent,
        platform::atspi_bus::{Connection, Message, Type, Value},
    };

    const FIELD: Target = Target::Field([10, 20, 1, 16]);

    fn typing() -> Typing {
        Typing::new(Arc::new(|| {}))
    }

    fn press(symbol: u32, code: u32) -> Press {
        Press {
            symbol,
            code,
            text: char::from_u32(symbol)
                .filter(|_| symbol < 0x80)
                .map(String::from),
            ..Press::default()
        }
    }

    /// The text a field would show and the keys it would get.
    fn told(acts: &mut Vec<Act>) -> Vec<String> {
        acts.drain(..)
            .map(|act| match act {
                Act::Event(Event::TextInput(text)) => format!("type {text}"),
                Act::Event(Event::Ime(ImeEvent::Preedit { text, .. })) => format!("show {text}"),
                Act::Event(Event::Ime(ImeEvent::Commit { text, .. })) => format!("commit {text}"),
                Act::Event(Event::Ime(other)) => format!("{other:?}"),
                Act::Event(other) => format!("{other:?}"),
                Act::Key(p) => format!("{} {}", if p.release { "up" } else { "key" }, p.symbol),
            })
            .collect()
    }

    /// The names of the calls the framework got, and the serials of the keys among them.
    fn asked(framework: &mut Connection) -> (Vec<String>, Vec<Message>) {
        framework.pump().expect("alive");
        let (mut names, mut keys) = (Vec::new(), Vec::new());
        while let Some(m) = framework.next_message() {
            let name = m.member.clone().unwrap_or_default();
            if name == "ProcessKeyEvent" {
                keys.push(m);
            } else {
                names.push(name);
            }
        }
        (names, keys)
    }

    fn answer(framework: &mut Connection, key: &Message, used: bool) {
        framework
            .send(Message::method_return(key, vec![Value::Bool(used)]))
            .expect("answer");
    }

    fn syllable(text: &str) -> Vec<Value> {
        vec![
            ibus_string(text),
            Value::UInt32(1),
            Value::Bool(true),
            Value::UInt32(1),
        ]
    }

    #[test]
    fn keys_reach_the_field_in_the_order_they_were_typed() {
        let (client, mut far) = pair(Framework::Ibus);
        let mut typing = typing();
        typing.client = Some(client);
        let mut acts = Vec::new();
        typing.aim(FIELD, &mut acts);
        for (symbol, code) in [(0x61, 38), (0x62, 56), (0x63, 54)] {
            typing.key(press(symbol, code), &mut acts);
        }
        let (names, keys) = asked(&mut far);
        assert_eq!(names, ["FocusIn", "SetCursorLocation"]);
        assert_eq!(told(&mut acts), [""; 0], "nothing before the answers");
        // The answers come out of order. The second key was used.
        answer(&mut far, &keys[1], true);
        answer(&mut far, &keys[2], false);
        typing.pump(&mut acts);
        assert_eq!(told(&mut acts), [""; 0]);
        answer(&mut far, &keys[0], false);
        typing.pump(&mut acts);
        assert_eq!(told(&mut acts), ["key 97", "key 99"]);
        // The field never saw the second key go down, so it does not see it go up.
        for (symbol, code) in [(0x62, 56), (0x63, 54)] {
            let up = Press {
                release: true,
                ..press(symbol, code)
            };
            typing.key(up, &mut acts);
        }
        for key in asked(&mut far).1 {
            answer(&mut far, &key, false);
        }
        typing.pump(&mut acts);
        assert_eq!(told(&mut acts), ["up 99"]);
    }

    #[test]
    fn a_click_keeps_the_syllable_and_ignores_its_echo() {
        let (client, mut far) = pair(Framework::Ibus);
        let mut typing = typing();
        typing.client = Some(client);
        let mut acts = Vec::new();
        typing.aim(FIELD, &mut acts);
        let client = typing.client.as_ref().expect("client");
        say(
            &mut far,
            client,
            "UpdatePreeditTextWithMode",
            syllable("한"),
        );
        typing.pump(&mut acts);
        assert_eq!(told(&mut acts), ["Start", "show 한"]);
        typing.leave(&mut acts);
        assert_eq!(told(&mut acts), ["commit 한", "End"]);
        assert!(asked(&mut far).0.contains(&"Reset".to_owned()));
        // An engine that commits on reset must not type it a second time.
        let client = typing.client.as_ref().expect("client");
        say(&mut far, client, "CommitText", vec![ibus_string("한")]);
        typing.pump(&mut acts);
        assert_eq!(told(&mut acts), [""; 0]);
        // The next key starts anew.
        typing.key(press(0x61, 38), &mut acts);
        let client = typing.client.as_ref().expect("client");
        say(&mut far, client, "CommitText", vec![ibus_string("ㅁ")]);
        typing.pump(&mut acts);
        assert_eq!(told(&mut acts), ["type ㅁ"]);
    }

    #[test]
    fn no_key_is_lost_when_the_input_method_ends() {
        let (client, mut far) = pair(Framework::Fcitx);
        let mut typing = typing();
        typing.client = Some(client);
        // Looking for another one would leave the test.
        typing.starting = Some(mpsc::channel().1);
        let mut acts = Vec::new();
        typing.aim(FIELD, &mut acts);
        typing.key(press(0x61, 38), &mut acts);
        assert_eq!(told(&mut acts), [""; 0]);
        let client = typing.client.as_ref().expect("client");
        let parts = Type::Struct(vec![Type::String, Type::Int32]);
        let half = Value::Struct(vec![Value::string("녕"), Value::Int32(0)]);
        let half = vec![Value::Array(parts, vec![half]), Value::Int32(3)];
        say(&mut far, client, "UpdateFormattedPreedit", half);
        typing.pump(&mut acts);
        assert_eq!(told(&mut acts), ["Start", "show 녕"]);
        drop(far);
        typing.pump(&mut acts);
        assert_eq!(told(&mut acts), ["commit 녕", "End", "key 97"]);
        typing.key(press(0x62, 56), &mut acts);
        assert_eq!(told(&mut acts), ["key 98"]);
    }

    #[test]
    fn a_secret_never_reaches_the_input_method() {
        let (client, mut far) = pair(Framework::Ibus);
        let mut typing = typing();
        typing.client = Some(client);
        let mut acts = Vec::new();
        typing.aim(Target::Secret, &mut acts);
        typing.key(press(0x61, 38), &mut acts);
        assert_eq!(told(&mut acts), ["key 97"]);
        let (names, keys) = asked(&mut far);
        assert!(names.is_empty() && keys.is_empty(), "{names:?}");
    }

    #[test]
    fn an_accent_shows_in_place_until_its_letter_comes() {
        let mut typing = typing();
        // Only a computer without a desktop has no compose tables.
        let Some(compose) = Compose::for_locale("en_US.UTF-8") else {
            return;
        };
        typing.compose = Some(compose);
        let mut acts = Vec::new();
        typing.aim(FIELD, &mut acts);
        let acute = |release| Press {
            release,
            ..press(0xfe51, 48)
        };
        typing.key(acute(false), &mut acts);
        typing.key(acute(true), &mut acts);
        assert_eq!(told(&mut acts), ["Start", "show ´"]);
        typing.key(press(0x65, 26), &mut acts);
        assert_eq!(told(&mut acts), ["commit é", "End"]);
        // An accent that fits nothing stays, and Backspace takes one back.
        typing.key(acute(false), &mut acts);
        typing.key(press(0x71, 24), &mut acts);
        assert_eq!(
            told(&mut acts),
            ["Start", "show ´", "commit ´", "End", "key 113"]
        );
        typing.key(acute(false), &mut acts);
        typing.key(press(0xff08, 22), &mut acts);
        assert_eq!(told(&mut acts), ["Start", "show ´", "Cancel"]);
    }
}
