//! Fields for answers that are not a line of text.
use super::stage::{Parts, Stage};
use rusty_gui::{
    CodeInput, CommandDial, DateRange, DateRangePicker, DialItem, NumberField, RangeSlider,
    SimpleDate, StarRating, TagInput, prelude::*,
};

fn day(month: u8, day: u8) -> SimpleDate {
    SimpleDate {
        year: 2026,
        month,
        day,
    }
}

/// People to invite; an address without an @ is marked.
pub fn tags() -> Box<dyn Widget> {
    Box::new(
        TagInput::new(["grace@example.com", "linus"])
            .with_identities(
                [IdentityToken::new("ada", "Ada Lovelace", "ada@example.com")
                    .with_avatar(Avatar::new("Ada Lovelace"))],
            )
            .with_label("Invite people")
            .with_edit_on_backspace(true)
            .with_tokenizer(recipient_tokens)
            .with_placeholder("Add an address")
            .with_suggestions([
                "alan@example.com",
                "barbara@example.com",
                "katherine@example.com",
                "margaret@example.com",
            ])
            .with_check(|tag| tag.contains('@')),
    )
}

/// A code that is checked as soon as it is whole. Only 246 810 is right.
pub struct Code {
    pub code: CodeInput,
    said: Text,
}
impl Parts for Code {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.code, &self.said]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.code, &mut self.said]
    }
}
pub fn code() -> Stage<Code> {
    let mut code = CodeInput::new(6).with_groups_of(3);
    code.set_code("246");
    let parts = Code {
        code,
        said: Text::new("The right code here is 246 810."),
    };
    let play = |s: &mut Code, _| {
        let Some(code) = s.code.take_completed() else {
            return false;
        };
        if code == "246810" {
            s.said = Text::new("Welcome back.");
        } else {
            s.code
                .set_error("This is not the right code. Try it again.");
        }
        true
    };
    Stage::new(parts, play, |_| false)
}

/// Stars to give, and the average of others.
pub struct Stars {
    pub mine: StarRating,
    others: StarRating,
}
impl Parts for Stars {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.mine, &self.others]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.mine, &mut self.others]
    }
}
pub fn stars() -> Stage<Stars> {
    let parts = Stars {
        mine: StarRating::new(3.5)
            .with_halves(true)
            .with_label("Your rating"),
        others: StarRating::new(4.3)
            .with_read_only(true)
            .with_label("Average rating")
            .with_note("4.3 from 1,284 people"),
    };
    Stage::new(parts, |_, _| false, |_| false)
}

/// A part and how many of it, and what they weigh together.
pub struct Amount {
    pub count: NumberField,
    weight: NumberField,
    said: Text,
}
impl Parts for Amount {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.count, &self.weight, &self.said]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.count, &mut self.weight, &mut self.said]
    }
}
impl Amount {
    fn sum(&self) -> Text {
        let sum = self.count.value() * self.weight.value();
        Text::new(format!("{sum:.1} kg together"))
    }
}
pub fn amount() -> Stage<Amount> {
    let mut parts = Amount {
        count: NumberField::new(1., 40., 6.)
            .with_unit("boxes")
            .with_label("Boxes"),
        weight: NumberField::new(0., 30., 2.5)
            .with_step(0.5)
            .with_unit("kg each")
            .with_label("Weight"),
        said: Text::new(""),
    };
    parts.said = parts.sum();
    let play = |s: &mut Amount, _| {
        let changed = s.count.take_changed().or(s.weight.take_changed());
        if changed.is_some() {
            s.said = s.sum();
        }
        changed.is_some()
    };
    Stage::new(parts, play, |_| false)
}

/// Prices from and to, above the number of offers at every price.
pub fn prices() -> Box<dyn Widget> {
    let offers = (0..36).map(|i| {
        let x = i as f32 / 35.;
        let hill = |at: f32, wide: f32| (-((x - at) / wide).powi(2)).exp();
        2. + 60. * hill(0.3, 0.13) + 26. * hill(0.62, 0.1) + (i * 7 % 5) as f32 * 1.6
    });
    Box::new(
        RangeSlider::new(0., 500., 90., 320.)
            .with_step(5.)
            .with_min_gap(20.)
            .with_label("Price")
            .with_format(|v| format!("${v:.0}"))
            .with_histogram(offers),
    )
}

/// Two months of days, with spans to take at once.
pub fn dates() -> Box<dyn Widget> {
    let picker = DateRangePicker::new()
        .with_today(day(5, 20))
        .with_label("Report")
        .with_limits(None, Some(day(6, 24)))
        .with_presets([
            ("Last 7 days", DateRange::new(day(5, 14), day(5, 20))),
            ("Last 30 days", DateRange::new(day(4, 21), day(5, 20))),
            ("This month", DateRange::new(day(5, 1), day(5, 31))),
            ("Last month", DateRange::new(day(4, 1), day(4, 30))),
        ])
        .with_range(DateRange::new(day(5, 14), day(6, 3)));
    Box::new(picker)
}

/// A card with commands around the pointer.
pub struct Dial {
    pub card: CommandDial<Card>,
    button: Button,
}
impl Parts for Dial {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.card, &self.button]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.card, &mut self.button]
    }
    fn front(&self) -> Option<usize> {
        self.card.is_open().then_some(0)
    }
    fn reaches(&self) -> bool {
        true
    }
}
fn picture(said: &str) -> Card {
    Card::new()
        .with_title("harbor-at-dusk.png")
        .with_subtitle(said)
}
/// The commands of a picture, clockwise from the top.
pub fn commands() -> [DialItem; 8] {
    [
        DialItem::new("copy", "Copy", IconName::Copy),
        DialItem::new("share", "Share", IconName::ExternalLink),
        DialItem::new("star", "Favorite", IconName::Star),
        DialItem::new("archive", "Archive", IconName::Archive),
        DialItem::new("delete", "Delete", IconName::Trash).danger(true),
        DialItem::new("info", "Details", IconName::Info),
        DialItem::new("edit", "Edit", IconName::Edit),
        DialItem::new("undo", "Restore", IconName::Refresh).disabled(true),
    ]
}
pub fn dial() -> Stage<Dial> {
    let parts = Dial {
        card: CommandDial::new(picture("Right click or hold a finger here."), commands()),
        button: Button::new("Open the commands").with_variant(ButtonVariant::Secondary),
    };
    let play = |s: &mut Dial, _| {
        if let Some(action) = s.card.take_action() {
            *s.card.child_mut() = picture(&format!("You chose \u{201c}{action}\u{201d}."));
            return true;
        }
        if s.button.was_clicked() {
            s.card.open();
            return true;
        }
        false
    };
    Stage::new(parts, play, |_| false)
}

/// Every sample by the name the example takes, in the order the gallery shows them.
#[allow(clippy::type_complexity)]
pub const SAMPLES: [(&str, fn() -> Box<dyn Widget>); 7] = [
    ("tag-input", tags),
    ("code-input", || Box::new(code())),
    ("number-field", || Box::new(amount())),
    ("star-rating", || Box::new(stars())),
    ("range-slider", prices),
    ("date-range-picker", dates),
    ("command-dial", || Box::new(dial())),
];
