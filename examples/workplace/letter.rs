//! What a mail says: its text, the pictures it wants to load, and links in one that is written.
use super::{data::*, parts::*, pictures::picture};
use rusty_gui::{
    markdown::{self, Document},
    prelude::*,
    richtext::{Pos, Selection},
    untrusted::{display_host, is_safe_link},
    widgets::{
        Image,
        email::{BodyPart, ImageReference, body_parts},
    },
};

use rusty_gui::scene::ImageData;
use std::{cell::RefCell, collections::BTreeMap, sync::Arc};

/// Only the reader, after checking the sender, may look up a picture.
/// Remember missing images too, so reflow doesn't keep requesting them.
#[derive(Default)]
pub struct PictureCache(RefCell<BTreeMap<String, Option<Arc<ImageData>>>>);

impl PictureCache {
    fn load(&self, url: &str) -> Option<Arc<ImageData>> {
        self.0
            .borrow_mut()
            .entry(url.to_owned())
            .or_insert_with(|| from_the_web(url).map(picture))
            .clone()
    }
    pub fn summary(&self) -> String {
        let entries = self.0.borrow();
        let count = entries.values().flatten().count();
        let bytes = entries
            .values()
            .flatten()
            .map(|image| image.size_bytes() as u64)
            .sum();
        let mut text = match count {
            0 => "No pictures cached".to_owned(),
            1 => format!("1 picture · {}", size(bytes)),
            _ => format!("{count} pictures · {}", size(bytes)),
        };
        let failed = entries.len() - count;
        if failed > 0 {
            text.push_str(&format!(" · {failed} failed"));
        }
        text
    }
    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }
}
impl Data {
    pub fn clear_picture_cache(&mut self) {
        self.picture_cache.0.get_mut().clear();
        self.changed();
    }
}

/// The body of a mail. A picture from outside tells its sender that the mail was read, so it is
/// only loaded for those a person allows it.
pub struct Letter {
    pub words: Vec<Shared<MarkdownView>>,
    /// Asks about the pictures, while some are missing.
    missing: Option<(Shared<Button>, Shared<Button>)>,
}
impl Letter {
    pub fn new(
        mail: &Mail,
        pictures: bool,
        cache: &PictureCache,
        reading: Option<&Theme>,
    ) -> (Self, impl Widget + 'static) {
        let s = space();
        let mut page = Column::new().with_gap(s.s3);
        let mut letter = Self {
            words: vec![],
            missing: None,
        };
        let parts = match mail.html {
            Some(html) => body_parts(html),
            None => {
                let words = markdown::parse_as(&mail.body, markdown::Flavor::Message);
                vec![BodyPart::Text(words)]
            }
        };
        let from_outside = |p: &BodyPart| {
            matches!(
                p,
                BodyPart::Image {
                    source: ImageReference::Web(_),
                    ..
                }
            )
        };
        if !pictures && parts.iter().any(from_outside) {
            let button = |name: &str, variant| shared(Button::new(name).with_variant(variant));
            let once = button("Show pictures", ButtonVariant::Secondary);
            let always = format!("Always from {}", mail.from.0);
            let always = button(&always, ButtonVariant::Ghost);
            let notice = Notice::new(
                "Pictures are not loaded",
                "Loading them tells the sender that you read this mail.",
            );
            let choices = WrapRow::new().with_gap(s.s2);
            let choices = choices.push(once.clone()).push(always.clone());
            page = page.push_sized(notice, rest()).push_sized(choices, rest());
            letter.missing = Some((once, always));
        }
        for part in parts {
            match part {
                BodyPart::Text(words) => {
                    let words = letter.text(words);
                    page = if let Some(theme) = reading {
                        page.push_sized(Themer::new(words, theme.clone()), rest())
                    } else {
                        page.push_sized(words, rest())
                    };
                }
                BodyPart::Image { source, alt } => {
                    let shown = match &source {
                        ImageReference::Web(url) if pictures => cache.load(url),
                        _ => None,
                    };
                    page = match shown {
                        Some(image) => {
                            let image = Image::new(image).with_alt(alt);
                            let radii = CornerRadii::all(space().s2);
                            page.push_sized(image.with_radii(radii), rest())
                        }
                        None => {
                            let row = Row::new().with_gap(s.s2);
                            let row = row.push(Icon::new(IconName::Picture));
                            let words = if pictures && matches!(source, ImageReference::Web(_)) {
                                format!("{alt} · Picture unavailable")
                            } else {
                                alt
                            };
                            let words = Text::new(words).tone(Tone::Neutral);
                            page.push_sized(row.push_sized(words, Sizing::fill()), rest())
                        }
                    };
                }
                BodyPart::QuoteStart | BodyPart::QuoteEnd => {}
                BodyPart::Omitted => {
                    let words = Text::new("The rest of this mail is left out.");
                    page = page.push_sized(words.tone(Tone::Neutral), rest());
                }
            }
        }
        (letter, page)
    }
    fn text(&mut self, words: Document) -> Shared<MarkdownView> {
        let view = shared(MarkdownView::from_document(words).with_natural_size(true));
        self.words.push(view.clone());
        view
    }
    /// Whether the pictures are asked for now, and whether for all mails of this sender.
    pub fn take_pictures(&self) -> Option<bool> {
        let (once, always) = self.missing.as_ref()?;
        if always.borrow_mut().was_clicked() {
            return Some(true);
        }
        once.borrow_mut().was_clicked().then_some(false)
    }
}

