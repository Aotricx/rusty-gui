use super::{Act, Controls, Deed, Tone, button, draw_lines, part_access, plate, ring, wrap};
use crate::scene::ImageData;
use crate::widgets::line_label;
use crate::{AccessAction, AccessRole, Semantics, font, prelude::*};
use std::sync::Arc;

/// One choice of a [`VariantGroup`], such as "Moss" or "XL".
#[derive(Clone, Debug)]
pub struct VariantChoice {
    name: String,
    text: String,
    colors: Vec<Color>,
    picture: Option<Arc<ImageData>>,
}
impl VariantChoice {
    /// A choice with its name.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            text: String::new(),
            colors: Vec::new(),
            picture: None,
        }
    }
    /// A color of the thing. It shows as a disc instead of the name. A second one shares the disc.
    #[must_use]
    pub fn with_color(mut self, color: Color) -> Self {
        self.colors.push(color);
        self
    }
    /// A small picture instead of the name.
    #[must_use]
    pub fn with_picture(mut self, picture: Arc<ImageData>) -> Self {
        self.picture = Some(picture);
        self
    }
    /// What it adds, such as "+ $10".
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
    fn is_picture(&self) -> bool {
        self.picture.is_some() || !self.colors.is_empty()
    }
}
/// Choices of which one is taken, such as the colors or the sizes.
#[derive(Clone, Debug)]
pub struct VariantGroup {
    name: String,
    choices: Vec<VariantChoice>,
}
impl VariantGroup {
    /// A group with its name. Give at least one choice.
    #[must_use]
    pub fn new(name: impl Into<String>, choices: impl IntoIterator<Item = VariantChoice>) -> Self {
        Self {
            name: name.into(),
            choices: choices.into_iter().collect(),
        }
    }
    /// A group of choices that are only words.
    #[must_use]
    pub fn of<T: Into<String>>(
        name: impl Into<String>,
        choices: impl IntoIterator<Item = T>,
    ) -> Self {
        Self::new(name, choices.into_iter().map(VariantChoice::new))
    }
}

/// The words of a [`VariantPicker`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantWords {
    /// Read for a choice that is sold out together with the others. `{}` stands for its name.
    pub gone: String,
    /// Shown when the whole choice is sold out. `{}` stands for it.
    pub sold_out: String,
    /// Shown when there is nothing near it that could be taken instead.
    pub nothing: String,
}
impl Default for VariantWords {
    fn default() -> Self {
        Self {
            gone: "{}, sold out".into(),
            sold_out: "{} is sold out. Take instead:".into(),
            nothing: "{} is sold out.".into(),
        }
    }
}

type Stock = Box<dyn Fn(&[usize]) -> bool>;
const EACH: usize = 1000;
const OTHERS: usize = 1 << 24;

