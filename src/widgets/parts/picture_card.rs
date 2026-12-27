//! A card with pictures to swipe through, a price, stars and a heart.
use super::*;
use crate::{
    platform::{Haptic, haptic},
    scene::ImageData,
    theme::ThemeMode,
    theme_presets::data_color,
    widgets::phone::{Glide, give, taken},
};
use std::sync::Arc;

const OPEN: usize = 1;
const SAVE: usize = 2;
const BACK: usize = 3;
const ON: usize = 4;
const DOTS: usize = 5;

/// A picture of a [`PictureCard`].
#[derive(Clone, Debug)]
pub enum CardPicture {
    /// It is on its way.
    Loading,
    /// It is there.
    Ready(Arc<ImageData>),
    /// It did not come, or there is none.
    Missing,
}

/// How a [`PictureCard`] lies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PictureLayout {
    /// The picture above the words. The usual one for a grid or a [`Shelf`].
    #[default]
    Tall,
    /// A small picture beside the words, for a list or a narrow place.
    Row,
    /// The words on the picture, for the one thing a page begins with.
    Cover,
}

/// The words of a [`PictureCard`]. `{}` is replaced.
#[derive(Clone, Debug)]
pub struct PictureWords {
    /// The heart when it is empty. `{}` is the title.
    pub save: String,
    /// The heart when it is full.
    pub saved: String,
    /// The button to the picture before.
    pub back: String,
    /// The button to the next picture.
    pub on: String,
    /// The pictures.
    pub pictures: String,
    /// The average of the stars.
    pub rating: String,
    /// Before a price that is no longer asked.
    pub before: String,
}
impl Default for PictureWords {
    fn default() -> Self {
        Self {
            save: "Save {}".into(),
            saved: "{} is saved".into(),
            back: "Picture before".into(),
            on: "Next picture".into(),
            pictures: "Pictures".into(),
            rating: "{} of 5 stars".into(),
            before: "before {}".into(),
        }
    }
}

