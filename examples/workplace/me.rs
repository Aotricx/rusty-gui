//! The person who uses the app: photo, how others see them, and the way to settings and help.
use super::{chat::status, data::*, parts::*, pictures::picture, settings::Appearance};
use rusty_gui::{prelude::*, scene::ImageData};
use std::sync::Arc;

/// How a person can be shown, and what that means for others.
const SEEN: [(&str, Presence, &str); 3] = [
    ("Available", Presence::Here, "Others see that you are here."),
    (
        "In a meeting",
        Presence::Busy,
        "Others see that an answer can take longer. Alerts wait.",
    ),
    (
        "Look offline",
        Presence::Offline,
        "Others see you as offline. Messages still arrive.",
    ),
];
const ROWS: [&str; 8] = [
    "switch", "theme", "themes", "online", "settings", "accounts", "updates", "help",
];
/// A photo is kept this large, enough for the largest face on a sharp screen.
const SIDE: u32 = 192;

impl Data {
    /// The face of a person, with the photo if there is one.
    pub fn face(&self, name: &str) -> Avatar {
        let photo = self.people.iter().find(|p| p.name == name);
        let mut face = Avatar::new(name);
        face.set_image(photo.and_then(|p| p.photo.clone()));
        face
    }
    /// How the person who uses the app is shown at the moment.
    fn seen(&self) -> Presence {
        if self.online {
            self.me().presence
        } else {
            Presence::Offline
        }
    }
    fn set_photo(&mut self, photo: Option<Arc<ImageData>>) -> u64 {
        let was = std::mem::replace(&mut self.people[ME].photo, photo);
        self.undoable(move |data| data.people[ME].photo = was)
    }
}

/// A square out of a picture. `along` tells which part of its longer side, from 0 to 1.
fn square(image: &ImageData, along: f32) -> Option<Arc<ImageData>> {
    let (w, h) = (image.width(), image.height());
    let side = w.min(h);
    let left = ((w - side) as f32 * along) as u32;
    let top = ((h - side) as f32 * along) as u32;
    let out = side.min(SIDE);
    let mut rgba = Vec::with_capacity((out * out * 4) as usize);
    for y in 0..out {
        for x in 0..out {
            // The mean of what falls on one pixel, so that thin lines do not break.
            let span = |i: u32| {
                (
                    i * side / out,
                    ((i + 1) * side / out).max(i * side / out + 1),
                )
            };
            let ((x0, x1), (y0, y1)) = (span(x), span(y));
            let mut sum = [0_u32; 4];
            for v in top + y0..top + y1 {
                for u in left + x0..left + x1 {
                    let at = ((v * w + u) * 4) as usize;
                    for (s, b) in sum.iter_mut().zip(&image.rgba()[at..at + 4]) {
                        *s += u32::from(*b);
                    }
                }
            }
            let n = (x1 - x0) * (y1 - y0);
            rgba.extend(sum.map(|s| (s / n) as u8));
        }
    }
    ImageData::new(out, out, rgba).map(Arc::new)
}

