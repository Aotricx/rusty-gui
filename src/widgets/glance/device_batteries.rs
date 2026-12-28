//! The batteries of several devices, which stand side by side and are as full as they are.
use super::home_parts::{
    Act, Controls, Deed, Sign, band, card_access, card_methods, draw_sign, grade, light, paper,
    text, tick,
};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*};

/// What a device looks like on a [`DeviceBatteries`] card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceShape {
    /// A phone.
    Phone,
    /// A tablet.
    Tablet,
    /// A laptop.
    Laptop,
    /// A watch.
    Watch,
    /// Small earphones in their case.
    Earbuds,
    /// Headphones.
    Headphones,
    /// A mouse.
    Mouse,
    /// A keyboard.
    Keyboard,
    /// A speaker.
    Speaker,
    /// Anything else, as a battery.
    #[default]
    Other,
}
impl DeviceShape {
    /// Width and height. A phone is 96 high.
    const fn size(self) -> (f32, f32) {
        match self {
            Self::Phone => (48., 96.),
            Self::Tablet => (76., 104.),
            Self::Laptop => (136., 88.),
            Self::Watch => (50., 92.),
            Self::Earbuds => (66., 72.),
            Self::Headphones => (84., 94.),
            Self::Mouse => (48., 78.),
            Self::Keyboard => (132., 48.),
            Self::Speaker => (58., 88.),
            Self::Other => (48., 84.),
        }
    }
}

/// A device with a battery.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceBattery {
    shape: DeviceShape,
    name: String,
    level: Option<f64>,
    charging: bool,
    note: String,
    away: bool,
}
impl DeviceBattery {
    /// A device and how full it is, from 0 to 100, or `None` when it has not said yet.
    pub fn new(shape: DeviceShape, name: impl Into<String>, level: impl Into<Option<f64>>) -> Self {
        let level = level.into().filter(|v: &f64| v.is_finite());
        Self {
            shape,
            name: name.into(),
            level: level.map(|v| v.clamp(0., 100.)),
            ..Self::default()
        }
    }
    /// Whether it is charging.
    #[must_use]
    pub fn with_charging(mut self, charging: bool) -> Self {
        self.charging = charging;
        self
    }
    /// A few words of yours for Large, such as "Full at 7:10" or "About 2 hours".
    #[must_use]
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }
    /// It is not in reach. It turns pale, and `since` says how old its level is.
    #[must_use]
    pub fn with_away(mut self, since: impl Into<String>) -> Self {
        self.note = since.into();
        self.away = true;
        self
    }
    /// How full it is, for the drawing.
    fn part(&self) -> f32 {
        self.level.map_or(0., |v| v as f32 / 100.)
    }
}

/// The batteries of several devices in three sizes.
///
/// Every device is drawn and as full as its battery. Small shows the one that needs charging
/// first. Choose a device in Medium or Large to put the light on it, and to let your app know.
///
/// ```
/// use rusty_gui::{DeviceBatteries, DeviceBattery, DeviceShape};
/// let mut card = DeviceBatteries::new([
///     DeviceBattery::new(DeviceShape::Phone, "Phone", 82.),
///     DeviceBattery::new(DeviceShape::Watch, "Watch", 14.),
/// ]);
/// assert_eq!(card.lowest(), Some(1));
/// assert_eq!(card.take_chosen(), None);
/// ```
#[derive(Debug)]
pub struct DeviceBatteries {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    devices: Vec<DeviceBattery>,
    levels: Vec<Animated<f32>>,
    low: f64,
    chosen: Option<usize>,
    change: Option<usize>,
    more: String,
    format: fn(f64) -> String,
    run: f32,
    waited: f32,
    lively: bool,
    places: Vec<Place>,
    rows: Rect,
    state_row: Rect,
}
/// Where a device stands in the picture.
#[derive(Clone, Copy, Debug)]
struct Place {
    device: usize,
    /// The middle of its foot, from the left top of the picture.
    foot: Point,
    /// Pixels for one part of its own measure.
    unit: f32,
    /// What belongs to it, over the height of the picture.
    column: Rect,
}
/// How many devices stand side by side.
const ROOM: usize = 5;
const PICTURE: usize = 0;
const TITLE: usize = 1;
const DETAIL: usize = 2;
/// Milliseconds between two pictures while only the light in charging devices runs.
const FRAME: f32 = 50.;

