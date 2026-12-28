//! How somebody feels today, told by a face that follows the finger.
use super::daily_parts::sound;
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, along, card_access, card_methods,
    text, tick, word_button, word_width,
};
use super::live_parts::{
    Beat, Field, Tones, button_room, choice_height, choice_place, choices, eases, is_small,
    live_card, paint_news, part,
};
use super::time_parts::slider;
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*};

/// The words of a [`MoodDay`].
#[derive(Clone, Debug)]
pub struct MoodWords {
    /// Five moods from bad to good.
    pub moods: [String; 5],
    /// Before a person said anything.
    pub ask: String,
    /// What the slider is called.
    pub slider: String,
    /// The button that writes it down, before and after.
    pub save: [String; 2],
}
impl Default for MoodWords {
    fn default() -> Self {
        Self {
            moods: ["Awful", "Low", "Okay", "Good", "Great"].map(Into::into),
            ask: "How is today?".into(),
            slider: "Mood".into(),
            save: ["Save", "Saved"].map(Into::into),
        }
    }
}

/// What a person wrote down in a [`MoodDay`].
#[derive(Clone, Debug, PartialEq)]
pub struct MoodEntry {
    /// From 0, awful, to 1, great.
    pub mood: f32,
    /// The numbers of the reasons that were chosen.
    pub reasons: Vec<usize>,
}

/// A diary of moods: a face that a finger pulls from awful to great, reasons for it, and the
/// days before.
///
/// ```
/// use rusty_gui::MoodDay;
/// let mut day = MoodDay::new("Today")
///     .with_days([("Mon", Some(0.4)), ("Tue", None), ("Wed", Some(0.8))])
///     .with_reasons(["Sleep", "Work", "Friends"]);
/// day.set_mood(Some(0.75));
/// if let Some(entry) = day.take_entry() {
///     println!("write down {}", entry.mood);
/// }
/// ```
#[derive(Debug)]
pub struct MoodDay {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The mood of the face, and whether there is one.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    mood: Option<f32>,
    before: Option<Option<f32>>,
    days: Vec<(String, Option<f32>)>,
    reasons: Vec<(String, bool)>,
    saved: bool,
    entry: Option<MoodEntry>,
    words: MoodWords,
    /// Seconds until the eyes are open again.
    blink: f32,
    places: Story,
    /// Where the slider goes in Large.
    line: Rect,
}
const LINE: usize = 10;
const REASONS: usize = 20;