/// Stands for the web: one picture is there.
fn from_the_web(url: &str) -> Option<usize> {
    url.ends_with("/room-3-with-lamps.png").then_some(1)
}

/// The dialog for the address of a link in a mail that is written.
pub struct LinkForm {
    /// The words of a link where nothing is selected.
    words: Option<Shared<TextBox>>,
    address: Shared<TextBox>,
    row: Shared<FormRow<Shared<TextBox>>>,
    body: Shared<FormattedEditor>,
    /// A link that is changed, which an empty address takes away.
    old: bool,
}
impl LinkForm {
    pub fn open(desk: &Desk, body: &Shared<FormattedEditor>) -> Self {
        let s = space();
        let text = body.borrow();
        let text = text.editor().editor();
        let old = text.link_at_caret();
        let words = old.is_none() && text.selection().is_collapsed();
        let words = words.then(|| shared(TextBox::new()));
        let address = TextBox::new()
            .with_value(old.as_deref().unwrap_or_default())
            .with_placeholder("example.com/page");
        let address = shared(address);
        let mut row = FormRow::new("Address", address.clone()).with_label_above();
        if old.is_some() {
            row = row.with_description("Clear the address to take the link away.");
        }
        let row = shared(row);
        let mut form = Column::new().with_gap(s.s4);
        if let Some(words) = &words {
            form = form.push(FormRow::new("Text", words.clone()).with_label_above());
        }
        let first = words.as_ref().map_or(address.id(), |w| w.id());
        let title = if old.is_some() {
            "Change the link"
        } else {
            "Add a link"
        };
        let dialog = Dialog::new(title).with_actions("Cancel", "Save");
        desk.ask(
            "link",
            dialog.with_form(form.push(row.clone()), Some(first)),
        );
        Self {
            words,
            address,
            row,
            body: body.clone(),
            old: old.is_some(),
        }
    }
    pub fn react(asking: &mut Option<Self>, root: &mut Root) {
        let Some(open) = asking else { return };
        let sent = open.address.borrow_mut().was_submitted();
        match root.take_answer("link") {
            Some(DialogResult::Confirmed) => {}
            None if sent => {}
            None => return,
            Some(_) => {
                *asking = None;
                return root.close_dialog();
            }
        }
        let typed = open.address.borrow().value().trim().to_owned();
        let url = match address(&typed) {
            Some(url) => Some(url),
            None if typed.is_empty() && open.old => None,
            None => {
                open.address.borrow_mut().set_error(true);
                let mut row = open.row.borrow_mut();
                row.set_error("Enter a web or mail address, such as example.com.");
                return root.repaint();
            }
        };
        let words = open
            .words
            .as_ref()
            .map(|w| w.borrow().value().trim().to_owned());
        let words = words.map(|w| if w.is_empty() { typed } else { w });
        let mut body = open.body.borrow_mut();
        let editor = body.editor_mut();
        editor.try_edit_committed(editor.editor().revision(), |text| {
            let Some(words) = words else {
                return text.set_link(url);
            };
            let from = text.selection().head;
            text.insert_text(&words);
            let to = text.selection().head;
            text.set_selection(Selection {
                anchor: from,
                head: to,
            });
            text.set_link(url);
            text.move_to(Pos::new(to.block, to.offset), false);
        });
        drop(body);
        root.focus(open.body.id());
        *asking = None;
        root.close_dialog();
    }
}
/// The address a person means, which may leave out how it begins.
fn address(typed: &str) -> Option<String> {
    if typed.is_empty() || typed.contains(char::is_whitespace) {
        return None;
    }
    let mail = |text: &str| {
        let sides = text.split_once('@');
        sides.is_some_and(|(name, host)| !name.is_empty() && host.contains('.'))
    };
    if let Some(to) = typed.strip_prefix("mailto:") {
        return mail(to).then(|| typed.to_owned());
    }
    if !typed.contains('/') && mail(typed) {
        return Some(format!("mailto:{typed}"));
    }
    let url = if typed.contains("://") {
        typed.to_owned()
    } else {
        format!("https://{typed}")
    };
    let host = display_host(&url)?;
    (host.contains('.') && is_safe_link(&url)).then_some(url)
}
