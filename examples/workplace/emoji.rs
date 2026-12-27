//! Emoji by name, to write one at the caret or to answer a message with it.
use super::parts::*;
use rusty_gui::prelude::*;

const FACES: &str = "Faces";
const HANDS: &str = "Hands";
const THINGS: &str = "Things";
const GROUPS: [&str; 4] = ["Recent", FACES, HANDS, THINGS];
/// The sign, its name, its group, and other words people look for.
const ALL: &[(&str, &str, &str, &str)] = &[
    ("😀", "Grinning", FACES, "happy smile"),
    ("😄", "Laughing", FACES, "happy joy"),
    ("😂", "Tears of joy", FACES, "funny laugh"),
    ("🙂", "Smile", FACES, "happy"),
    ("😉", "Wink", FACES, "joke"),
    ("😊", "Warm smile", FACES, "blush thanks"),
    ("😍", "Heart eyes", FACES, "love"),
    ("😎", "Sunglasses", FACES, "cool"),
    ("🤔", "Thinking", FACES, "hmm question"),
    ("😅", "Relieved", FACES, "sweat phew"),
    ("😮", "Surprised", FACES, "wow"),
    ("😴", "Asleep", FACES, "tired night"),
    ("😢", "Sad", FACES, "cry"),
    ("😬", "Grimace", FACES, "oops"),
    ("🥳", "Party face", FACES, "birthday"),
    ("🤯", "Mind blown", FACES, "wow"),
    ("👍", "Thumbs up", HANDS, "yes ok good"),
    ("👎", "Thumbs down", HANDS, "no bad"),
    ("👏", "Clapping", HANDS, "bravo applause"),
    ("🙌", "Raised hands", HANDS, "hooray"),
    ("🙏", "Folded hands", HANDS, "thanks please"),
    ("👋", "Waving", HANDS, "hello bye"),
    ("👌", "Fine", HANDS, "ok perfect"),
    ("🤝", "Handshake", HANDS, "deal agreed"),
    ("💪", "Strong", HANDS, "power"),
    ("👀", "Eyes", HANDS, "look seen"),
    ("❤️", "Heart", THINGS, "love red"),
    ("🎉", "Celebration", THINGS, "party hooray"),
    ("🔥", "Fire", THINGS, "hot great"),
    ("⭐", "Star", THINGS, "favourite"),
    ("✅", "Done", THINGS, "check yes"),
    ("❌", "Cross", THINGS, "no wrong"),
    ("⚠️", "Warning", THINGS, "careful"),
    ("💡", "Idea", THINGS, "lamp light"),
    ("📌", "Pin", THINGS, "important"),
    ("📅", "Calendar", THINGS, "date meeting"),
    ("☕", "Coffee", THINGS, "break tea"),
    ("🍰", "Cake", THINGS, "birthday"),
    ("🌊", "Wave", THINGS, "sea water"),
    ("🚢", "Ship", THINGS, "boat sea"),
    ("🐳", "Whale", THINGS, "sea animal"),
    ("🔔", "Bell", THINGS, "alert"),
    ("🎨", "Palette", THINGS, "art colour"),
    ("🚀", "Rocket", THINGS, "launch start"),
];

/// What the chosen emoji is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Write,
    React(u64),
}
pub struct Picker {
    grid: Shared<SymbolGrid>,
    group: Shared<SegmentedControl>,
    shown: Option<usize>,
    searching: bool,
    purpose: Purpose,
}
impl Picker {
    pub fn open(root: &mut Root, purpose: Purpose, recent: &[String]) -> Self {
        let s = space();
        let mut grid = SymbolGrid::new(ALL.iter().map(|(glyph, name, group, other)| {
            SymbolItem::new(*glyph, *glyph, *name, *group).with_aliases(other.split(' '))
        }));
        grid.set_recent(recent);
        let first = if recent.is_empty() { FACES } else { "Recent" };
        let group = SegmentedControl::new(GROUPS.map(|n| SegmentOption::new(n, n)).into())
            .with_selected(first);
        let mut picker = Self {
            grid: shared(grid),
            group: shared(group),
            shown: None,
            searching: false,
            purpose,
        };
        picker.show();
        let body = Column::new()
            .with_gap(s.s3)
            .push_sized(picker.group.clone(), rest())
            .push_sized(Scrollable::new(picker.grid.clone()), Sizing::fill());
        let title = match purpose {
            Purpose::Write => "Add an emoji",
            Purpose::React(_) => "React with",
        };
        let dialog = Dialog::new(title)
            .with_size(DialogSize::Sm)
            .with_body_height(s.s8 * 11.)
            .with_content(body, Some(picker.grid.id()));
        root.show("emoji", dialog);
        picker
    }
    /// The words that are searched look through all groups.
    fn show(&mut self) {
        let group = self.group.borrow();
        let chosen = GROUPS.iter().position(|g| Some(*g) == group.selected());
        let mut grid = self.grid.borrow_mut();
        let searching = !grid.query().is_empty();
        if chosen == self.shown && searching == self.searching {
            return;
        }
        (self.shown, self.searching) = (chosen, searching);
        match chosen {
            _ if searching => grid.set_group(None),
            Some(0) => grid.show_recent(),
            Some(1) => grid.set_group(Some(FACES)),
            Some(2) => grid.set_group(Some(HANDS)),
            _ => grid.set_group(Some(THINGS)),
        }
    }
    /// The emoji that was chosen, once. The dialog is closed then.
    pub fn react(picker: &mut Option<Self>, root: &mut Root) -> Option<(Purpose, String)> {
        let open = picker.as_mut()?;
        if root.take_answer("emoji").is_some() || !root.is_dialog_open() {
            *picker = None;
            return None;
        }
        open.show();
        let sign = open.grid.borrow_mut().take_picked()?;
        let purpose = open.purpose;
        root.close_dialog();
        *picker = None;
        Some((purpose, sign))
    }
}
/// Puts the last used one first.
pub fn remember(recent: &mut Vec<String>, sign: &str) {
    recent.retain(|s| s != sign);
    recent.insert(0, sign.into());
    recent.truncate(16);
}
/// Whether a message is only a few emoji, which are shown large.
pub fn only(text: &str) -> bool {
    let text = text.trim();
    let sign = |c: char| matches!(c, '\u{1F000}'..='\u{1FAFF}' | '\u{2600}'..='\u{27BF}' | '\u{2B00}'..='\u{2BFF}' | '\u{FE0F}' | '\u{200D}' | ' ');
    !text.is_empty() && text.chars().count() <= 12 && text.chars().all(sign)
}
