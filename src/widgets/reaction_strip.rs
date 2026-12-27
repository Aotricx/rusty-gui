//! Participant-supplied reactions with optimistic updates.
use super::{
    agent::kit::flow,
    message_controls::{Controls, Hints},
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Semantics, WidgetRole, font, prelude::*,
    untrusted::display_text,
};
use std::{
    cell::RefCell,
    collections::{HashSet, VecDeque},
    rc::Rc,
};

/// The aggregate for one reaction. The count includes the viewer when selected.
#[derive(Clone)]
pub struct ReactionItem {
    id: String,
    glyph: String,
    name: String,
    count: u64,
    mine: bool,
    people: String,
}
impl ReactionItem {
    /// Gives an arbitrary glyph a stable, unique identity.
    pub fn new(id: impl Into<String>, glyph: impl AsRef<str>, count: u64, mine: bool) -> Self {
        let glyph = display_text(glyph.as_ref()).into_owned();
        Self {
            id: id.into(),
            name: glyph.clone(),
            glyph,
            count,
            mine,
            people: String::new(),
        }
    }
    /// Supplies a spoken name in place of the glyph.
    #[must_use]
    pub fn with_name(mut self, name: impl AsRef<str>) -> Self {
        self.name = display_text(name.as_ref()).into_owned();
        self
    }
    /// Lists the participants for the tooltip and accessible description.
    #[must_use]
    pub fn with_participants(mut self, names: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        self.people = names
            .into_iter()
            .map(|s| display_text(s.as_ref()).into_owned())
            .collect::<Vec<_>>()
            .join(", ");
        self
    }
    fn text(&self) -> String {
        format!("{}  {}", self.glyph, self.count)
    }
}

/// A wrapping strip of reactions. The check mark means the viewer reacted.
/// [Self::set_counts] replaces any optimistic change with the caller's current snapshot.
pub struct ReactionStrip {
    counts: Vec<ReactionItem>,
    controls: Controls<String>,
    read_only: bool,
    toggles: VecDeque<(String, bool)>,
    hints: Hints,
}
impl ReactionStrip {
    /// Makes a strip in display order.
    pub fn new(counts: impl IntoIterator<Item = ReactionItem>) -> Self {
        let mut strip = Self {
            counts: vec![],
            controls: Controls::new(),
            read_only: false,
            toggles: VecDeque::new(),
            hints: Hints::default(),
        };
        strip.set_counts(counts);
        strip
    }
    /// Registers participant hints with the host.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.hints.layers = Some(layers);
        self
    }
    /// Reconciles by ID. Omit a reaction to remove it, including the last one.
    pub fn set_counts(&mut self, counts: impl IntoIterator<Item = ReactionItem>) {
        let mut seen = HashSet::new();
        self.counts = counts
            .into_iter()
            .filter(|r| seen.insert(r.id.clone()))
            .collect();
        self.controls
            .replace(self.counts.iter().map(|r| r.id.clone()).collect());
        self.hints.clear();
    }
    /// Retains keyboard and tooltip access without allowing changes.
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
        self.controls.targets.pressed = None;
    }
    /// Takes the next ID and desired viewer participation, in order.
    pub fn take_toggle(&mut self) -> Option<(String, bool)> {
        self.toggles.pop_front()
    }
    fn toggle(&mut self, index: Option<usize>) {
        if self.read_only {
            return;
        }
        if let Some(r) = index.and_then(|i| self.counts.get_mut(i)) {
            r.mine = !r.mine;
            r.count = if r.mine {
                r.count.saturating_add(1)
            } else {
                r.count.saturating_sub(1)
            };
            self.toggles.push_back((r.id.clone(), r.mine));
        }
    }
    fn plan(&self, r: Rect, c: &UiContext<'_>) -> (Vec<Rect>, Size) {
        if self.counts.is_empty() {
            return (vec![], Size::ZERO);
        }
        let s = c.theme.spacing;
        let widths = self.counts.iter().map(|item| {
            let text = font::measure_text(&item.text(), super::copy_size(c), FontWeight::Medium);
            (text.width.ceil() + s.s2 * 2. + if item.mine { s.s5 } else { 0. })
                .max(c.control_height())
        });
        flow(
            Point::new(r.x, r.y),
            r.width,
            c.control_height(),
            s.touch_gap,
            widths,
        )
    }
    fn context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: self.controls.targets.focused_id(self.id(), c),
            ..*c
        }
    }
}
impl Widget for ReactionStrip {
    fn id(&self) -> WidgetId {
        self.controls.id
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        l.constrain(self.plan(Rect::new(0., 0., l.max_width, 0.), c).1)
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        let (rects, _) = self.plan(r, c);
        self.controls.place(rects);
        let targets = &self.controls.targets;
        let mut node = LayoutNode::new(self.id(), "Reactions", WidgetRole::Container, r);
        for (i, item) in self.counts.iter().enumerate() {
            let label = format!("{}, {}", item.name, item.count);
            let mut semantics = Semantics::new(AccessRole::Button)
                .named(&label)
                .described(&item.people)
                .pressed(item.mine);
            if self.read_only {
                semantics = semantics
                    .read_only(true)
                    .with_actions(&[AccessActionKind::Focus]);
            }
            node.children.push(
                LayoutNode::new(targets.ids[i], label, WidgetRole::Control, targets.rects[i])
                    .with_interactive(true)
                    .with_semantics(semantics),
            );
        }
        self.hints.layout(
            &mut node,
            self.counts
                .iter()
                .enumerate()
                .map(|(i, r)| (targets.ids[i], targets.rects[i], r.people.as_str())),
            &self.context(c),
        );
        node
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let t = c.theme;
        let (p, s) = (&t.palette, t.spacing);
        let radii = CornerRadii::all(t.radii.control());
        let targets = &self.controls.targets;
        for (i, item) in self.counts.iter().enumerate() {
            let r = targets.rects[i];
            let fill = if !self.read_only && targets.pressed == Some(i) {
                p.press
            } else if self.hints.navigating()
                && c.is_focused(self.id())
                && targets.current() == Some(i)
            {
                canvas.mark_focus(r);
                p.hover
            } else if targets.hover == Some(i) {
                p.hover
            } else if item.mine {
                p.selected
            } else {
                p.surface_sunken
            };
            canvas.fill_rounded_rect(r, radii, fill);
            let stroke = if item.mine {
                p.accent_ink
            } else {
                p.control_border(targets.hover == Some(i))
            };
            canvas.stroke_rounded_rect(r, radii, t.border_width(), stroke);
            let mut text = r.inset(Insets::symmetric(s.s2, 0.));
            if item.mine {
                let check = Rect::new(text.x, text.center().y - s.s2, s.s4, s.s4);
                super::icon::symbol(canvas, check, IconName::Check, p.accent_ink, c);
                text.x += s.s5;
                text.width = (text.width - s.s5).max(0.);
            }
            super::label(
                canvas,
                text,
                &item.text(),
                super::copy_size(c),
                p.text,
                true,
            );
            targets.ring(canvas, i, radii, self.id(), c);
        }
        self.hints.paint(canvas, &self.context(c));
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        if matches!(e, Event::KeyDown { .. }) {
            self.controls.targets.hover = None;
        }
        let (response, index) = self.controls.event(e, c);
        self.toggle(index);
        response.merge(self.hints.event(e, &self.context(c)))
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        if self.read_only && *a == AccessAction::Press {
            return EventResponse::IGNORED;
        }
        let (response, index) = self.controls.access(id, a);
        self.toggle(index);
        response
    }
    fn wants_tick(&self) -> bool {
        self.hints.wants_tick()
    }
}