/// Choosing a photo among the pictures in Files.
struct Photo {
    pictures: Vec<usize>,
    which: Shared<PickList>,
    along: Shared<Slider>,
    look: Slot,
    shown: Option<(usize, f32)>,
    chosen: Option<Arc<ImageData>>,
}
impl Photo {
    fn open(root: &mut Root, desk: &Desk) -> Option<Self> {
        let s = space();
        let data = desk.store.borrow();
        let (names, pictures): (Vec<_>, Vec<_>) = data
            .files
            .iter()
            .filter_map(|f| match f.what {
                Stored::Picture(which) => Some((f.name.clone(), which)),
                _ => None,
            })
            .unzip();
        if pictures.is_empty() {
            desk.trouble("Put a picture into Files first.");
            return None;
        }
        let mut which = PickList::new(names).with_label("Picture");
        which.set_selected(0);
        let mut photo = Self {
            pictures,
            which: shared(which),
            along: shared(Slider::new(0., 100., 50.).with_label("Part of the picture")),
            look: slot(Space::fill()),
            shown: None,
            chosen: None,
        };
        photo.refresh();
        let mut middle = Container::new(photo.look.clone());
        middle.spec.align_x = Alignment::Center;
        let page = Column::new()
            .with_gap(s.s4)
            .push_sized(middle, rest())
            .push_sized(
                FormRow::new("Picture", photo.which.clone()).with_label_above(),
                rest(),
            )
            .push_sized(
                FormRow::new("Part of the picture", photo.along.clone()).with_label_above(),
                rest(),
            );
        let dialog = Dialog::new("Your photo")
            .with_size(DialogSize::Sm)
            .with_actions("Cancel", "Use photo")
            .with_form(page, Some(photo.which.id()));
        root.show("photo", dialog);
        Some(photo)
    }
    fn refresh(&mut self) {
        let which = self.which.borrow().selected().unwrap_or(0);
        let now = (which, self.along.borrow().value());
        if self.shown == Some(now) {
            return;
        }
        self.shown = Some(now);
        self.chosen = square(&picture(self.pictures[which]), now.1 / 100.);
        if let Some(image) = &self.chosen {
            let side = space().s8 * 5.;
            let look = Image::new(image.clone())
                .with_alt("Your new photo")
                .with_radii(CornerRadii::all(side / 2.));
            put(&self.look, sized(look, side));
        }
    }
}
fn sized(widget: impl Widget + 'static, side: f32) -> impl Widget + 'static {
    Row::new().push_sized(widget, Sizing::fixed(side, side))
}

pub struct Me {
    desk: Desk,
    /// The face in the rail.
    pub button: Shared<IconButton>,
    face: Slot,
    lines: Shared<Text>,
    meaning: Shared<Text>,
    seen: Shared<PickList>,
    change: Shared<Button>,
    remove: Shared<Button>,
    rows: Shared<List>,
    pub switch_profile: bool,
    open: bool,
    photo: Option<Photo>,
    dark: Option<bool>,
}
impl Me {
    pub fn new(desk: Desk) -> Self {
        let quiet = |name| shared(Button::new(name).with_variant(ButtonVariant::Secondary));
        let face = IconButton::new(IconName::Person, "Your account");
        let face = face.with_variant(IconButtonVariant::Ghost);
        let note = || shared(Text::new("").tone(Tone::Neutral));
        Self {
            desk,
            button: shared(face),
            face: slot(Space::fixed(0., 0.)),
            lines: note(),
            meaning: note(),
            seen: shared(PickList::new(SEEN.map(|s| s.0)).with_label("Shown to others as")),
            change: quiet("Change photo"),
            remove: quiet("Remove photo"),
            rows: shared(
                List::new(vec![])
                    .with_label("Your account")
                    .with_variant(ListVariant::Plain),
            ),
            switch_profile: false,
            open: false,
            photo: None,
            dark: None,
        }
    }

    pub fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let me = data.me();
        let face = || data.face(me.name).with_status(status(data.seen()));
        self.button.borrow_mut().set_avatar(face());
        put(&self.face, face().with_size(AvatarSize::Lg));
        self.lines.borrow_mut().set_text(me.mail);
        let at = SEEN.iter().position(|s| s.1 == me.presence);
        let mut seen = self.seen.borrow_mut();
        if !seen.is_open() && at.is_some_and(|at| seen.selected() != Some(at)) {
            seen.set_selected(at.unwrap_or(0));
        }
        let meaning = match at {
            _ if !data.online => "You work offline. Messages wait until you go online.",
            Some(at) => SEEN[at].2,
            None => "Others see that you were not here for a while.",
        };
        self.meaning.borrow_mut().set_text(meaning);
        self.remove.borrow_mut().set_disabled(me.photo.is_none());
        let theme = if self.dark == Some(true) {
            "Dark"
        } else {
            "Light"
        };
        let online = if data.online {
            "Work offline"
        } else {
            "Go online"
        };
        let switch = if data.private {
            "Switch to Work"
        } else {
            "Switch to Private"
        };
        let rows = [
            (switch, "", IconName::Person),
            ("Theme", theme, IconName::Moon),
            ("All themes", "", IconName::Palette),
            (online, "", IconName::Link),
            ("Settings", "", IconName::Settings),
            ("Accounts", "", IconName::People),
            ("Updates", "", IconName::Refresh),
            ("Help", "", IconName::Info),
        ];
        let mut list = self.rows.borrow_mut();
        list.set_items(
            ROWS.iter()
                .zip(&rows)
                .map(|(key, r)| ListRowItem::new(*key, r.0).with_meta(r.1))
                .collect(),
        );
        for (key, (_, _, icon)) in ROWS.iter().zip(rows) {
            list.set_row_icon(key, icon);
        }
    }

    /// Next to the face in the rail, or as a sheet on a phone.
    pub fn show(&mut self, root: &mut Root) {
        let s = space();
        let name = self.desk.store.borrow().me().name;
        let words = Column::new()
            .with_gap(s.s2)
            .push_sized(self.lines.clone(), rest())
            .push_sized(
                WrapRow::new()
                    .with_gap(s.s2)
                    .push(self.change.clone())
                    .push(self.remove.clone()),
                rest(),
            );
        let head = Row::new()
            .with_gap(s.s4)
            .push(self.face.clone())
            .push_sized(words, rest());
        let seen = Column::new()
            .with_gap(s.s1)
            .push_sized(
                FormRow::new("Shown to others as", self.seen.clone()),
                rest(),
            )
            .push_sized(self.meaning.clone(), rest());
        let page = Column::new()
            .with_gap(s.s4)
            .push_sized(head, rest())
            .push_sized(seen, rest())
            .push_sized(Rule::horizontal(), rest())
            .push_sized(self.rows.clone(), rest());
        let dialog = Dialog::new(name)
            .with_size(DialogSize::Sm)
            .with_fitted_content(page, Some(self.seen.id()))
            .beside(self.button.borrow().bounds());
        root.show("me", dialog);
        self.open = true;
    }

    pub fn react(&mut self, root: &mut Root, look: &Appearance) {
        let dark = Appearance::mode(root) == ThemeMode::Dark;
        if self.dark != Some(dark) {
            self.dark = Some(dark);
            self.refresh();
        }
        if self.button.borrow_mut().was_clicked() {
            self.show(root);
        }
        if let Some(photo) = &mut self.photo {
            photo.refresh();
            if let Some(answer) = root.take_answer("photo") {
                if answer == DialogResult::Confirmed {
                    let undo = self.desk.store.borrow_mut().set_photo(photo.chosen.take());
                    self.desk.say("Photo changed", Some(undo));
                }
                self.photo = None;
                root.close_dialog();
            }
            return;
        }
        if !self.open {
            return;
        }
        if root.take_answer("me").is_some() || !root.is_dialog_open() {
            self.open = false;
            return;
        }
        if let Some(at) = self.seen.borrow_mut().take_changed() {
            let mut data = self.desk.store.borrow_mut();
            data.people[ME].presence = SEEN[at].1;
            data.changed();
        }
        if self.change.borrow_mut().was_clicked() {
            self.open = false;
            self.photo = Photo::open(root, &self.desk);
            return;
        }
        if self.remove.borrow_mut().was_clicked() {
            let undo = self.desk.store.borrow_mut().set_photo(None);
            self.desk.say("Photo removed", Some(undo));
        }
        let row = self.rows.borrow_mut().was_activated();
        let row = row.then(|| self.rows.borrow().selected_index()).flatten();
        let to = match row.and_then(|i| ROWS.get(i)).copied() {
            Some("switch") => {
                self.open = false;
                root.close_dialog();
                self.switch_profile = true;
                return;
            }
            Some("theme") => return look.toggle(root),
            Some("online") => {
                let mut data = self.desk.store.borrow_mut();
                let online = !data.online;
                return data.set_online(online);
            }
            Some("themes") => Target::Page("themes", 0),
            Some("settings") => Target::Place("settings"),
            Some("accounts") => Target::Page("accounts", 0),
            Some("updates") => Target::Page("updates", 0),
            Some("help") => Target::Page("help", 0),
            _ => return,
        };
        self.open = false;
        root.close_dialog();
        self.desk.go(to);
    }
}
