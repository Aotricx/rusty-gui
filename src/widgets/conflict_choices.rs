//! Review competing text without writing the source.
use crate::{
    AccessAction, Canvas, Column, Constraints, Container, Event, EventResponse, FontWeight, Insets,
    LayoutNode, Radio, Rect, Rule, Scrollable, Shared, Size, Text, UiContext, Widget, WidgetId,
    shared, untrusted::display_text,
};
use std::collections::HashMap;

/// How to resolve one pair of alternatives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConflictSide {
    /// Keep the first version, including a deletion.
    First,
    /// Keep the second version, including a deletion.
    Second,
    /// Concatenate the first then the second exactly, without inserting a newline.
    Both,
    /// Leave this decision for later.
    #[default]
    Deferred,
}
use ConflictSide::*;
const SIDES: [ConflictSide; 4] = [First, Second, Both, Deferred];

/// One unchanged span or a keyed pair. Include separators in the text itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictPart {
    id: Option<String>,
    text: [String; 2],
    names: [String; 2],
    initial: ConflictSide,
}
impl ConflictPart {
    /// Unchanged context to display and copy into the result.
    pub fn clean(text: impl Into<String>) -> Self {
        Self {
            id: None,
            text: [text.into(), String::new()],
            names: Default::default(),
            initial: First,
        }
    }
    /// Competing passages with a unique host key. Empty text means removal.
    pub fn new(id: impl Into<String>, first: impl Into<String>, second: impl Into<String>) -> Self {
        Self {
            id: Some(id.into()),
            text: [first.into(), second.into()],
            names: ["First version".into(), "Second version".into()],
            initial: Deferred,
        }
    }
    /// Names of the competing sources.
    #[must_use]
    pub fn with_labels(mut self, first: impl Into<String>, second: impl Into<String>) -> Self {
        self.names = [first.into(), second.into()];
        self
    }
    /// Choice for a previously unseen conflict.
    #[must_use]
    pub fn with_initial(mut self, side: ConflictSide) -> Self {
        self.initial = side;
        self
    }
}

struct Choice {
    side: ConflictSide,
    radios: [Shared<Radio>; 4],
}
impl Choice {
    fn choose(&mut self, side: ConflictSide) {
        self.side = side;
        for (radio, kind) in self.radios.iter().zip(SIDES) {
            radio.borrow_mut().set_selected(kind == side);
        }
    }
    fn read(&mut self) {
        if let Some(side) = SIDES
            .into_iter()
            .zip(&self.radios)
            .find_map(|(side, radio)| {
                (side != self.side && radio.borrow().is_selected()).then_some(side)
            })
        {
            self.choose(side);
        }
    }
}

/// A single scrolling document of readable context and alternatives.
/// Feed the original spans in source order and consume [Self::result] only after review.
pub struct ConflictChoices {
    page: Scrollable<Container<Column>>,
    parts: Vec<ConflictPart>,
    choices: HashMap<String, Choice>,
}
impl ConflictChoices {
    /// Starts with the supplied initial decisions, otherwise deferred.
    pub fn new(parts: Vec<ConflictPart>) -> Self {
        let mut view = Self {
            page: Scrollable::new(Container::new(Column::new())),
            parts: Vec::new(),
            choices: HashMap::new(),
        };
        view.set_parts(parts);
        view
    }
    /// Preserve decisions by key only while both versions match exactly.
    pub fn set_parts(&mut self, parts: Vec<ConflictPart>) {
        let previous: HashMap<_, _> = self
            .parts
            .iter()
            .filter_map(|p| Some((p.id.as_deref()?, &p.text)))
            .collect();
        let mut choices = HashMap::new();
        let mut page = Column::new();
        for part in &parts {
            let Some(id) = &part.id else {
                if !part.text[0].is_empty() {
                    page = page.push(Text::new(display_text(&part.text[0]).into_owned()));
                }
                continue;
            };
            let side = match previous.get(id.as_str()) {
                Some(text) if **text == part.text => {
                    self.choices.get(id).map_or(Deferred, |c| c.side)
                }
                Some(_) => Deferred,
                None => part.initial,
            };
            let [first, second] = &part.names;
            let radios = [first.as_str(), second.as_str(), "Keep both", "Decide later"]
                .map(|name| shared(Radio::new(display_text(name).into_owned())));
            let mut choice = Choice { side, radios };
            choice.choose(side);
            page = page.push(Rule::horizontal());
            for (i, text) in part.text.iter().enumerate() {
                page = page.push(choice.radios[i].clone());
                let copy = if text.is_empty() {
                    Text::new("Removed").weight(FontWeight::SemiBold)
                } else {
                    Text::new(display_text(text).into_owned())
                };
                page = page.push(copy);
            }
            page = page
                .push(choice.radios[2].clone())
                .push(choice.radios[3].clone())
                .push(Rule::horizontal());
            choices.insert(id.clone(), choice);
        }
        self.page.child.child = page;
        self.parts = parts;
        self.choices = choices;
    }
    /// Sets a choice or returns false for an unknown key.
    pub fn choose(&mut self, id: &str, side: ConflictSide) -> bool {
        let Some(choice) = self.choices.get_mut(id) else {
            return false;
        };
        choice.choose(side);
        true
    }
    /// One decision per conflict, including deferred ones, in source order.
    #[must_use]
    pub fn decisions(&self) -> Vec<(&str, ConflictSide)> {
        self.parts
            .iter()
            .filter_map(|p| {
                let id = p.id.as_deref()?;
                Some((id, self.choices.get(id)?.side))
            })
            .collect()
    }
    /// Exact source text after all decisions, or None if anything is unresolved.
    #[must_use]
    pub fn result(&self) -> Option<String> {
        let mut out = String::new();
        for part in &self.parts {
            let side = match &part.id {
                None => First,
                Some(id) => self.choices.get(id)?.side,
            };
            if side == Deferred {
                return None;
            }
            if side != Second {
                out.push_str(&part.text[0])
            }
            if side != First {
                out.push_str(&part.text[1])
            }
        }
        Some(out)
    }
    fn update(&mut self) {
        for choice in self.choices.values_mut() {
            choice.read();
        }
    }
}
impl Widget for ConflictChoices {
    fn id(&self) -> WidgetId {
        self.page.id()
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        self.page.measure(l, c)
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.page.child.spec.padding = Insets::all(c.theme.focus_offset + c.theme.focus_width);
        self.page.layout(r, c)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        self.page.paint(canvas, c)
    }
    fn wants_tick(&self) -> bool {
        self.page.wants_tick()
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let result = self.page.handle_event(e, c);
        if result.handled && matches!(e, Event::PointerUp { .. } | Event::KeyDown { .. }) {
            self.update();
        }
        result
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        let result = self.page.handle_accessibility_action(id, a, c);
        if result.handled {
            self.update();
        }
        result
    }
}