/// Something to choose by its pictures: a room, a coat, a record, a dish.
///
/// Several pictures are swiped or turned with two buttons, and the dots say how many there are.
/// A picture may come later, or not at all, and the card keeps its size. The whole card is one
/// button; the heart is another.
///
/// ```
/// use rusty_gui::{CardPicture, PictureCard};
///
/// let mut card = PictureCard::new("Pier House")
///     .with_pictures([CardPicture::Loading, CardPicture::Loading])
///     .with_text("Two rooms by the water")
///     .with_price("$84", "a night")
///     .with_rating(4.8, "312")
///     .with_saved(false);
///
/// // After an event:
/// if card.was_opened() {
///     println!("show the house");
/// }
/// if let Some(saved) = card.take_saved() {
///     println!("saved: {saved}");
/// }
/// ```
#[derive(Debug)]
pub struct PictureCard {
    id: WidgetId,
    bounds: Rect,
    picture: Rect,
    words: Rect,
    title: String,
    text: String,
    badge: String,
    price: [String; 2],
    old: String,
    rating: Option<(f32, String)>,
    saved: Option<bool>,
    gone: String,
    pictures: Vec<CardPicture>,
    layout: PictureLayout,
    aspect: f32,
    swipes: bool,
    says: PictureWords,
    page: usize,
    at: Animated<f32>,
    raw: f32,
    glide: Glide,
    beat: Animated<f32>,
    opened: bool,
    changed: Option<bool>,
    controls: Controls,
    hovered: bool,
}
impl PictureCard {
    /// A card with this title and no picture yet.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            picture: Rect::ZERO,
            words: Rect::ZERO,
            title: title.into(),
            text: String::new(),
            badge: String::new(),
            price: Default::default(),
            old: String::new(),
            rating: None,
            saved: None,
            gone: String::new(),
            pictures: vec![CardPicture::Missing],
            layout: PictureLayout::Tall,
            aspect: 4. / 3.,
            swipes: true,
            says: PictureWords::default(),
            page: 0,
            at: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            raw: 0.,
            glide: Glide::default(),
            beat: Animated::new(1., Pace::Normal, Easing::EaseOutCubic),
            opened: false,
            changed: None,
            controls: Controls::default(),
            hovered: false,
        }
    }
    /// The pictures, the most important one first.
    #[must_use]
    pub fn with_pictures(mut self, pictures: impl IntoIterator<Item = CardPicture>) -> Self {
        let pictures: Vec<_> = pictures.into_iter().collect();
        if !pictures.is_empty() {
            self.pictures = pictures;
        }
        self
    }
    /// One picture that is there already.
    #[must_use]
    pub fn with_picture(self, picture: Arc<ImageData>) -> Self {
        self.with_pictures([CardPicture::Ready(picture)])
    }
    /// A line or two below the title.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
    /// A short word on the picture, such as "New".
    #[must_use]
    pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = badge.into();
        self
    }
    /// The price as you write it, and what it is for, which may be empty.
    #[must_use]
    pub fn with_price(mut self, price: impl Into<String>, unit: impl Into<String>) -> Self {
        self.price = [price.into(), unit.into()];
        self
    }
    /// The price from before, struck through.
    #[must_use]
    pub fn with_old_price(mut self, price: impl Into<String>) -> Self {
        self.old = price.into();
        self
    }
    /// The average of up to five stars, and how many people gave some.
    #[must_use]
    pub fn with_rating(mut self, stars: f32, people: impl Into<String>) -> Self {
        self.rating = stars
            .is_finite()
            .then(|| (stars.clamp(0., 5.), people.into()));
        self
    }
    /// Adds a heart that is full or empty.
    #[must_use]
    pub fn with_saved(mut self, saved: bool) -> Self {
        self.saved = Some(saved);
        self
    }
    /// It cannot be had: "Sold out". The card can still be opened.
    #[must_use]
    pub fn with_sold_out(mut self, words: impl Into<String>) -> Self {
        self.gone = words.into();
        self
    }
    /// How it lies.
    #[must_use]
    pub fn with_layout(mut self, layout: PictureLayout) -> Self {
        self.layout = layout;
        self
    }
    /// The width of the picture for each unit of its height. A cover of a record has 1.
    #[must_use]
    pub fn with_aspect(mut self, aspect: f32) -> Self {
        if aspect.is_finite() && aspect > 0.1 {
            self.aspect = aspect;
        }
        self
    }
    /// Whether a swipe turns the pictures. Switch it off for cards on a [`Shelf`], where a swipe
    /// moves the shelf.
    #[must_use]
    pub fn with_swipes(mut self, swipes: bool) -> Self {
        self.swipes = swipes;
        self
    }
    /// The words in another language.
    #[must_use]
    pub fn with_words(mut self, words: PictureWords) -> Self {
        self.says = words;
        self
    }
    /// The picture that was on its way.
    pub fn set_picture(&mut self, index: usize, picture: CardPicture) {
        if let Some(old) = self.pictures.get_mut(index) {
            *old = picture;
        }
    }
    /// Fills the heart, or empties it when your server says no.
    pub fn set_saved(&mut self, saved: bool) {
        self.saved = Some(saved);
    }
    /// It cannot be had, or can again when the words are empty.
    pub fn set_sold_out(&mut self, words: impl Into<String>) {
        self.gone = words.into();
    }
    /// Another price.
    pub fn set_price(&mut self, price: impl Into<String>, unit: impl Into<String>) {
        self.price = [price.into(), unit.into()];
    }
    /// The title.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }
    /// Which picture shows.
    #[must_use]
    pub fn page(&self) -> usize {
        self.page
    }
    /// Whether the card was pressed since the last call.
    pub fn was_opened(&mut self) -> bool {
        std::mem::take(&mut self.opened)
    }
    /// The heart when a person pressed it since the last call.
    pub fn take_saved(&mut self) -> Option<bool> {
        self.changed.take()
    }

    fn turn(&mut self, to: usize) {
        self.page = to.min(self.pictures.len() - 1);
    }
    fn act(&mut self, act: Act, _: &UiContext<'_>) {
        let last = self.pictures.len() - 1;
        match act {
            Act::Press(OPEN) => self.opened = true,
            Act::Press(SAVE) => {
                let saved = !self.saved.unwrap_or(false);
                (self.saved, self.changed) = (Some(saved), Some(saved));
                self.beat.snap_to(0.);
                haptic(Haptic::Selection);
            }
            Act::Press(BACK) => self.turn(if self.page == 0 { last } else { self.page - 1 }),
            Act::Press(ON) => self.turn(if self.page == last { 0 } else { self.page + 1 }),
            Act::Drag(DOTS, pos) => {
                let r = self.controls.rect(DOTS);
                let k = (pos.x - r.x) / r.width.max(1.);
                self.turn((k.max(0.) * self.pictures.len() as f32) as usize);
            }
            Act::Step(DOTS, by) => self.turn(self.page.saturating_add_signed(by.signum() as isize)),
            Act::End(DOTS, end) => self.turn(if end { last } else { 0 }),
            Act::Set(DOTS, v) => self.turn((v - 1.).max(0.) as usize),
            _ => {}
        }
    }
    fn follow(&mut self, by: f32) {
        self.glide.moved(by);
        self.raw += by / self.picture.width.max(1.);
        let end = (self.pictures.len() - 1) as f32;
        let shown = if self.raw < 0. {
            give(self.raw)
        } else if self.raw > end {
            end + give(self.raw - end)
        } else {
            self.raw
        };
        self.at.snap_to(shown);
    }
    /// Swipes that begin on the picture. `None` for everything else.
    fn swipe(&mut self, e: &Event) -> Option<EventResponse> {
        if !self.swipes || self.pictures.len() < 2 {
            return None;
        }
        match *e {
            Event::ScrollPhase { pos, .. } => {
                let mine = self.glide.mine() || self.glide.tail();
                if !mine && !self.picture.contains_half_open(pos) {
                    return None;
                }
                let held = self.at.value() != self.page as f32;
                let end = self.at.value().clamp(0., (self.pictures.len() - 1) as f32);
                self.raw = end + taken(self.at.value() - end);
                if let Some(thrown) = self.glide.phase(e, held) {
                    let at = self.at.value();
                    let to = if thrown > 0. {
                        at.floor() + 1.
                    } else if thrown < 0. {
                        at.ceil() - 1.
                    } else {
                        at.round()
                    };
                    let here = self.page as f32;
                    self.turn(to.clamp((here - 1.).max(0.), here + 1.) as usize);
                    return Some(EventResponse::HANDLED_REPAINT);
                }
                (mine || self.glide.mine()).then_some(EventResponse::IGNORED)
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } => {
                if self.glide.mine() {
                    self.follow(delta_x);
                    return Some(EventResponse::HANDLED_REPAINT);
                }
                if self.glide.tail() {
                    return Some(EventResponse {
                        handled: true,
                        ..EventResponse::IGNORED
                    });
                }
                if !self.glide.open() || !self.picture.contains_half_open(pos) {
                    return None;
                }
                if delta_y.abs() >= delta_x.abs() {
                    self.glide.leave_inside();
                    return None;
                }
                self.glide.take();
                self.raw = self.at.value();
                self.follow(delta_x);
                Some(EventResponse::HANDLED_REPAINT)
            }
            _ => None,
        }
    }
    fn is_cover(&self) -> bool {
        self.layout == PictureLayout::Cover
    }
    fn text_size(t: &Theme) -> f32 {
        t.type_scale.copy
    }
    fn title_size(&self, t: &Theme) -> f32 {
        match self.layout {
            PictureLayout::Cover => t.type_scale.heading,
            _ => t.type_scale.copy_lg,
        }
    }
    /// The title in the room that the stars leave, the text, and how high it all is.
    fn set_words(&self, wide: f32, t: &Theme) -> (TextLayout, TextLayout, f32) {
        let s = t.spacing;
        let title = wrap(
            &self.title,
            (self.title_size(t), FontWeight::SemiBold),
            if self.stars_aside() {
                wide
            } else {
                wide - self.stars_width(t)
            },
        );
        let text = wrap(&self.text, (Self::text_size(t), FontWeight::Regular), wide);
        let mut high = lines_height(&title, 2);
        if !self.text.is_empty() {
            high += s.s0_5 + lines_height(&text, 2);
        }
        if !self.price[0].is_empty() {
            high += s.s1 + font::line_height(t.type_scale.copy_lg);
        }
        (title, text, high)
    }
    /// In a row the stars stand over the heart, so that a name keeps its line on a phone.
    fn stars_aside(&self) -> bool {
        self.layout == PictureLayout::Row && self.saved.is_some() && self.rating.is_some()
    }
    fn stars_width(&self, t: &Theme) -> f32 {
        if self.rating.is_none() {
            return 0.;
        }
        let size = Self::text_size(t);
        let words = font::measure_text(&self.stars(), size, FontWeight::Medium).width;
        words.ceil() + size + t.spacing.s1 + t.spacing.s2
    }
    fn stars(&self) -> String {
        self.rating
            .as_ref()
            .map_or_else(String::new, |(stars, _)| format!("{stars:.1}"))
    }
    fn spoken(&self) -> String {
        let mut all = vec![self.title.clone(), self.text.clone(), self.badge.clone()];
        all.push(self.gone.clone());
        all.push(self.price.join(" ").trim().to_owned());
        if !self.old.is_empty() {
            all.push(self.says.before.replace("{}", &self.old));
        }
        if let Some((stars, people)) = &self.rating {
            all.push(self.says.rating.replace("{}", &format!("{stars:.1}")));
            all.push(people.clone());
        }
        all.retain(|w| !w.is_empty());
        all.join(", ")
    }
    fn paint_pictures(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let r = self.picture;
        let round = self.round(t);
        c.fill_rounded_rect(r, round, p.surface_sunken);
        let at = self.at.value();
        for (i, picture) in self.pictures.iter().enumerate() {
            let x = r.x + (i as f32 - at) * r.width;
            let own = Rect { x, ..r };
            let Some(seen) = own.intersection(&r) else {
                continue;
            };
            // Only the corners of the frame are round, not those where two pictures meet.
            let (left, right) = (seen.x <= r.x + 0.5, seen.right() >= r.right() - 0.5);
            let pick = |on: bool, v: f32| if on { v } else { 0. };
            let corners = CornerRadii {
                top_left: pick(left, round.top_left),
                bottom_left: pick(left, round.bottom_left),
                top_right: pick(right, round.top_right),
                bottom_right: pick(right, round.bottom_right),
            };
            match picture {
                CardPicture::Ready(data) if !data.is_empty() => {
                    let (w, h) = (data.width() as f32, data.height() as f32);
                    let k = (r.width / w).max(r.height / h);
                    let (w, h) = (w * k, h * k);
                    let map = Rect::new(own.center().x - w * 0.5, r.center().y - h * 0.5, w, h);
                    let faint = if self.gone.is_empty() { 1. } else { 0.45 };
                    c.draw_shared_image(data, map, seen, corners, faint);
                }
                CardPicture::Loading => {
                    let tone = p.surface_sunken.mix(p.text, 0.05);
                    c.fill_rounded_rect(seen, corners, tone);
                    let side = (r.height * 0.22).clamp(s.s4, s.s8 * 1.5);
                    c.push_clip(seen);
                    let ink = p.border_strong.with_alpha(0.7);
                    draw_icon(c, middle(own, side), IconName::Picture, t.focus_width, ink);
                    c.pop_clip();
                }
                _ => {
                    let side = (r.height * 0.22).clamp(s.s4, s.s8 * 1.5);
                    c.push_clip(seen);
                    let o = middle(own, side);
                    draw_icon(c, o, IconName::Picture, t.focus_width, p.muted);
                    let (a, b) = (o.inflate(s.s1), t.focus_width);
                    let from = Point::new(a.x, a.bottom());
                    c.draw_line(from, Point::new(a.right(), a.y), b * 2.5, p.surface_sunken);
                    c.draw_line(from, Point::new(a.right(), a.y), b, p.muted);
                    c.pop_clip();
                }
            }
        }
        if t.mode == ThemeMode::Dark {
            c.stroke_rounded_rect(r, round, t.border_width(), p.border_subtle);
        }
    }
    fn round(&self, t: &Theme) -> CornerRadii {
        CornerRadii::all(match self.layout {
            PictureLayout::Row => t.radii.lg,
            _ => t.radii.xl,
        })
    }
    fn paint_dots(&self, c: &mut Canvas<'_>, t: &Theme) {
        let n = self.pictures.len();
        if n < 2 || self.layout == PictureLayout::Row {
            return;
        }
        let (s, r) = (t.spacing, self.picture);
        let shown = n.min(7);
        let step = s.s2 + s.s1;
        // Of many pictures only the dots around the one that shows.
        let from = (self.at.value() - 3.).clamp(0., (n - shown) as f32);
        let wide = step * shown as f32;
        let y = if self.is_cover() {
            r.y + s.s4
        } else {
            r.bottom() - s.s3
        };
        let plate = Rect::new(
            r.center().x - wide * 0.5 - s.s1,
            y - s.s1_5,
            wide + s.s2,
            s.s3,
        );
        let night = t.palette.scrim;
        c.fill_rounded_rect(
            plate,
            CornerRadii::all(plate.height * 0.5),
            night.with_alpha(0.42),
        );
        c.push_clip(plate);
        for i in 0..n {
            let near = 1. - (i as f32 - self.at.value()).abs().min(1.);
            let x = plate.x + s.s1 + step * (i as f32 - from + 0.5);
            let ink = paper(t).with_alpha(0.55 + 0.45 * near);
            c.fill_circle(Point::new(x, y), s.s0_5 + near, ink);
        }
        c.pop_clip();
    }
    fn paint_words(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let r = self.words;
        let (title, text, high) = self.set_words(r.width, t);
        let cover = self.is_cover();
        let (ink, quiet) = if cover {
            (paper(t), paper(t).with_alpha(0.86))
        } else {
            (p.text, p.muted)
        };
        let free = r.height - high;
        let mut y = match self.layout {
            PictureLayout::Tall => r.y,
            PictureLayout::Row => r.y + free * 0.5,
            PictureLayout::Cover => r.y + free,
        };
        draw_lines(c, &title, Rect { y, ..r }, 2, ink);
        if self.stars_width(t) > 0. {
            let size = Self::text_size(t);
            let line = font::line_height(self.title_size(t));
            let wide = self.stars_width(t) - s.s2;
            let right = if self.stars_aside() {
                self.bounds.right()
            } else {
                r.right()
            };
            let at = Rect::new(right - wide, y, wide, line);
            star(
                c,
                Rect::new(at.x, at.center().y - size * 0.5, size, size),
                t,
                cover,
            );
            let words = Rect::new(at.x + size + s.s1, y, wide - size - s.s1 + 1., line);
            let stars = self.stars();
            line_label(c, words, &stars, size, FontWeight::Medium, ink, false);
        }
        y += lines_height(&title, 2);
        if !self.text.is_empty() {
            y += s.s0_5;
            draw_lines(c, &text, Rect { y, ..r }, 2, quiet);
            y += lines_height(&text, 2);
        }
        if self.price[0].is_empty() {
            return;
        }
        y += s.s1;
        let size = t.type_scale.copy_lg;
        let line = font::line_height(size);
        let mut x = r.x;
        let mut put = |c: &mut Canvas<'_>, words: &str, size: f32, weight, ink, cut: bool| {
            if words.is_empty() || x >= r.right() {
                return;
            }
            let wide = font::measure_text(words, size, weight).width.ceil() + 1.;
            let at = Rect::new(x, y, wide.min(r.right() - x), line);
            line_label(c, at, words, size, weight, ink, false);
            if cut {
                let y = at.center().y + 0.5;
                let (a, b) = (Point::new(at.x, y), Point::new(at.right(), y));
                c.draw_line(a, b, t.border_width().max(1.), ink);
            }
            x += wide + s.s1_5;
        };
        let gone = !self.gone.is_empty();
        let main = if gone { quiet } else { ink };
        put(c, &self.price[0], size, FontWeight::SemiBold, main, false);
        put(
            c,
            &self.old,
            Self::text_size(t),
            FontWeight::Regular,
            quiet,
            true,
        );
        put(
            c,
            &self.price[1],
            Self::text_size(t),
            FontWeight::Regular,
            quiet,
            false,
        );
    }
    fn paint_badge(&self, c: &mut Canvas<'_>, t: &Theme) {
        let (p, s, r) = (&t.palette, t.spacing, self.picture);
        let size = t.type_scale.label;
        let high = font::line_height(size) + s.s1;
        let plate = |words: &str, most: f32| {
            let wide = font::measure_text(words, size, FontWeight::SemiBold).width;
            (wide + s.s2 * 2.).ceil().min(most)
        };
        if !self.gone.is_empty() {
            let wide = plate(&self.gone, r.width - s.s2);
            let o = r.center();
            let at = Rect::new(o.x - wide * 0.5, o.y - high * 0.5, wide, high);
            c.fill_rounded_rect(at, CornerRadii::all(high * 0.5), p.surface_overlay);
            c.stroke_rounded_rect(at, CornerRadii::all(high * 0.5), t.border_width(), p.border);
            line_label(c, at, &self.gone, size, FontWeight::SemiBold, p.text, true);
        }
        if self.badge.is_empty() || self.layout == PictureLayout::Row {
            return;
        }
        let edge = if self.is_cover() { s.s4 } else { s.s2 + s.s0_5 };
        let wide = plate(&self.badge, r.width - edge * 2. - s.s8);
        let at = Rect::new(r.x + edge, r.y + edge, wide, high);
        c.draw_elevation_shadow(at, CornerRadii::all(high * 0.5), 1, t.mode);
        c.fill_rounded_rect(at, CornerRadii::all(high * 0.5), p.surface_overlay);
        line_label(c, at, &self.badge, size, FontWeight::SemiBold, p.text, true);
    }
}
/// The light behind words that stand on a picture.
fn star(c: &mut Canvas<'_>, r: Rect, t: &Theme, on_picture: bool) {
    let (o, far) = (r.center(), r.width * 0.54);
    let points: Vec<_> = (0..10)
        .map(|i| {
            let reach = if i % 2 == 0 { far } else { far * 0.45 };
            let way = line::toward(i as f32 * std::f32::consts::PI / 5.);
            Point::new(o.x + way.x * reach, o.y + way.y * reach)
        })
        .collect();
    let ink = data_color(t, 2);
    let ink = if on_picture || ink.contrast_ratio(t.palette.bg) >= 3. {
        ink
    } else {
        ink.mix(t.palette.text, 0.35)
    };
    c.fill_polygon(&points, ink);
}
impl Widget for PictureCard {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let usual = match self.layout {
            PictureLayout::Tall => s.s8 * 8.,
            _ => s.s8 * 11.,
        };
        let wide = if c.max_width.is_finite() {
            c.max_width.min(usual * 1.6)
        } else {
            usual
        };
        let high = match self.layout {
            PictureLayout::Tall => {
                (wide / self.aspect).round() + s.s2 + s.s0_5 + self.set_words(wide, t).2
            }
            PictureLayout::Row => {
                let side = self.thumb(wide, t);
                let words = self.set_words(wide - side * self.shape() - s.s3 - self.aside(ctx), t);
                words.2.max(side)
            }
            PictureLayout::Cover => {
                let words = self.set_words(wide - s.s4 * 2., t).2 + s.s8 * 3.;
                (wide / self.aspect).round().max(words)
            }
        };
        c.constrain(Size::new(wide, high.ceil()))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.bounds = r;
        if t.motion.reduced && !self.glide.mine() {
            self.at.snap_to(self.page as f32);
        }
        match self.layout {
            PictureLayout::Tall => {
                let (_, _, words) = self.set_words(r.width, t);
                // The words of the cards in a row begin at the same height.
                let high = (r.width / self.aspect).round();
                let high = high.min((r.height - words - s.s2 - s.s0_5).max(0.));
                self.picture = Rect::new(r.x, r.y, r.width, high);
                let y = self.picture.bottom() + s.s2 + s.s0_5;
                self.words = Rect::new(r.x, y, r.width, (r.bottom() - y).max(0.));
            }
            PictureLayout::Row => {
                let side = self.thumb(r.width, t).min(r.height);
                let y = r.y + (r.height - side) * 0.5;
                self.picture = Rect::new(r.x, y, side * self.shape(), side);
                let x = self.picture.right() + s.s3;
                let wide = r.right() - x - self.aside(ctx);
                self.words = Rect::new(x, r.y, wide.max(0.), r.height);
            }
            PictureLayout::Cover => {
                self.picture = r;
                self.words = r.inset(Insets::all(s.s4));
            }
        }
        self.controls.start();
        let side = ctx.control_height();
        let pic = self.picture;
        if let Some(saved) = self.saved {
            let gap = if ctx.compact { 0. } else { s.s1 };
            let at = match self.layout {
                PictureLayout::Row => {
                    let y = if self.stars_aside() {
                        pic.bottom() - side
                    } else {
                        r.center().y - side * 0.5
                    };
                    Rect::new(r.right() - side, y, side, side)
                }
                _ => Rect::new(pic.right() - side - gap, pic.y + gap, side, side),
            };
            let says = if saved {
                &self.says.saved
            } else {
                &self.says.save
            };
            let name = says.replace("{}", &self.title);
            self.controls.add(SAVE, at, name, Deed::Toggle(saved), true);
        }
        if self.pictures.len() > 1 && self.layout != PictureLayout::Row {
            if !ctx.compact {
                let y = pic.center().y - side * 0.5;
                for (key, x, name) in [
                    (BACK, pic.x + s.s2, &self.says.back),
                    (ON, pic.right() - s.s2 - side, &self.says.on),
                ] {
                    let at = Rect::new(x, y, side, side);
                    self.controls.add(key, at, name.as_str(), Deed::Press, true);
                }
            }
            let least = if ctx.compact {
                side
            } else {
                t.control_heights.xs
            };
            let wide = ((s.s2 + s.s1) * self.pictures.len().min(7) as f32 + s.s4).max(least);
            let y = if self.is_cover() {
                pic.y
            } else {
                pic.bottom() - least
            };
            let at = Rect::new(pic.center().x - wide * 0.5, y, wide, least);
            let many = self.pictures.len() as f64;
            let now = (self.page + 1) as f64;
            let says = format!("{} / {}", self.page + 1, self.pictures.len());
            let deed = Deed::Turn([now, 1., many, 1.], says);
            self.controls
                .add(DOTS, at, self.says.pictures.as_str(), deed, true);
        }
        let name = self.spoken();
        self.controls.add(OPEN, r, name.as_str(), Deed::Press, true);
        LayoutNode::new(self.id, &self.title, WidgetRole::Surface, r)
            .with_overlap_policy(crate::OverlapPolicy::AllowIntentional)
            .with_contrast(p.muted, p.bg, false)
            .with_semantics(Semantics::new(AccessRole::Group).named(&self.title))
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let open = self.controls.look(self.id, OPEN, ctx);
        let round = self.round(t);
        self.paint_pictures(c, ctx);
        let dim = match open {
            Look { press: true, .. } => 0.16,
            Look { hover: true, .. } => 0.06,
            _ => 0.,
        };
        if dim > 0. {
            c.fill_rounded_rect(
                self.picture,
                round,
                p.neutral_scale.step(12).with_alpha(dim),
            );
        }
        if self.is_cover() {
            // Dark enough for the words, whatever the picture is.
            let r = self.picture;
            let night = match t.mode {
                ThemeMode::Dark => p.neutral_scale.step(1),
                ThemeMode::Light => p.neutral_scale.step(12),
            };
            let (_, _, high) = self.set_words(self.words.width, t);
            let solid = (high + s.s4 * 1.5).min(r.height);
            let soft = (s.s8 * 2.5).min(r.height - solid);
            const STEPS: usize = 16;
            for i in 0..=STEPS {
                let k = i as f32 / STEPS as f32;
                let top = r.bottom() - solid - soft * (1. - k);
                let next = r.bottom() - solid - soft * (1. - (i + 1) as f32 / STEPS as f32);
                let last = i == STEPS;
                let band = Rect::new(r.x, top, r.width, if last { solid } else { next - top });
                let round = if last {
                    CornerRadii {
                        top_left: 0.,
                        top_right: 0.,
                        ..round
                    }
                } else {
                    CornerRadii::ZERO
                };
                c.fill_rounded_rect(band, round, night.with_alpha(0.66 * k * k));
            }
        }
        self.paint_words(c, ctx);
        self.paint_dots(c, t);
        self.paint_badge(c, t);
        if self.controls.has(BACK) {
            let looks = [BACK, ON].map(|k| self.controls.look(self.id, k, ctx));
            let seen = self.hovered || looks.iter().any(|l| l.focus);
            for (key, look, icon) in [
                (BACK, looks[0], IconName::ChevronLeft),
                (ON, looks[1], IconName::ChevronRight),
            ] {
                if seen {
                    disc(c, self.controls.rect(key), look, t, |c, r, ink| {
                        draw_icon(c, r, icon, t.focus_width * 0.75, ink);
                    });
                }
            }
        }
        if self.controls.has(DOTS) {
            let look = self.controls.look(self.id, DOTS, ctx);
            let r = self.controls.rect(DOTS);
            ring(c, r, CornerRadii::all(t.radii.sm), look, t);
        }
        if let Some(saved) = self.saved {
            let look = self.controls.look(self.id, SAVE, ctx);
            let r = self.controls.rect(SAVE);
            let side = (t.control_heights.md - s.s0_5).min(r.height);
            let beat = self.beat.value();
            let grow = 1. + 0.25 * (beat * std::f32::consts::PI).sin();
            let sign = if saved { Sign::HeartFull } else { Sign::Heart };
            let tone = if saved { Some(p.danger) } else { None };
            let paint = |c: &mut Canvas<'_>, r: Rect, ink: Color| {
                let r = middle(r, (s.s4 + s.s0_5) * grow);
                draw_sign(c, r, sign, t.focus_width * 0.75, tone.unwrap_or(ink));
            };
            let r = middle(r, side);
            if self.layout == PictureLayout::Row {
                if look.hover || look.press {
                    let round = CornerRadii::all(side * 0.5);
                    c.fill_rounded_rect(r, round, plate(look, p.surface, t));
                }
                ring(c, r, CornerRadii::all(side * 0.5), look, t);
                paint(c, middle(r, s.s4), p.muted);
            } else {
                disc(c, r, look, t, paint);
            }
        }
        let card = if self.layout == PictureLayout::Row {
            CornerRadii::all(t.radii.lg)
        } else {
            round
        };
        ring(c, self.bounds, card, open, t);
    }
    fn wants_tick(&self) -> bool {
        !self.glide.mine() && self.at.value() != self.page as f32 || self.beat.value() < 1.
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = *e {
            let before = (self.at.value(), self.beat.value());
            if !self.glide.mine() {
                self.at.set_target(self.page as f32, &ctx.theme.motion);
                self.at.advance(dt_ms, &ctx.theme.motion);
            }
            self.beat.set_target(1., &ctx.theme.motion);
            self.beat.advance(dt_ms, &ctx.theme.motion);
            return EventResponse {
                needs_repaint: before != (self.at.value(), self.beat.value()),
                request_tick: self.wants_tick(),
                ..EventResponse::IGNORED
            };
        }
        let mut response = match self.swipe(e) {
            Some(response) => response,
            None => {
                let (response, act) = self.controls.event(self.id, e, ctx);
                if let Some(act) = act {
                    self.act(act, ctx);
                }
                response
            }
        };
        if let Event::PointerMove(pos) = *e {
            let over = self.picture.contains_half_open(pos);
            response.needs_repaint |= over != std::mem::replace(&mut self.hovered, over);
        }
        response.request_tick |= self.wants_tick();
        response
    }
    part_access!();
}
impl PictureCard {
    /// The side of the picture in a row.
    fn thumb(&self, wide: f32, t: &Theme) -> f32 {
        // On a narrow phone the words come before the picture.
        (t.spacing.s8 * 2.75).min((wide * 0.32 / self.shape()).round())
    }
    fn shape(&self) -> f32 {
        self.aspect.clamp(0.75, 1.25)
    }
    /// The column at the end of a row, for the heart and the stars over it.
    fn aside(&self, ctx: &UiContext<'_>) -> f32 {
        if self.saved.is_none() {
            return 0.;
        }
        let heart = ctx.control_height() + ctx.theme.spacing.s1;
        if self.stars_aside() {
            heart.max(self.stars_width(ctx.theme))
        } else {
            heart
        }
    }
}