/// Chooses a color, a size and whatever else a thing comes in, and knows which combinations are
/// sold out.
///
/// A sold out choice is struck through but can still be chosen: a person who wants moss learns
/// which sizes of it there are, and takes the closest one with a press.
pub struct VariantPicker {
    id: WidgetId,
    groups: Vec<VariantGroup>,
    chosen: Vec<usize>,
    stock: Option<Stock>,
    words: VariantWords,
    changed: bool,
    controls: Controls,
    labels: Vec<Rect>,
    others: Vec<Vec<usize>>,
    note: Rect,
}
impl std::fmt::Debug for VariantPicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VariantPicker")
            .field("groups", &self.groups)
            .field("selected", &self.chosen)
            .finish_non_exhaustive()
    }
}
impl VariantPicker {
    /// Begins with the first choice of every group. Groups without choices are left out.
    #[must_use]
    pub fn new(groups: impl IntoIterator<Item = VariantGroup>) -> Self {
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.retain(|g| !g.choices.is_empty());
        Self {
            id: WidgetId::next(),
            chosen: vec![0; groups.len()],
            groups,
            stock: None,
            words: VariantWords::default(),
            changed: false,
            controls: Controls::default(),
            labels: Vec::new(),
            others: Vec::new(),
            note: Rect::ZERO,
        }
    }
    /// Says which combinations can be bought. It gets the place of the choice in every group.
    ///
    /// ```
    /// use rusty_gui::prelude::*;
    /// let picker = VariantPicker::new([
    ///     VariantGroup::of("Color", ["Moss", "Sand"]),
    ///     VariantGroup::of("Size", ["S", "M", "L"]),
    /// ])
    /// .with_stock(|at| at != [0, 1]);
    /// assert!(picker.is_available());
    /// ```
    #[must_use]
    pub fn with_stock(mut self, stock: impl Fn(&[usize]) -> bool + 'static) -> Self {
        self.set_stock(stock);
        self
    }
    /// The choice of every group at the beginning.
    #[must_use]
    pub fn with_selected(mut self, chosen: &[usize]) -> Self {
        self.set_selected(chosen);
        self
    }
    /// The words in another language.
    #[must_use]
    pub fn with_words(mut self, words: VariantWords) -> Self {
        self.words = words;
        self
    }
    /// Says anew which combinations can be bought.
    pub fn set_stock(&mut self, stock: impl Fn(&[usize]) -> bool + 'static) {
        self.stock = Some(Box::new(stock));
        self.look_around();
    }
    /// The place of the choice in every group.
    #[must_use]
    pub fn selected(&self) -> &[usize] {
        &self.chosen
    }
    /// Chooses for every group.
    pub fn set_selected(&mut self, chosen: &[usize]) {
        for ((now, to), group) in self.chosen.iter_mut().zip(chosen).zip(&self.groups) {
            *now = (*to).min(group.choices.len() - 1);
        }
        self.look_around();
    }
    /// The chosen names with commas between them, such as "Moss, M".
    #[must_use]
    pub fn selected_name(&self) -> String {
        self.name_of(&self.chosen)
    }
    /// Whether what is chosen can be bought.
    #[must_use]
    pub fn is_available(&self) -> bool {
        self.is_there(&self.chosen)
    }
    /// Whether something else was chosen since the last call.
    pub fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    fn is_there(&self, chosen: &[usize]) -> bool {
        self.stock.as_ref().is_none_or(|stock| stock(chosen))
    }
    fn name_of(&self, chosen: &[usize]) -> String {
        let names = self.groups.iter().zip(chosen);
        let names: Vec<_> = names.map(|(g, i)| g.choices[*i].name.as_str()).collect();
        names.join(", ")
    }
    /// Finds up to three that can be bought and differ in one choice, the nearest first.
    fn look_around(&mut self) {
        self.others.clear();
        if self.is_available() {
            return;
        }
        let mut found = Vec::new();
        for (g, group) in self.groups.iter().enumerate() {
            for i in 0..group.choices.len() {
                let mut other = self.chosen.clone();
                other[g] = i;
                if i != self.chosen[g] && self.is_there(&other) {
                    // Another size of the same color is nearer than another color.
                    let far = i.abs_diff(self.chosen[g]) + (self.groups.len() - 1 - g) * EACH;
                    found.push((far, other));
                }
            }
        }
        found.sort();
        self.others = found.into_iter().map(|f| f.1).take(3).collect();
    }
    /// Only what is different: the size, when the color stays.
    fn short_name(&self, other: &[usize]) -> String {
        let mut names = self.groups.iter().zip(self.chosen.iter().zip(other));
        let own = names.find(|(_, (now, other))| now != other);
        own.map_or_else(String::new, |(g, (_, i))| g.choices[*i].name.clone())
    }
    fn act(&mut self, act: Act, _: &UiContext<'_>) {
        let Act::Press(key) = act else { return };
        let mut next = self.chosen.clone();
        if key >= OTHERS {
            let Some(other) = self.others.get(key - OTHERS) else {
                return;
            };
            next.clone_from(other);
        } else if let Some(chosen) = next.get_mut(key / EACH) {
            *chosen = key % EACH;
        }
        if next != self.chosen {
            self.chosen = next;
            self.changed = true;
            self.look_around();
        }
    }
    fn label_height(t: &Theme) -> f32 {
        font::line_height(t.type_scale.copy) + t.spacing.s2
    }
    /// The places of the choices of a group, from the top left, and how high they are together.
    fn places(&self, g: usize, wide: f32, ctx: &UiContext<'_>) -> (Vec<Rect>, f32) {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let least = ctx.control_height().max(t.control_heights.md + s.s1);
        let gap = s.s2;
        let (mut x, mut y, mut out) = (0., 0., Vec::new());
        let choices = &self.groups[g].choices;
        let two = choices
            .iter()
            .any(|c| !c.is_picture() && !c.text.is_empty());
        for choice in choices {
            let size = if choice.picture.is_some() {
                Size::new(least * 1.5, least * 1.5)
            } else if choice.is_picture() {
                Size::new(least, least)
            } else {
                let of = |words: &str, size: f32, weight| font::measure_text(words, size, weight);
                let name = of(&choice.name, t.type_scale.copy, FontWeight::Medium);
                let more = of(&choice.text, t.type_scale.label, FontWeight::Regular);
                let own = name.width.max(more.width).ceil() + s.s3 * 2. + 1.;
                let high = font::line_height(t.type_scale.copy);
                let both = high + font::line_height(t.type_scale.label) + s.s1_5 * 2.;
                Size::new(own.max(least * 1.25), if two { both } else { least })
            };
            let own = size.width.min(wide);
            if x > 0. && x + own > wide + 0.5 {
                x = 0.;
                y += size.height + gap;
            }
            out.push(Rect::new(x, y, own, size.height));
            x += own + gap;
        }
        let high = out.last().map_or(0., |r| r.bottom());
        (out, high)
    }
    fn note_text(&self) -> String {
        let words = if self.others.is_empty() {
            &self.words.nothing
        } else {
            &self.words.sold_out
        };
        words.replace("{}", &self.selected_name())
    }
    fn notice(&self, wide: f32, t: &Theme) -> crate::text::TextLayout {
        wrap(
            &self.note_text(),
            (t.type_scale.copy, FontWeight::Regular),
            wide,
        )
    }
    fn note_height(&self, wide: f32, ctx: &UiContext<'_>) -> f32 {
        if self.stock.is_none() {
            return 0.;
        }
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let high = if self.is_available() {
            font::line_height(t.type_scale.copy)
        } else {
            self.notice(wide, t).size.height
        };
        s.s4 + high + s.s2 + ctx.control_height()
    }
}
impl Widget for VariantPicker {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let wide = c.max_width.min(s.s8 * 18.);
        let mut high = self.note_height(wide, ctx);
        for g in 0..self.groups.len() {
            high += Self::label_height(t) + self.places(g, wide, ctx).1;
            high += if g > 0 { s.s5 } else { 0. };
        }
        c.constrain(Size::new(wide, high.ceil()))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.controls.start();
        self.labels.clear();
        let mut children = Vec::new();
        let mut y = r.y;
        for g in 0..self.groups.len() {
            y += if g > 0 { s.s5 } else { 0. };
            let label = Rect::new(r.x, y, r.width, font::line_height(t.type_scale.copy));
            self.labels.push(label);
            let name = &self.groups[g].name;
            let node = LayoutNode::new(self.id, name, WidgetRole::Text, label);
            children.push(node.with_contrast(p.text, p.bg, false));
            y += Self::label_height(t);
            let (places, high) = self.places(g, r.width, ctx);
            for (i, at) in places.into_iter().enumerate() {
                let choice = &self.groups[g].choices[i];
                let mut name = choice.name.clone();
                if !choice.text.is_empty() {
                    name = format!("{name}, {}", choice.text);
                }
                let mut with = self.chosen.clone();
                with[g] = i;
                if !self.is_there(&with) {
                    name = self.words.gone.replace("{}", &name);
                }
                let at = Rect::new(r.x + at.x, y + at.y, at.width, at.height);
                let deed = Deed::Pick(self.chosen[g] == i);
                self.controls.add(g * EACH + i, at, name, deed, true);
            }
            self.controls.next_row();
            y += high;
        }
        self.note = Rect::ZERO;
        if !self.is_available() {
            y += s.s4;
            self.note = Rect::new(r.x, y, r.width, self.notice(r.width, t).size.height);
            y = self.note.bottom() + s.s2;
            let mut x = r.x;
            for (i, other) in self.others.iter().enumerate() {
                let name = self.name_of(other);
                let size = t.type_scale.copy;
                let short = self.short_name(other);
                let wide = font::measure_text(&short, size, FontWeight::Medium).width;
                let wide = (wide + s.s3 * 2.).ceil();
                if x > r.x && x + wide > r.right() {
                    break;
                }
                let at = Rect::new(x, y, wide.min(r.width), ctx.control_height());
                self.controls.add(OTHERS + i, at, name, Deed::Press, true);
                x += wide + s.s2;
            }
        }
        children.extend(self.controls.nodes());
        if !self.note.is_empty() {
            let words = self.note_text();
            children.push(
                LayoutNode::new(self.id, &words, WidgetRole::Text, self.note)
                    .with_semantics(Semantics::new(AccessRole::Status).named(&words)),
            );
        }
        LayoutNode::new(self.id, "VariantPicker", WidgetRole::Container, r).with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let size = t.type_scale.copy;
        for (g, group) in self.groups.iter().enumerate() {
            let Some(&label) = self.labels.get(g) else {
                continue;
            };
            line_label(
                c,
                label,
                &group.name,
                size,
                FontWeight::SemiBold,
                p.text,
                false,
            );
            let wide = font::measure_text(&group.name, size, FontWeight::SemiBold).width + s.s2;
            // A disc has no words, so the chosen one is named here.
            let chosen = &group.choices[self.chosen[g]];
            if chosen.is_picture() {
                let mut words = chosen.name.clone();
                if !chosen.text.is_empty() {
                    words = format!("{words}  {}", chosen.text);
                }
                let at = Rect::new(
                    label.x + wide,
                    label.y,
                    (label.width - wide).max(0.),
                    label.height,
                );
                line_label(c, at, &words, size, FontWeight::Regular, p.muted, false);
            }
            for i in 0..group.choices.len() {
                self.paint_choice(c, g, i, ctx);
            }
        }
        if self.note.is_empty() {
            return;
        }
        let words = self.notice(self.note.width, t);
        draw_lines(c, &words, self.note, words.lines.len(), p.muted);
        for (i, other) in self.others.iter().enumerate() {
            let key = OTHERS + i;
            if self.controls.has(key) {
                let look = self.controls.look(self.id, key, ctx);
                let at = self.controls.rect(key);
                button(c, at, &self.short_name(other), (Tone::Quiet, look, true), t);
            }
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act, ctx);
        }
        response
    }
    part_access!();
}
impl VariantPicker {
    fn paint_choice(&self, c: &mut Canvas<'_>, g: usize, i: usize, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let choice = &self.groups[g].choices[i];
        let key = g * EACH + i;
        let r = self.controls.rect(key);
        let look = self.controls.look(self.id, key, ctx);
        let on = self.chosen[g] == i;
        let mut with = self.chosen.clone();
        with[g] = i;
        let gone = !self.is_there(&with);
        let line = t.border_width();
        if choice.is_picture() && choice.picture.is_none() {
            let (o, full) = (r.center(), r.height * 0.5);
            let half = full - s.s1;
            if on {
                c.fill_circle(o, full, p.accent);
                c.fill_circle(o, full - t.focus_width, p.bg);
            } else if look.hover || look.press {
                c.fill_circle(o, full, plate(look, p.bg, t));
            }
            // The edge keeps white visible on white and black on black.
            c.fill_circle(o, half, p.border_strong);
            let first = choice.colors.first().copied().unwrap_or(p.surface);
            c.fill_circle(o, half - line, first);
            if let Some(&second) = choice.colors.get(1) {
                let from = std::f32::consts::FRAC_PI_4;
                let half_disc = super::line::arc(o, half - line, from, from + std::f32::consts::PI);
                c.fill_polygon(&half_disc, second);
            }
            if gone {
                // Two inks, so that it shows on every color.
                let k = half * std::f32::consts::FRAC_1_SQRT_2;
                let (a, b) = (Point::new(o.x - k, o.y + k), Point::new(o.x + k, o.y - k));
                c.draw_line(a, b, t.focus_width * 2., p.bg);
                c.draw_line(a, b, t.focus_width * 0.75, p.text);
            }
            ring(c, r, CornerRadii::all(full), look, t);
            return;
        }
        let round = CornerRadii::all(t.radii.control());
        if let Some(picture) = &choice.picture {
            c.fill_rounded_rect(r, round, p.surface_sunken);
            let k = (r.width / picture.width() as f32).max(r.height / picture.height() as f32);
            let (w, h) = (picture.width() as f32 * k, picture.height() as f32 * k);
            let map = Rect::new(r.center().x - w * 0.5, r.center().y - h * 0.5, w, h);
            c.draw_shared_image(picture, map, r, round, if gone { 0.45 } else { 1. });
        } else {
            let rest = if gone { p.surface_sunken } else { p.surface };
            c.fill_rounded_rect(r, round, plate(look, rest, t));
        }
        if on {
            c.stroke_rounded_rect(r, round, t.focus_width, p.accent);
        } else {
            c.stroke_rounded_rect(r, round, line, p.control_border(look.hover));
        }
        ring(c, r, round, look, t);
        if choice.picture.is_some() {
            return;
        }
        let ink = if gone { p.muted } else { p.text };
        let size = t.type_scale.copy;
        let high = font::line_height(size);
        let both = if choice.text.is_empty() {
            high
        } else {
            high + font::line_height(t.type_scale.label)
        };
        let at = Rect::new(r.x, r.center().y - both * 0.5, r.width, high);
        let weight = if on {
            FontWeight::SemiBold
        } else {
            FontWeight::Medium
        };
        line_label(c, at, &choice.name, size, weight, ink, true);
        if gone {
            let half = font::measure_text(&choice.name, size, weight).width * 0.5 + s.s0_5;
            let half = half.min(r.width * 0.5 - s.s1);
            let o = Point::new(at.center().x, at.center().y + 0.5);
            let (a, b) = (Point::new(o.x - half, o.y), Point::new(o.x + half, o.y));
            c.draw_line(a, b, line.max(1.), ink);
        }
        if !choice.text.is_empty() {
            let size = t.type_scale.label;
            let at = Rect::new(r.x, at.bottom(), r.width, font::line_height(size));
            line_label(
                c,
                at,
                &choice.text,
                size,
                FontWeight::Regular,
                p.muted,
                true,
            );
        }
    }
}