impl DeviceBatteries {
    /// The devices, in the order in which they stand. Medium and Large have room for five. Of more
    /// devices they show the four that need charging first, and how many there are besides.
    pub fn new(devices: impl IntoIterator<Item = DeviceBattery>) -> Self {
        let mut card = Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            devices: Vec::new(),
            levels: Vec::new(),
            low: 20.,
            chosen: None,
            change: None,
            more: "more".into(),
            format: |v| format!("{v:.0}%"),
            run: 0.,
            waited: 0.,
            lively: true,
            places: Vec::new(),
            rows: Rect::ZERO,
            state_row: Rect::ZERO,
        };
        card.set_devices(devices);
        card
    }
    /// From this level on a battery is low. It is 20 without this.
    #[must_use]
    pub fn with_low(mut self, level: f64) -> Self {
        if level.is_finite() {
            self.low = level.clamp(1., 90.);
        }
        self
    }
    /// Writes a level your way. It is "82%" without this.
    #[must_use]
    pub fn with_format(mut self, format: fn(f64) -> String) -> Self {
        self.format = format;
        self
    }
    /// The word behind the number of devices for which there is no room.
    #[must_use]
    pub fn with_more_word(mut self, more: impl Into<String>) -> Self {
        self.more = more.into();
        self
    }
    /// The device with the light on it.
    #[must_use]
    pub fn with_chosen(mut self, device: usize) -> Self {
        self.set_chosen(Some(device));
        self
    }
    /// Replaces the devices. Levels glide when their number stays the same.
    pub fn set_devices(&mut self, devices: impl IntoIterator<Item = DeviceBattery>) {
        self.devices = devices.into_iter().collect();
        if self.levels.len() != self.devices.len() {
            let still =
                |d: &DeviceBattery| Animated::new(d.part(), Pace::Slow, Easing::EaseInOutCubic);
            self.levels = self.devices.iter().map(still).collect();
            self.chosen = None;
        }
    }
    /// Puts the light on a device. With `None` it is on the one that needs charging first.
    pub fn set_chosen(&mut self, device: Option<usize>) {
        self.chosen = device.filter(|i| *i < self.devices.len());
    }
    /// The device that needs charging first: the emptiest that is in reach and not charging.
    #[must_use]
    pub fn lowest(&self) -> Option<usize> {
        self.by_need().first().copied()
    }
    /// The device a person has chosen since the last call.
    pub fn take_chosen(&mut self) -> Option<usize> {
        self.change.take()
    }
    card_methods!();

    /// All devices, the one that needs charging first at the front.
    fn by_need(&self) -> Vec<usize> {
        let mut all: Vec<_> = (0..self.devices.len()).collect();
        let need = |i: &usize| {
            let d = &self.devices[*i];
            let rests = d.charging || d.away || d.level.is_none();
            (rests, d.level.unwrap_or(101.))
        };
        all.sort_by(|a, b| {
            let (a, b) = (need(a), need(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        all
    }
    fn bright(&self) -> Option<usize> {
        self.chosen.or_else(|| self.lowest())
    }
    fn act(&mut self, act: Act) {
        if let Act::Press(i) = act {
            self.chosen = Some(i);
            self.change = Some(i);
        }
    }
    fn say(&self, d: &DeviceBattery) -> String {
        match d.level.filter(|_| self.card.state().has_value()) {
            Some(level) => (self.format)(level),
            None => "–".into(),
        }
    }
    /// Everything on the card in one sentence.
    fn summary(&self) -> String {
        let state = self.card.state();
        let mut parts: Vec<String> = Vec::new();
        if state.has_value() {
            let of = |i: usize| self.devices.get(i);
            parts.extend(self.by_need().into_iter().filter_map(of).map(|d| {
                let mut out = format!("{} {}", d.name, self.say(d));
                if !d.note.is_empty() {
                    out += &format!(" ({})", d.note);
                }
                out
            }));
        }
        parts.extend(state.words().map(str::to_owned));
        crate::untrusted::display_text(&parts.join(", ")).into_owned()
    }
    /// Green while there is enough, amber when it gets low and red when it is nearly empty.
    fn color(&self, level: f32, t: &Theme) -> Color {
        let (level, low) = (level * 100., self.low as f32);
        let k = if level >= low {
            0.55 * (1. - (level - low) / (low * 1.5)).clamp(0., 1.)
        } else {
            0.6 + 0.4 * (1. - level / low)
        };
        grade(t, k)
    }
    fn is_charging(&self) -> bool {
        self.card.state().is_live()
            && self.places.iter().any(|p| {
                let d = &self.devices[p.device];
                d.charging && !d.away
            })
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let area = r.inset(Insets::all(GlanceCard::margin(t)));
        let inner = self.card.content(t);
        let mut shown = self.by_need();
        shown.truncate(match size {
            GlanceSize::Small => 1,
            _ if self.devices.len() > ROOM => ROOM - 1,
            _ => ROOM,
        });
        shown.sort_unstable();
        let lost = !self.card.state().is_live();
        let (copy, meta) = (font::line_height(a.copy), font::line_height(a.meta));
        (self.rows, self.state_row) = (Rect::ZERO, Rect::ZERO);
        let bottom = match size {
            GlanceSize::Small => {
                let first = font::line_height(a.copy_lg);
                let y = inner.bottom() - first - s.s0_5 - meta;
                let title = Rect::new(inner.x, y, inner.width, first);
                let detail = Rect::new(inner.x, title.bottom() + s.s0_5, inner.width, meta);
                self.card.part(TITLE, title, ctx);
                self.card.part(DETAIL, detail, ctx);
                y - s.s2
            }
            GlanceSize::Medium => {
                let high = copy + meta;
                self.rows = Rect::new(area.x, inner.bottom() - high + s.s1, area.width, high);
                self.rows.y - s.s2
            }
            GlanceSize::Large => {
                let high = copy + s.s1_5;
                let more = usize::from(self.devices.len() > shown.len());
                let count = (shown.len() + more) as f32;
                let y = inner.bottom() - high * count + s.s0_5;
                self.rows = Rect::new(inner.x, y, inner.width, high * count);
                if lost {
                    self.state_row = Rect::new(inner.x, y - copy - s.s1, inner.width, copy);
                    self.state_row.y - s.s3
                } else {
                    y - s.s2 - s.s0_5
                }
            }
        };
        let picture = Rect::new(area.x, area.y, area.width, (bottom - area.y).max(0.));
        self.card.part(PICTURE, picture, ctx);
        // They all have the same measure, and what is free goes between them.
        let sizes: Vec<_> = shown
            .iter()
            .map(|i| self.devices[*i].shape.size())
            .collect();

        let tall = sizes.iter().map(|s| s.1).fold(1., f32::max);

        let share = match size {
            GlanceSize::Small => 0.72,
            _ => 0.68,
        };
        let foot = picture.height
            * if size == GlanceSize::Small {
                0.87
            } else {
                0.85
            };
        let mut high = picture.height * share / tall;
        if size == GlanceSize::Large {
            // Above them stands what the one with the light has left.
            let words = font::line_height(a.display) + copy + s.s3 + s.s4;
            high = high.min((foot - words) / tall);
        }
        // Behind the last one there may be a column for the number of the others.
        let others = size == GlanceSize::Medium && self.devices.len() > shown.len();
        let side = if others { s.s8 + s.s5 } else { 0. };
        let width = picture.width - side;
        // A column is as wide as its device, and never narrower than a finger.
        let least = if size == GlanceSize::Small {
            0.
        } else {
            ctx.control_height()
        };
        let own = |w: f32, unit: f32| (w * unit + s.s3).max(least);
        let whole = |unit: f32| sizes.iter().map(|(w, _)| own(*w, unit)).sum::<f32>();
        let mut unit = high.max(0.);
        while unit > 0.05 && whole(unit) > width {
            unit *= 0.98;
        }
        // What is free goes between them. In Medium, with words below, all get the same width
        // when that is enough for each.
        let count = sizes.len().max(1) as f32;
        let (free, same) = ((width - whole(unit)) / count, width / count);
        let even = size == GlanceSize::Medium && sizes.iter().all(|(w, _)| own(*w, unit) <= same);
        let mut x = 0.;
        self.places.clear();
        for (device, (w, _)) in shown.iter().zip(&sizes) {
            let own = if even { same } else { own(*w, unit) + free };
            self.places.push(Place {
                device: *device,
                foot: Point::new(x + own * 0.5, foot),
                unit,
                column: Rect::new(x, 0., own, picture.height),
            });
            x += own;
        }
        self.controls.start();
        if size == GlanceSize::Small {
            return;
        }
        let can = self.usable();
        let bright = self.bright();
        for p in &self.places {
            let d = &self.devices[p.device];
            // Medium also takes a press on the words below.
            let high = if size == GlanceSize::Medium {
                area.height
            } else {
                picture.height
            };
            let place = Rect::new(area.x + p.column.x, area.y, p.column.width, high);
            let mut name = format!("{} {}", d.name, self.say(d));
            if !d.note.is_empty() {
                name += &format!(", {}", d.note);
            }
            let deed = Deed::Pick(bright == Some(p.device));
            self.controls.add(p.device, place, name, deed, can);
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let n = &t.palette.neutral_scale;
        let dark = t.mode == ThemeMode::Dark;
        let state = self.card.state();
        c.fill_rect(r, n.step(if dark { 2 } else { 3 }));
        let Some(first) = self.places.first() else {
            return;
        };
        let bright = self.bright();
        let level = |i: usize| {
            if t.motion.reduced {
                self.devices[i].part()
            } else {
                self.levels[i].value()
            }
        };
        let ground = r.y + first.foot.y;
        // The light of the one that matters falls on the wall and on the table.
        for p in self.places.iter().filter(|p| Some(p.device) == bright) {
            let d = &self.devices[p.device];
            if d.level.is_some() && state.has_value() && !d.away {
                let color = state.tint(self.color(level(p.device), t), t);
                let (_, tall) = d.shape.size();
                let at = Point::new(r.x + p.foot.x, ground - tall * p.unit * 0.5);
                let reach = r.height * 0.95;
                light(
                    c,
                    r,
                    0.,
                    at,
                    Point::new(reach, reach),
                    color,
                    if dark { 0.5 } else { 0.55 },
                );
            }
        }
        let table = n.step(if dark { 4 } else { 1 });
        c.fill_rect(
            Rect::new(r.x, ground, r.width, r.bottom() - ground),
            table.with_alpha(0.72),
        );
        c.fill_rect(
            Rect::new(r.x, ground, r.width, t.border_width()),
            n.step(if dark { 6 } else { 5 }).with_alpha(0.8),
        );
        for p in &self.places {
            let d = &self.devices[p.device];
            let foot = Point::new(r.x + p.foot.x, ground);
            let known = d.level.is_some() && state.has_value();
            let color = state.tint(self.color(level(p.device), t), t);
            let ink = Ink::new(color, known, d.away, t);
            let run = (d.charging && !d.away && state.is_live()).then_some(self.run);
            let part = if known { level(p.device) } else { 0. };
            paint_device(c, d.shape, (foot, p.unit), (part, run), &ink, t);
            if d.charging && known {
                // A bolt in front of it.
                let (_, tall) = d.shape.size();
                let side = (24. * p.unit).clamp(t.spacing.s3, t.spacing.s6);
                let o = Point::new(foot.x, ground - tall * p.unit * bolt_at(d.shape));
                c.fill_circle(o, side * 0.62, ink.body);
                let place = Rect::new(
                    o.x - side * 0.42,
                    o.y - side * 0.42,
                    side * 0.84,
                    side * 0.84,
                );
                draw_sign(
                    c,
                    place,
                    Sign::Bolt,
                    (side * 0.09).max(1.),
                    color.mix(paper(t), 0.5),
                );
            }
        }
    }
    fn paint_columns(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let a = t.type_scale;
        let state = self.card.state();
        let top = font::line_height(a.copy);
        let bright = self.bright();
        for p in &self.places {
            let d = &self.devices[p.device];
            let cell = Rect::new(self.rows.x + p.column.x, self.rows.y, p.column.width, top);
            let ink = if d.away {
                t.palette.muted
            } else {
                state.ink(t)
            };
            let bold = (a.copy, FontWeight::SemiBold);
            text(c, t, cell, &self.say(d), bold, ink.with_alpha(seen), 0.5);
            if state.is_live() {
                let low = Rect::new(
                    cell.x + 2.,
                    cell.bottom(),
                    cell.width - 4.,
                    self.rows.height - top,
                );
                let on = bright == Some(p.device);
                let ink = if on { t.palette.text } else { t.palette.muted };
                text(
                    c,
                    t,
                    low,
                    &d.name,
                    (a.meta, FontWeight::Regular),
                    ink.with_alpha(seen),
                    0.5,
                );
            }
        }
        let left = self.devices.len() - self.places.len();
        if let Some(last) = self.places.last().filter(|_| left > 0) {
            let x = self.rows.x + last.column.right();
            let cell = Rect::new(x, self.rows.y, self.rows.right() - x, top);
            let ink = t.palette.muted.with_alpha(seen);
            text(
                c,
                t,
                cell,
                &format!("+{left}"),
                (a.copy, FontWeight::SemiBold),
                ink,
                0.5,
            );
            if state.is_live() {
                let low = Rect::new(x, cell.bottom(), cell.width, self.rows.height - top);
                text(
                    c,
                    t,
                    low,
                    &self.more,
                    (a.meta, FontWeight::Regular),
                    ink,
                    0.5,
                );
            }
        }
        if !state.is_live() {
            let words = state.words().unwrap_or_default();
            let width = font::measure_text(words, a.meta, FontWeight::Regular)
                .width
                .ceil();
            let whole = (width + a.meta + t.spacing.s1 + 1.).min(self.rows.width);
            let x = self.rows.center().x - whole * 0.5;
            let row = Rect::new(x, self.rows.y + top, whole, self.rows.height - top);
            self.card
                .paint_detail(c, row, "", a.meta, t.palette.muted.with_alpha(seen), t);
        }
    }
    fn paint_rows(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let state = self.card.state();
        let bright = self.bright();
        let left = self.devices.len() - self.places.len();
        let high = self.rows.height / (self.places.len() + usize::from(left > 0)).max(1) as f32;
        let bold = FontWeight::SemiBold;
        let measure = |s: &str, w| font::measure_text(s, a.copy, w).width.ceil() + 1.;
        // The notes begin on one line.
        let names = self.places.iter().map(|p| &self.devices[p.device].name);
        let names = names.map(|n| measure(n, bold)).fold(0., f32::max);
        let names = names.min(self.rows.width * 0.45);
        let values = self
            .places
            .iter()
            .map(|p| self.say(&self.devices[p.device]));
        let wide = values.map(|v| measure(&v, bold)).fold(0., f32::max);
        if left > 0 {
            let y = self.rows.bottom() - high;
            let row = Rect::new(self.rows.x, y, self.rows.width, high);
            let regular = (a.copy, FontWeight::Regular);
            let words = format!("+{left} {}", self.more);
            text(c, t, row, &words, regular, p.muted.with_alpha(seen), 0.);
        }
        for (i, place) in self.places.iter().enumerate() {
            let d = &self.devices[place.device];
            let row = Rect::new(
                self.rows.x,
                self.rows.y + high * i as f32,
                self.rows.width,
                high,
            );
            let on = bright == Some(place.device) && state.is_live();
            let weight = if on { bold } else { FontWeight::Regular };
            let ink = if d.away { p.muted } else { p.text };
            let value = self.say(d);

            let name = Rect::new(row.x, row.y, names, high);
            text(
                c,
                t,
                name,
                &d.name,
                (a.copy, weight),
                ink.with_alpha(seen),
                0.,
            );
            let number = Rect::new(row.right() - wide, row.y, wide, high);
            let ink = if d.away { p.muted } else { state.ink(t) };
            text(
                c,
                t,
                number,
                &value,
                (a.copy, bold),
                ink.with_alpha(seen),
                1.,
            );
            if state.is_live() {
                let x = name.right() + s.s3;
                let note = Rect::new(x, row.y, (number.x - s.s2 - x).max(0.), high);
                let regular = (a.copy, FontWeight::Regular);
                text(c, t, note, &d.note, regular, p.muted.with_alpha(seen), 0.);
            }
        }
        if !self.state_row.is_empty() {
            self.card
                .paint_detail(c, self.state_row, "", a.copy, p.muted.with_alpha(seen), t);
        }
    }
    /// In Large the wall says what the one with the light on it has left.
    fn paint_wall(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, seen: f32) {
        let Some(d) = self.bright().and_then(|i| self.devices.get(i)) else {
            return;
        };
        let state = self.card.state();
        if self.card.size() != GlanceSize::Large || !state.has_value() {
            return;
        }
        let (a, s) = (t.type_scale, t.spacing);
        let ink = state.ink(t).with_alpha(seen);
        let first = font::line_height(a.display);
        let x = r.x + s.s2;
        let row = Rect::new(x, r.y + s.s2, r.right() - s.s2 - x, first);
        text(
            c,
            t,
            row,
            &self.say(d),
            (a.display, FontWeight::SemiBold),
            ink,
            0.,
        );
        let row = Rect::new(x, row.bottom(), row.width, font::line_height(a.copy));
        text(c, t, row, &d.name, (a.copy, FontWeight::Medium), ink, 0.);
    }
}

/// How high the bolt is on a device, as a part of its height.
const fn bolt_at(shape: DeviceShape) -> f32 {
    match shape {
        DeviceShape::Laptop => 0.57,
        DeviceShape::Earbuds => 0.3,
        DeviceShape::Headphones => 0.42,
        DeviceShape::Mouse => 0.4,
        _ => 0.5,
    }
}

/// The colors a device is drawn with.
struct Ink {
    /// The housing, and the light on its edge.
    body: Color,
    edge: Color,
    /// The empty and the full part of the battery.
    empty: Color,
    full: Color,
    shade: Color,
}
impl Ink {
    fn new(color: Color, known: bool, away: bool, t: &Theme) -> Self {
        let n = &t.palette.neutral_scale;
        let dark = t.mode == ThemeMode::Dark;
        let wall = n.step(if dark { 2 } else { 3 });
        let body = if dark { n.step(9) } else { n.step(12) };
        let glass = n.step(if dark { 1 } else { 2 });
        // What is out of reach steps back.
        let far = if away { 0.6 } else { 0. };
        let empty = glass.mix(color, if known { 0.24 } else { 0. });
        Self {
            body: body.mix(wall, far),
            edge: body.mix(paper(t), 0.35).mix(wall, far),
            empty: empty.mix(wall, far),
            full: color.mix(wall, far),
            shade: n
                .step(if dark { 1 } else { 12 })
                .with_alpha(if dark { 0.5 } else { 0.16 }),
        }
    }
}
/// Draws a device that stands on `foot`. Its glass is full up to `part`, and light rises in it
/// while it is charging.
fn paint_device(
    c: &mut Canvas<'_>,
    shape: DeviceShape,
    (foot, u): (Point, f32),
    (part, run): (f32, Option<f32>),
    ink: &Ink,
    t: &Theme,
) {
    let (w, _) = shape.size();
    // From the middle of the foot, upwards.
    let at = |x: f32, y: f32, w: f32, h: f32| {
        Rect::new(
            foot.x + (x - w * 0.5) * u,
            foot.y - (y + h) * u,
            w * u,
            h * u,
        )
    };
    let round = |r: f32| CornerRadii::all(r * u);
    let gauge = |c: &mut Canvas<'_>, r: Rect, radius: f32| {
        let radii = round(radius);
        c.fill_rounded_rect(r, radii, ink.empty);
        if part <= 0. {
            return;
        }
        let y = r.bottom() - r.height * part;
        c.push_clip(Rect::new(r.x, y, r.width, r.bottom() - y));
        c.fill_rounded_rect(r, radii, ink.full);
        c.pop_clip();
        let bar = |c: &mut Canvas<'_>, from: f32, to: f32, alpha: f32| {
            let (from, to) = (from.max(y), to.min(r.bottom()));
            if to > from {
                c.push_clip(Rect::new(r.x, from, r.width, to - from));
                c.fill_rounded_rect(r, radii, paper(t).with_alpha(alpha));
                c.pop_clip();
            }
        };
        if let Some(run) = run {
            // Three steps make a soft edge.
            let high = r.height * 0.3;
            let top = r.bottom() - (r.bottom() - y + high) * run;
            for i in 0..3 {
                let less = high * 0.17 * i as f32;
                bar(c, top + less, top + high - less, 0.11);
            }
        }
        // The surface catches light.
        if part < 0.995 {
            bar(c, y, y + (1.6 * u).max(1.), 0.45);
        }
    };
    // A soft shadow on the table.
    let dark = at(0., -3.4, w * 0.96, 5.);
    c.fill_rounded_rect(dark, round(2.5), ink.shade);
    let line = (1.2 * u).max(0.75);
    match shape {
        DeviceShape::Phone => {
            let r = at(0., 0., 48., 96.);
            c.fill_rounded_rect(r, round(11.), ink.body);
            c.stroke_rounded_rect(r, round(11.), line, ink.edge);
            gauge(c, at(0., 4., 40., 88.), 7.5);
            c.fill_rounded_rect(at(0., 84., 13., 4.), round(2.), ink.body);
        }
        DeviceShape::Tablet => {
            let r = at(0., 0., 76., 104.);
            c.fill_rounded_rect(r, round(9.), ink.body);
            c.stroke_rounded_rect(r, round(9.), line, ink.edge);
            gauge(c, at(0., 6., 64., 92.), 4.);
            c.fill_circle(at(0., 101., 0., 0.).center(), 1.3 * u, ink.edge);
        }
        DeviceShape::Laptop => {
            let r = at(0., 6., 112., 82.);
            c.fill_rounded_rect(r, round(7.), ink.body);
            c.stroke_rounded_rect(r, round(7.), line, ink.edge);
            gauge(c, at(0., 13., 102., 70.), 3.);
            c.fill_rounded_rect(at(0., 0., 136., 8.), round(4.), ink.body);
            c.fill_rounded_rect(at(0., 6., 136., 2.), round(1.), ink.edge);
            c.fill_rounded_rect(at(0., 5., 22., 3.), round(1.5), ink.body);
        }
        DeviceShape::Watch => {
            let strap = ink.body.mix(ink.edge, 0.3);
            c.fill_rounded_rect(at(0., 0., 31., 92.), round(7.), strap);
            for y in [6., 11.] {
                c.fill_circle(at(0., y, 0., 0.).center(), 1.2 * u, ink.body);
            }
            c.fill_rounded_rect(at(24., 48., 5., 11.), round(2.), ink.edge);
            let r = at(0., 19., 48., 54.);
            c.fill_rounded_rect(r, round(15.), ink.body);
            c.stroke_rounded_rect(r, round(15.), line, ink.edge);
            gauge(c, at(0., 23., 40., 46.), 11.);
        }
        DeviceShape::Earbuds => {
            for side in [-1., 1.] {
                c.fill_rounded_rect(at(side * 13., 38., 7., 22.), round(3.5), ink.edge);
                c.fill_circle(at(side * 14.5, 61., 0., 0.).center(), 8. * u, ink.edge);
                c.fill_circle(at(side * 11.5, 61., 0., 0.).center(), 3.4 * u, ink.body);
            }
            let r = at(0., 0., 66., 46.);
            c.fill_rounded_rect(r, round(19.), ink.body);
            c.stroke_rounded_rect(r, round(19.), line, ink.edge);
            gauge(c, at(0., 4., 58., 38.), 15.);
        }
        DeviceShape::Headphones => {
            let o = at(0., 50., 0., 0.).center();
            band(c, o, 35. * u, 7. * u, [-0.27, 0.27], ink.body);
            band(c, o, 37. * u, 1.6 * u, [-0.2, 0.2], ink.edge);
            for side in [-1., 1.] {
                let r = at(side * 30., 4., 24., 50.);
                c.fill_rounded_rect(r, round(11.), ink.body);
                c.stroke_rounded_rect(r, round(11.), line, ink.edge);
                gauge(c, at(side * 30., 8., 16., 42.), 7.5);
            }
        }
        DeviceShape::Mouse => {
            let r = at(0., 0., 48., 78.);
            c.fill_rounded_rect(r, round(23.), ink.body);
            c.stroke_rounded_rect(r, round(23.), line, ink.edge);
            gauge(c, at(0., 4., 40., 70.), 19.5);
            c.fill_rounded_rect(at(0., 50., 5., 15.), round(2.5), ink.body);
        }
        DeviceShape::Keyboard => {
            let r = at(0., 0., 132., 48.);
            c.fill_rounded_rect(r, round(7.), ink.body);
            c.stroke_rounded_rect(r, round(7.), line, ink.edge);
            gauge(c, at(0., 4., 124., 40.), 3.5);
            // The keys are what the lines between them leave.
            for y in [13., 23., 33.] {
                c.fill_rect(at(0., y, 124., 1.8), ink.body);
            }
            for (row, shift) in [(34., 0.), (24.5, 4.), (14.5, 8.)] {
                for i in -5_i8..=5 {
                    let x = f32::from(i) * 11.4 + shift - 4.;
                    c.fill_rect(at(x, row, 1.8, 10.), ink.body);
                }
            }
            for x in [-36., 34.] {
                c.fill_rect(at(x, 4., 1.8, 9.), ink.body);
            }
        }
        DeviceShape::Speaker => {
            let r = at(0., 0., 58., 88.);
            c.fill_rounded_rect(r, round(13.), ink.body);
            c.stroke_rounded_rect(r, round(13.), line, ink.edge);
            gauge(c, at(0., 4., 50., 80.), 9.5);
            for (y, r) in [(29., 17.), (64., 8.)] {
                let o = at(0., y, 0., 0.).center();
                c.fill_circle(o, r * u, ink.body);
                c.fill_circle(o, r * 0.55 * u, ink.edge);
            }
        }
        DeviceShape::Other => {
            c.fill_rounded_rect(at(0., 76., 18., 8.), round(3.), ink.body);
            let r = at(0., 0., 48., 78.);
            c.fill_rounded_rect(r, round(10.), ink.body);
            c.stroke_rounded_rect(r, round(10.), line, ink.edge);
            gauge(c, at(0., 4., 40., 70.), 6.5);
        }
    }
}

impl Widget for DeviceBatteries {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.lively = !ctx.theme.motion.reduced;
        self.arrange(r, ctx);
        let p = &ctx.theme.palette;
        let name = self.summary();
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(&name))
            .with_contrast(p.muted, p.surface, false)
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let seen = self.seen(t);
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let picture = self.card.drawn(PICTURE);
        self.card.paint_picture(c, picture, None, t, |c, r| {
            self.paint_scene(c, r, ctx);
            self.paint_wall(c, r, t, seen);
        });
        match self.card.size() {
            GlanceSize::Small => {
                let a = t.type_scale;
                let first = self.places.first().map(|p| &self.devices[p.device]);
                let value = first.map_or_else(|| "–".into(), |d| self.say(d));
                let bold = (a.copy_lg, FontWeight::SemiBold);
                let ink = self.card.state().ink(t);
                text(c, t, self.card.drawn(TITLE), &value, bold, ink, 0.);
                let name = first.map_or("", |d| d.name.as_str());
                let name = crate::untrusted::display_text(name);
                let place = self.card.drawn(DETAIL);
                self.card
                    .paint_detail(c, place, &name, a.meta, t.palette.muted, t);
            }
            GlanceSize::Medium => self.paint_columns(c, t, seen),
            GlanceSize::Large => self.paint_rows(c, t, seen),
        }
        // The ring goes around what one presses.
        for p in &self.places {
            if self.controls.look(self.id, p.device, ctx).focus {
                let high = if self.card.size() == GlanceSize::Medium {
                    self.rows.bottom() + t.spacing.s2 - picture.y
                } else {
                    picture.height
                };
                let r = Rect::new(picture.x + p.column.x, picture.y, p.column.width, high);
                let r = r.inflate(-t.spacing.s1);
                let round = CornerRadii::all(t.radii.lg);
                c.draw_focus_ring(r, round, t.focus_width, 0., t.palette.focus);
            }
        }
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.moves() || (self.lively && self.is_charging())
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        (!self.moves() && self.is_charging()).then_some(FRAME)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        let motion = &ctx.theme.motion;
        self.lively = !motion.reduced;
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, motion);
            if self.lively && self.is_charging() {
                self.waited += dt_ms.max(0.);
                if self.waited >= FRAME - 1. {
                    let seconds = std::mem::take(&mut self.waited).min(100.) / 1000.;
                    self.run = (self.run + seconds / 2.6).fract();
                    response.needs_repaint = true;
                }
            }
        }
        for (level, device) in self.levels.iter_mut().zip(&self.devices) {
            response = response.merge(tick(level, device.part(), e, ctx.theme));
        }
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
impl DeviceBatteries {
    /// Whether something is on its way to its place.
    fn moves(&self) -> bool {
        let still = |(level, d): (&Animated<f32>, &DeviceBattery)| level.value() == d.part();
        self.card.is_moving() || !self.levels.iter().zip(&self.devices).all(still)
    }
}