impl MoodDay {
    const EASES: usize = 2;
    /// A day without a mood yet.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            mood: None,
            before: None,
            days: Vec::new(),
            reasons: Vec::new(),
            saved: false,
            entry: None,
            words: MoodWords::default(),
            blink: 0.,
            places: Story::default(),
            line: Rect::ZERO,
        }
    }
    /// The mood of this day, from 0, awful, to 1, great.
    #[must_use]
    pub fn with_mood(mut self, mood: f32) -> Self {
        self.set_mood(Some(mood));
        self
    }
    /// The days before, the oldest first: a short name and the mood, if there is one.
    #[must_use]
    pub fn with_days<S: Into<String>>(
        mut self,
        days: impl IntoIterator<Item = (S, Option<f32>)>,
    ) -> Self {
        let day = |(name, mood): (S, Option<f32>)| (name.into(), mood.map(part));
        self.days = days.into_iter().map(day).collect();
        self
    }
    /// What a person can give as a reason. Four have room.
    #[must_use]
    pub fn with_reasons<S: Into<String>>(mut self, reasons: impl IntoIterator<Item = S>) -> Self {
        let reasons = reasons.into_iter().take(4);
        self.reasons = reasons.map(|r| (r.into(), false)).collect();
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: MoodWords) -> Self {
        self.words = words;
        self
    }
    /// The mood of this day, or none yet.
    pub fn set_mood(&mut self, mood: Option<f32>) {
        self.mood = mood.map(part);
        self.saved = false;
    }
    /// The mood of this day.
    #[must_use]
    pub fn mood(&self) -> Option<f32> {
        self.mood
    }
    /// Chooses a reason, or takes it back.
    pub fn set_reason(&mut self, i: usize, on: bool) {
        if let Some(reason) = self.reasons.get_mut(i) {
            reason.1 = on;
            self.saved = false;
        }
    }
    /// What a person saved since the last call.
    pub fn take_entry(&mut self) -> Option<MoodEntry> {
        self.entry.take()
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [self.mood.unwrap_or(0.5), f32::from(self.mood.is_some())]
    }
    fn runs(&self) -> Option<f32> {
        // The eyes blink now and then, and for a moment only.
        let alive = self.beat.lively && self.mood.is_some() && self.card.state().is_live();
        alive.then_some(if self.blink > 0. { 33. } else { 4200. })
    }
    fn pass(&mut self, gone: f32) {
        self.blink = if self.blink > 0. {
            (self.blink - gone).max(0.)
        } else {
            0.22
        };
    }
    fn aloud(&self) -> String {
        if self.saved {
            self.words.save[1].clone()
        } else {
            String::new()
        }
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Press(BUTTON) => {
                if let Some(mood) = self.mood {
                    let chosen = |(i, r): (usize, &(String, bool))| r.1.then_some(i);
                    let reasons = self.reasons.iter().enumerate().filter_map(chosen);
                    let reasons = reasons.collect();
                    self.entry = Some(MoodEntry { mood, reasons });
                    self.saved = true;
                }
            }
            Act::Press(key) if key >= REASONS => {
                let i = key - REASONS;
                let on = self.reasons.get(i).is_some_and(|r| !r.1);
                self.set_reason(i, on);
            }
            Act::Drag(LINE, pos) => {
                self.before.get_or_insert(self.mood);
                self.set_mood(Some(along(self.line, pos.x) as f32));
            }
            Act::Drop(_) => self.before = None,
            Act::Undo(_) => {
                if let Some(before) = self.before.take() {
                    self.set_mood(before);
                }
            }
            Act::Step(_, n) => {
                let next = self.mood.unwrap_or(0.5) + n as f32 * 0.05;
                self.set_mood(Some(next));
            }
            Act::End(_, most) => self.set_mood(Some(f32::from(most))),
            Act::Set(_, to) => self.set_mood(Some(sound(to as f32, 50.) / 100.)),
            _ => {}
        }
    }
    fn word(&self, mood: f32) -> &str {
        let i = (mood * 5.).floor().clamp(0., 4.) as usize;
        &self.words.moods[i]
    }
    fn says(&self) -> &str {
        match self.mood {
            _ if !self.known() => "–",
            Some(mood) => self.word(mood),
            None => &self.words.ask,
        }
    }
    fn summary(&self) -> String {
        super::spoken([self.name.as_str(), self.says()])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let row = choice_height(ctx);
        let has = !self.reasons.is_empty();
        // The slider, and the reasons below it.
        let bar = row + if has { row + t.spacing.s2 } else { 0. };
        let wide = self.words.save.each_ref().map(|w| word_width(false, w, t));
        let wide = wide[0].max(wide[1]);
        let wants = Wants {
            bar,
            ..Wants::default()
        };
        self.places = Story::arrange_with(&mut self.card, r, ctx, wants, false);
        self.places.button = Rect::ZERO;
        self.controls.start();
        self.line = Rect::ZERO;
        if self.card.size() != GlanceSize::Large {
            return;
        }
        let bar = self.places.bar;
        self.line = Rect::new(bar.x, bar.y, bar.width, row);
        let usable = self.usable();
        let mood = f64::from(self.mood.unwrap_or(0.5));
        let deed = Deed::Turn(
            [(mood * 100.).round(), 0., 100., 5.],
            self.says().to_owned(),
        );
        self.controls
            .add(LINE, self.line, &self.words.slider, deed, usable);
        self.controls.next_row();
        let row = Rect::new(bar.x, bar.bottom() - row, bar.width, row);
        for (i, (name, on)) in self.reasons.iter().enumerate() {
            let place = choice_place(row, self.reasons.len(), i, t);
            self.controls
                .add(REASONS + i, place, name, Deed::Toggle(*on), usable);
        }
        // The button stands where the words end.
        let title = self.places.place(super::home_parts::TITLE);
        let detail = self.places.place(super::home_parts::DETAIL);
        let high = t.control_heights.md;
        let y = (title.y + detail.bottom() - high) * 0.5;
        self.places.button = Rect::new(title.right() - wide, y, wide, high);
        let name = &self.words.save[usize::from(self.saved)];
        let can = usable && self.mood.is_some() && !self.saved;
        let room = button_room(&self.places, ctx);
        self.controls.add(BUTTON, room, name, Deed::Press, can);
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.paint_picture(c, picture, t, seen);
        let mut told = Told {
            name: self.says().into(),
            value: self.says().into(),
            short: self.name.clone(),
            more: String::new(),
            detail: self.name.clone(),
        };
        if self.card.size() == GlanceSize::Medium {
            told.name.clone_from(&self.name);
        }
        paint_news(c, &self.card, &self.places, (&mut told, ""), t, seen);
        let ink = Tones::new(t, &self.card);
        if self.card.size() == GlanceSize::Medium {
            // The last days stand below the words.
            let (more, side) = (self.places.more, t.spacing.s6);
            let bottom = self.places.place(PICTURE).bottom() - t.spacing.s2;
            let days = &self.days[self.days.len().saturating_sub(4)..];
            for (i, (_, mood)) in days.iter().enumerate() {
                let x = more.x + (side + t.spacing.s1) * i as f32;
                let mut f = Field::new(c, Rect::new(x, bottom - side, side, side), 100.);
                let some = f32::from(mood.is_some() && self.known());
                self.paint_face(&mut f, (0., 50.), 50., (mood.unwrap_or(0.5), some), &ink);
            }
        }
        if self.card.size() != GlanceSize::Large {
            return;
        }
        let look = self.controls.look(self.id, LINE, ctx);
        let at = self.mood.unwrap_or(0.5);
        let tone = Self::tone(&ink, at);
        slider(
            c,
            self.line,
            [0., at],
            (tone, self.mood.is_some()),
            (look, seen),
            t,
        );
        if !self.reasons.is_empty() {
            let high = choice_height(ctx);
            let bar = self.places.bar;
            let row = Rect::new(bar.x, bar.bottom() - high, bar.width, high);
            let reasons = self.reasons.iter().enumerate().map(|(i, (name, on))| {
                (
                    name.as_str(),
                    *on,
                    self.controls.look(self.id, REASONS + i, ctx),
                )
            });
            choices(c, row, reasons, (self.usable(), seen), t);
        }
        let words = &self.words.save[usize::from(self.saved)];
        let look = self.controls.look(self.id, BUTTON, ctx);
        let can = self.controls.enabled(BUTTON);
        word_button(
            c,
            self.places.button,
            (None, words),
            (look, None),
            can,
            t,
            seen,
        );
    }

    /// Blue for bad days, over green to a warm yellow.
    fn tone(ink: &Tones<'_>, mood: f32) -> Color {
        let stops = [
            ink.of(6, [0.7, 0.68], 0.11),
            ink.of(0, [0.76, 0.72], 0.1),
            ink.of(2, [0.82, 0.76], 0.1),
            ink.of(5, [0.86, 0.8], 0.13),
            ink.of(3, [0.89, 0.86], 0.15),
        ];
        let at = mood.clamp(0., 1.) * 4.;
        let i = (at as usize).min(3);
        stops[i].mix(stops[i + 1], at - i as f32)
    }
    fn paint_picture(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, seen: f32) {
        let s = t.spacing;
        let ink = Tones::new(t, &self.card);
        let large = self.card.size() == GlanceSize::Large;
        // The days before stand below each other at the side, or in a row.
        let row = if large && !self.days.is_empty() {
            s.s8 + s.s5
        } else {
            0.
        };
        let face = Rect::new(r.x, r.y, r.width, r.height - row);
        let [mood, some] = self.now();
        let some = if self.known() { some } else { 0. };
        let mut f = Field::new(c, face, 100.);
        self.paint_face(&mut f, (0., 50.), 44., (mood, some), &ink);
        if row == 0. {
            return;
        }
        let a = t.type_scale;
        let days = &self.days[self.days.len().saturating_sub(7)..];
        let step = r.width / days.len() as f32;
        let high = font::line_height(a.meta);
        for (i, (name, mood)) in days.iter().enumerate() {
            let x = r.x + step * i as f32;
            let place = Rect::new(x, r.bottom() - high, step, high);
            let muted = t.palette.muted.with_alpha(seen);
            text(c, t, place, name, (a.meta, FontWeight::Regular), muted, 0.5);
            let side = s.s6 + s.s1;
            let small = Rect::new(x + (step - side) * 0.5, place.y - side - s.s1, side, side);
            let mut f = Field::new(c, small, 100.);
            let some = f32::from(mood.is_some() && self.known());
            let mood = mood.unwrap_or(0.5);
            self.paint_face(&mut f, (0., 50.), 50., (mood, some), &ink);
        }
    }
    /// A round face of a size at a point, with its mood and how much of a face it is.
    fn paint_face(
        &self,
        f: &mut Field<'_, '_>,
        (x, y): (f32, f32),
        size: f32,
        (mood, some): (f32, f32),
        ink: &Tones<'_>,
    ) {
        let p = &ink.t.palette;
        let k = size / 50.;
        let empty = p.neutral_scale.step(if ink.dark { 4 } else { 3 });
        let skin = empty.mix(Self::tone(ink, mood), some);
        let big = size * f.scale > 30.;
        if big {
            let glow = Self::tone(ink, mood);
            f.light((x, y), [size * 1.5, size * 1.5], glow, 0.22 * some);
        }
        f.dot(x, y, size, skin);
        if big {
            // A soft light from above, inside the face.
            let shine = skin.mix(ink.white(), 0.35);
            f.dot(x - 3. * k, y - 4. * k, size * 0.86, skin.mix(shine, 0.35));
            f.dot(x - 1. * k, y - 1. * k, size * 0.8, skin.mix(shine, 0.12));
        }
        let line = ink.night().with_alpha(0.25 + 0.6 * some);
        // Bad to good, from -1 to 1. The mouth bends with it and opens at the end.
        let feel = (mood * 2. - 1.) * some;
        let at = |px: f32, py: f32| (x + px * k, y + py * k);
        let open = if self.blink > 0. && big {
            ((self.blink / 0.22 - 0.5).abs() * 2.).clamp(0.12, 1.)
        } else {
            1.
        };
        for side in [-1., 1.] {
            let high = (6.4 - feel.abs() * 0.8) * open;
            // Eyes of a very good day are bows.
            let glad = ((feel - 0.55) / 0.3).clamp(0., 1.);
            if glad < 0.5 {
                let r = [
                    x + (side * 16. - 3.6) * k,
                    y + (-9. - high) * k,
                    7.2 * k,
                    high * 2. * k,
                ];
                f.rect(r, 3.6 * k, line);
            } else {
                let bow: Vec<_> = (0..=12)
                    .map(|i| {
                        let u = i as f32 / 6. - 1.;
                        at(side * 16. + u * 7.5, -7. - (1. - u * u) * 6.5)
                    })
                    .collect();
                f.ribbon(&bow, [4. * k, 4. * k], line);
            }
            // The brows rise in the middle when it is bad.
            let sad = (-feel).max(0.);
            if sad > 0.15 && big {
                let (near, far) = (
                    at(side * 9., -24. - 5. * sad),
                    at(side * 23., -21. + 2. * sad),
                );
                f.ribbon(&[near, far], [3.2 * k, 2.4 * k], line.with_alpha(0.7 * sad));
            }
        }
        let wide = 17. + 3. * feel.abs();
        let deep = 11. * feel;
        let lip = |i: usize, more: f32| {
            let u = i as f32 / 12. - 1.;
            at(u * wide, 14. - deep * 0.35 + (1. - u * u) * (deep + more))
        };
        let glad = ((feel - 0.5) / 0.4).clamp(0., 1.);
        let mouth: Vec<_> = (0..=24).map(|i| lip(i, 0.)).collect();
        if glad > 0. {
            // It opens to a laugh: flat above, round below.
            let mut open = mouth.clone();
            let flat = |i: usize| {
                let (a, b) = (
                    lip(i, 0.),
                    at((i as f32 / 12. - 1.) * wide, 14. - deep * 0.35),
                );
                (b.0, a.1 + (b.1 - a.1) * glad)
            };
            open.extend((0..=24).rev().map(flat));
            f.poly(&open, line);
            if big {
                let tongue = ink.of(7, [0.68, 0.68], 0.15).with_alpha(glad);
                let (tx, ty) = at(0., 14. + deep * 0.42);
                f.stamp(
                    "M-8 0C-6 -4.4 6 -4.4 8 0C5 3.2 -5 3.2 -8 0Z",
                    (tx, ty),
                    [0., k],
                    tongue,
                );
            }
        }
        f.ribbon(&mouth, [4. * k, 4. * k], line);
        for i in [0, 24] {
            let (x, y) = lip(i, 0.);
            f.dot(x, y, 2. * k, line);
        }
        if big && !is_small(&self.card) {
            // Cheeks of a good day.
            let warm = ink
                .of(1, [0.76, 0.76], 0.15)
                .with_alpha(0.55 * feel.max(0.));
            for side in [-1., 1.] {
                let (x, y) = at(side * 29., 7.);
                f.dot(x, y, 6. * k, warm);
            }
        }
    }
}
live_card!(MoodDay);
