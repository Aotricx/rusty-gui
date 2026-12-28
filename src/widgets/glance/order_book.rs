//! A market as it is this moment: its candles, and beside them who wants to buy and to sell.
use super::home_parts::{
    Act, Controls, Deed, PICTURE, Story, TITLE, Told, Wants, along, card_access, card_methods,
    text, tick, word_button,
};
use super::live_parts::{
    Beat, Field, Tones, choice_height, eases, is_small, live_card, paint_news, title_button,
};
use super::time_parts::{fade, slider};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*};

const AMOUNT: usize = 10;
const CLEAR: usize = 11;
/// So many bars has each side of the book.
const BARS: usize = 28;

/// The words of an [`OrderBook`].
#[derive(Clone, Debug)]
pub struct BookWords {
    /// The two sides of the slider: to sell and to buy.
    pub sides: [String; 2],
    /// The slider: what an order of this size would cost.
    pub amount: String,
    /// The button that takes the size away again.
    pub clear: String,
    /// Below the facts: the gap between both sides, the part of the buyers, the highest and the
    /// lowest price.
    pub facts: [String; 4],
    /// Before a price: "on average".
    pub average: String,
    /// When there is less in the book than somebody wants.
    pub short: String,
    /// A price, with the digits behind the dot that this market needs.
    pub price: fn(f64, usize) -> String,
    /// How many of it.
    pub size: fn(f64) -> String,
}
impl Default for BookWords {
    fn default() -> Self {
        Self {
            sides: ["Sell", "Buy"].map(Into::into),
            amount: "Size of an order".into(),
            clear: "Clear".into(),
            facts: ["Spread", "Buyers", "High", "Low"].map(Into::into),
            average: "on average".into(),
            short: "More than the book has".into(),
            price: number,
            size: amount,
        }
    }
}
/// A number with this many digits behind the dot, and a thin space after each three before it.
fn number(n: f64, digits: usize) -> String {
    let text = format!("{:.digits$}", n.abs());
    let (whole, rest) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::from(if n < 0. { "-" } else { "" });
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && whole.len() > 3 && (whole.len() - i) % 3 == 0 {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    if !rest.is_empty() {
        out.push('.');
        out.push_str(rest);
    }
    out
}
/// A size without zeros at its end.
fn amount(n: f64) -> String {
    let text = number(n, if n.abs() >= 100. { 0 } else { 4 });
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').into()
    } else {
        text
    }
}

/// What a price did in one span of time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PriceCandle {
    open: f64,
    high: f64,
    low: f64,
    close: f64,
}
impl PriceCandle {
    /// The first, the highest, the lowest and the last price.
    pub fn new(open: f64, high: f64, low: f64, close: f64) -> Self {
        Self {
            open,
            high: high.max(open).max(close),
            low: low.min(open).min(close),
            close,
        }
    }
    fn is_sound(&self) -> bool {
        let all = [self.open, self.high, self.low, self.close];
        all.iter().all(|v| v.is_finite() && *v > 0.)
    }
}

/// What an order would do that takes what the book has now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BookQuote {
    /// How much of it the book has, at most as much as was asked for.
    pub size: f64,
    /// The price of all of it on average.
    pub average: f64,
    /// The last price that it takes.
    pub worst: f64,
}

/// The candles of a market with its order book on the same scale of prices.
///
/// The bars at the right are the orders that wait: sellers above the price, buyers below it. In
/// the large layout a person drags a size to either side and sees how far it eats into the book
/// and what it costs on average. It is a look and no order: the card never trades.
///
/// ```
/// use rusty_gui::{PriceCandle, OrderBook};
/// let mut book = OrderBook::new(
///     "Acme Copper",
///     [PriceCandle::new(98.2, 101.4, 97.9, 100.9), PriceCandle::new(100.9, 102.2, 100.1, 101.)],
/// )
/// .with_book([(100.9, 40.), (100.7, 65.)], [(101.1, 30.), (101.4, 80.)]);
///
/// let quote = book.quote(50.);
/// assert_eq!(quote.worst, 101.4);
/// assert!((quote.average - 101.22).abs() < 0.001);
/// // A trade moves the last candle.
/// book.set_price(101.3);
/// assert_eq!(book.price(), 101.3);
/// ```
#[derive(Debug)]
pub struct OrderBook {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The price, both ends of the scale, and how long each bar of both sides is.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    candles: Vec<PriceCandle>,
    /// Price and size, the best first.
    bids: Vec<(f64, f64)>,
    asks: Vec<(f64, f64)>,
    before: Option<f64>,
    closed: String,
    /// The size that a person looks at, from -1 for all buyers to 1 for all sellers.
    looked: f32,
    words: BookWords,
    places: Story,
}
impl OrderBook {
    const EASES: usize = 3 + BARS * 2;
    /// The name of what is traded, and its candles from the oldest to the newest.
    pub fn new(name: impl Into<String>, candles: impl IntoIterator<Item = PriceCandle>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            candles: candles.into_iter().filter(PriceCandle::is_sound).collect(),
            bids: Vec::new(),
            asks: Vec::new(),
            before: None,
            closed: String::new(),
            looked: 0.,
            words: BookWords::default(),
            places: Story::default(),
        }
    }
    /// The orders that wait, each with its price and size: buyers, then sellers.
    #[must_use]
    pub fn with_book(
        mut self,
        buyers: impl IntoIterator<Item = (f64, f64)>,
        sellers: impl IntoIterator<Item = (f64, f64)>,
    ) -> Self {
        self.set_book(buyers, sellers);
        self
    }
    /// The price that the change is counted from, such as the last one of yesterday. Otherwise it
    /// is where the first candle opens.
    #[must_use]
    pub fn with_before(mut self, price: f64) -> Self {
        self.before = (price.is_finite() && price > 0.).then_some(price);
        self
    }
    /// The market is closed, in your words: "Opens Monday at 9:00".
    #[must_use]
    pub fn with_closed(mut self, words: impl Into<String>) -> Self {
        self.set_closed(words);
        self
    }
    /// Your own words, and how a price and a size are written.
    #[must_use]
    pub fn with_words(mut self, words: BookWords) -> Self {
        self.words = words;
        self
    }
    /// The orders that wait, each with its price and size: buyers, then sellers.
    pub fn set_book(
        &mut self,
        buyers: impl IntoIterator<Item = (f64, f64)>,
        sellers: impl IntoIterator<Item = (f64, f64)>,
    ) {
        let sound = |o: &(f64, f64)| o.0.is_finite() && o.1.is_finite() && o.0 > 0. && o.1 > 0.;
        self.bids = buyers.into_iter().filter(sound).collect();
        self.asks = sellers.into_iter().filter(sound).collect();
        self.bids.sort_by(|a, b| b.0.total_cmp(&a.0));
        self.asks.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    /// A trade at this price. The last candle goes with it.
    pub fn set_price(&mut self, price: f64) {
        if !(price.is_finite() && price > 0.) {
            return;
        }
        if let Some(last) = self.candles.last_mut() {
            last.close = price;
            last.high = last.high.max(price);
            last.low = last.low.min(price);
        }
    }
    /// A new candle begins.
    pub fn push_candle(&mut self, candle: PriceCandle) {
        if candle.is_sound() {
            self.candles.push(candle);
        }
    }
    /// Closes the market with words that say until when, or opens it with none.
    pub fn set_closed(&mut self, words: impl Into<String>) {
        self.closed = words.into();
    }
    /// The last price.
    #[must_use]
    pub fn price(&self) -> f64 {
        self.candles.last().map_or(0., |c| c.close)
    }
    /// What it costs to buy so much now, or below zero to sell it.
    #[must_use]
    pub fn quote(&self, size: f64) -> BookQuote {
        let side = if size < 0. { &self.bids } else { &self.asks };
        let (mut left, mut sum) = (size.abs(), 0.);
        let mut quote = BookQuote::default();
        for (price, have) in side {
            if left <= 0. {
                break;
            }
            let take = have.min(left);
            left -= take;
            sum += take * price;
            quote.size += take;
            quote.worst = *price;
        }
        if quote.size > 0. {
            quote.average = sum / quote.size;
        }
        quote
    }
    /// The size of the order that a person looks at: below zero to sell. Zero is none.
    #[must_use]
    pub fn looked_at(&self) -> f64 {
        self.size_of(self.looked)
    }
    /// Looks at an order of this size, as a person does: below zero to sell, zero for none.
    pub fn set_looked_at(&mut self, size: f64) {
        let side = if size < 0. { &self.bids } else { &self.asks };
        let all: f64 = side.iter().map(|o| o.1).sum();
        self.looked = if all > 0. && size.is_finite() {
            ((size.abs() / all).min(1.).sqrt() * size.signum()) as f32
        } else {
            0.
        };
    }
    card_methods!();

    /// A price with as many digits as the prices of this market need.
    fn money(&self, price: f64) -> String {
        let digits = match self.price() {
            p if p >= 1000. => 0,
            p if p >= 10. => 2,
            p if p >= 1. => 3,
            _ => 5,
        };
        (self.words.price)(price, digits)
    }
    fn known(&self) -> bool {
        self.card.state().has_value() && !self.candles.is_empty()
    }
    fn open(&self) -> bool {
        self.closed.is_empty() && !(self.bids.is_empty() && self.asks.is_empty())
    }
    /// The change since the price before, as a part.
    fn change(&self) -> f64 {
        let first = self.candles.first().map_or(0., |c| c.open);
        let before = self.before.unwrap_or(first);
        if before > 0. {
            self.price() / before - 1.
        } else {
            0.
        }
    }
    /// The slider gets coarser towards its ends, because small sizes are asked for more often.
    fn size_of(&self, k: f32) -> f64 {
        let side = if k < 0. { &self.bids } else { &self.asks };
        let all: f64 = side.iter().map(|o| o.1).sum();
        let size = all * f64::from(k * k);
        if size <= 0. {
            return 0.;
        }
        // Two digits that count.
        let step = 10_f64.powf(size.log10().floor() - 1.);
        (size / step).round() * step * f64::from(k.signum())
    }
    fn percent(part: f64) -> String {
        format!("{:+.2} %", part * 100.)
    }
    /// The prices from the bottom of the picture to its top.
    fn scale(&self) -> [f64; 2] {
        let seen = &self.candles[self.candles.len().saturating_sub(24)..];
        let low = seen.iter().map(|c| c.low).fold(f64::INFINITY, f64::min);
        let high = seen.iter().map(|c| c.high).fold(0., f64::max);
        if !low.is_finite() {
            return [0., 1.];
        }
        // The price is never at the edge, so that both sides of the book have room.
        let at = self.price();
        let room = (high - low).max(at * 1e-4) * 0.34;
        [low.min(at - room), high.max(at + room)]
    }
    /// How long the bars are: the buyers and the sellers, each from the bottom up.
    fn bars(&self) -> [[f32; BARS]; 2] {
        let mut bars = [[0.; BARS]; 2];
        if !self.open() || !self.known() {
            return bars;
        }
        let [low, high] = self.scale();
        for (side, orders) in [&self.bids, &self.asks].into_iter().enumerate() {
            for (price, size) in orders {
                let k = (price - low) / (high - low);
                if (0.0..1.).contains(&k) {
                    bars[side][(k * BARS as f64) as usize] += *size as f32;
                }
            }
        }
        let most = bars.iter().flatten().fold(0_f32, |a, b| a.max(*b));
        for bar in bars.iter_mut().flatten() {
            *bar /= most.max(f32::EPSILON);
        }
        bars
    }
    fn aims(&self) -> [f32; Self::EASES] {
        let mut aims = [0.; Self::EASES];
        let [low, high] = self.scale();
        aims[0] = self.price() as f32;
        aims[1] = low as f32;
        aims[2] = high as f32;
        for (i, bar) in self.bars().into_iter().flatten().enumerate() {
            aims[3 + i] = bar;
        }
        aims
    }
    fn runs(&self) -> Option<f32> {
        None
    }
    fn pass(&mut self, _: f32) {}
    fn act(&mut self, act: Act) {
        let look = |k: f32| {
            let k = k.clamp(-1., 1.);
            // Near the middle it is nothing at all.
            if k.abs() < 0.04 { 0. } else { k }
        };
        self.looked = match act {
            Act::Drag(_, pos) => look(along(self.track(), pos.x) as f32 * 2. - 1.),
            Act::Drop(_) => self.looked,
            Act::Undo(_) | Act::Press(_) => 0.,
            Act::Step(_, by) => look(self.looked + by as f32 * 0.05),
            Act::End(_, last) => {
                if last {
                    1.
                } else {
                    -1.
                }
            }
            Act::Set(_, k) => look(k as f32 / 100.),
        };
    }
    fn aloud(&self) -> String {
        self.closed.clone()
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let price = self.money(self.price());
        let change = Self::percent(self.change());
        super::spoken([self.name.as_str(), &price, &change, &self.closed])
    }
    /// What the order costs that a person looks at: its name, and the price of it.
    fn order(&self) -> Option<[String; 2]> {
        let size = self.looked_at();
        if size == 0. || !self.known() || !self.open() {
            return None;
        }
        let quote = self.quote(size);
        let side = &self.words.sides[usize::from(size > 0.)];
        let name = format!("{side} {}", (self.words.size)(size.abs()));
        let price = self.money(quote.average);
        let away = Self::percent(quote.average / self.price() - 1.);
        let mut cost = format!("{} {price}  ·  {away}", self.words.average);
        if quote.size + 1e-9 < size.abs() {
            cost.clone_from(&self.words.short);
        }
        Some([name, cost])
    }

    /// The slider between its two words.
    fn track(&self) -> Rect {
        self.controls.rect(AMOUNT)
    }
    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let wants = Wants {
            // Without a book there is nothing to ask it.
            bar: if self.open() { choice_height(ctx) } else { 0. },
            ..Wants::default()
        };
        self.places = Story::arrange(&mut self.card, r, ctx, wants);
        self.controls.start();
        let bar = self.places.bar;
        if bar.is_empty() || !self.known() || !self.open() {
            return;
        }
        let wide = |words: &str| {
            let size = t.type_scale.copy;
            font::measure_text(words, size, FontWeight::Medium).width + t.spacing.s2
        };
        let [sell, buy] = self.words.sides.each_ref().map(|w| wide(w));
        let track = Rect::new(bar.x + sell, bar.y, bar.width - sell - buy, bar.height);
        let said = match self.order() {
            Some([name, cost]) => super::spoken([name.as_str(), &cost]),
            None => "0".into(),
        };
        let range = [self.looked * 100., -100., 100., 5.].map(f64::from);
        let on = self.usable();
        self.controls.add(
            AMOUNT,
            track,
            &self.words.amount,
            Deed::Turn(range, said),
            on,
        );
        if self.order().is_some() {
            let place = title_button(&self.places, &self.words.clear, t);
            let more = ((ctx.control_height() - place.height) * 0.5).max(0.);
            let place = place.inflate(more);
            self.controls
                .add(CLEAR, place, &self.words.clear, Deed::Press, on);
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let a = t.type_scale;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        let known = self.known();
        let large = self.card.size() == GlanceSize::Large;
        let price = self.money(self.price());
        let change = Self::percent(self.change());
        let closed = !self.closed.is_empty();
        let order = self.order().filter(|_| large);
        let mut told = Told {
            name: self.name.clone(),
            value: if known { price.clone() } else { "–".into() },
            short: match () {
                () if !known => self.name.clone(),
                () if closed => self.closed.clone(),
                () => change.clone(),
            },
            more: if closed {
                String::new()
            } else {
                change.clone()
            },
            detail: match () {
                () if !known => String::new(),
                () if closed => self.closed.clone(),
                () => change.clone(),
            },
        };
        let looks = order.is_some();
        if let Some([name, cost]) = order {
            (told.name, told.detail) = (name, cost);
        }
        let news = (&mut told, self.closed.as_str());
        paint_news(c, &self.card, &self.places, news, t, seen);
        if !large {
            return;
        }
        if looks {
            let look = self.controls.look(self.id, CLEAR, ctx);
            let place = title_button(&self.places, &self.words.clear, t);
            let words = (None, self.words.clear.as_str());
            word_button(c, place, words, (look, None), true, t, seen);
        } else if known {
            let title = self.card.drawn(TITLE);
            let row = Rect::new(title.center().x, title.y, title.width * 0.5, title.height);
            let ink = self.card.state().ink(t).with_alpha(seen);
            text(
                c,
                t,
                row,
                &price,
                (a.heading, FontWeight::SemiBold),
                ink,
                1.,
            );
        }
        let mut facts = Vec::new();
        if known {
            let [spread, buyers, high, low] = &self.words.facts;
            if let (Some(bid), Some(ask), true) = (self.bids.first(), self.asks.first(), !closed) {
                facts.push((self.money((ask.0 - bid.0).max(0.)), spread.as_str()));
                let sum = |side: &[(f64, f64)]| side.iter().map(|o| o.1).sum::<f64>();
                let (buy, sell) = (sum(&self.bids), sum(&self.asks));
                let part = buy / (buy + sell).max(f64::EPSILON) * 100.;
                facts.push((format!("{part:.0} %"), buyers.as_str()));
            }
            let all = self.candles.iter();
            let most = all.clone().map(|c| c.high).fold(0., f64::max);
            let least = all.map(|c| c.low).fold(f64::INFINITY, f64::min);
            facts.push((self.money(most), high.as_str()));
            facts.push((self.money(least), low.as_str()));
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        self.paint_track(c, ctx, seen);
    }
    fn paint_track(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let track = self.track();
        if track.is_empty() || !self.controls.has(AMOUNT) {
            return;
        }
        let t = ctx.theme;
        let bar = self.places.bar;
        let ink = Tones::new(t, &self.card);
        let [sell, buy] = &self.words.sides;
        let font = (t.type_scale.copy, FontWeight::Medium);
        let look = self.looked;
        let shade = |on: bool| if on { t.palette.text } else { t.palette.muted }.with_alpha(seen);
        let left = Rect::new(bar.x, bar.y, track.x - bar.x, bar.height);
        let right = Rect::new(
            track.right(),
            bar.y,
            bar.right() - track.right(),
            bar.height,
        );
        text(c, t, left, sell, font, shade(look < 0.), 0.);
        text(c, t, right, buy, font, shade(look > 0.), 1.);
        let tone = Self::tone(look < 0., &ink);
        let state = self.controls.look(self.id, AMOUNT, ctx);
        let to = [0.5, 0.5 + look * 0.5];
        slider(c, track, to, (tone, true), (state, seen), t);
    }
    /// Sellers are warm and buyers cool. Which is which also shows by its place and its shape.
    fn tone(sells: bool, ink: &Tones<'_>) -> Color {
        if sells {
            ink.of(7, [0.62, 0.68], 0.17)
        } else {
            ink.of(2, [0.6, 0.72], 0.12)
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let ink = Tones::new(t, &self.card);
        let ground = [
            (0., ink.of(0, [0.985, 0.225], 0.008)),
            (1., ink.of(0, [0.945, 0.17], 0.012)),
        ];
        fade(c, r, 0., &ground);
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale * 0.5;
        let grid = ink.of(0, [0.88, 0.28], 0.012);
        for i in 1..5 {
            let y = 20. * i as f32;
            f.rect([-half, y, half * 2., 0.35], 0., grid);
        }
        if !self.known() {
            return;
        }
        let now = self.now();
        let small = is_small(&self.card);
        let (low, high) = (now[1], now[2]);
        let y = |price: f32| 94. - 88. * (price - low) / (high - low).max(f32::EPSILON);
        let has_book = self.open();
        let words = self.money(self.price());
        let font = (t.type_scale.label, FontWeight::SemiBold);
        let long = font::measure_text(&words, font.0, font.1).width.ceil() + t.spacing.s3;
        let split = match () {
            () if !has_book && small => half - 4.,
            // Only the price stands beside the candles.
            () if !has_book => half - (long + t.spacing.s1) / f.scale,
            () if small => half * 0.36,
            () => half * 0.24,
        };
        // The candles: a full one falls, a hollow one rises.
        let each = if small { 8. } else { 7. };
        let room = split - 5. + half;
        let count = ((room / each) as usize).min(24);
        let seen = &self.candles[self.candles.len().saturating_sub(count)..];
        let each = room / count.max(1) as f32;
        let from = split - 3. - each * seen.len() as f32;
        for (i, candle) in seen.iter().enumerate() {
            let x = from + each * (i as f32 + 0.5);
            let last = i + 1 == seen.len();
            let close = if last { now[0] } else { candle.close as f32 };
            let open = candle.open as f32;
            let falls = close < open;
            let tone = Self::tone(falls, &ink);
            let (top, foot) = (y(open.max(close)), y(open.min(close)));
            let (peak, dip) = (y(candle.high as f32), y(candle.low as f32));
            let wide = each * 0.62;
            f.rect([x - 0.45, peak, 0.9, (top - peak).max(0.)], 0.4, tone);
            f.rect([x - 0.45, foot, 0.9, (dip - foot).max(0.)], 0.4, tone);
            let body = [x - wide * 0.5, top, wide, (foot - top).max(1.2)];
            f.rect(body, 0.9, tone);
            if !falls && foot - top > 3. {
                let [x, y, w, h] = body;
                let inner = [x + 0.95, y + 0.95, w - 1.9, h - 1.9];
                f.rect(inner, 0.4, ink.of(0, [0.97, 0.2], 0.01));
            }
        }
        // The book grows from the right edge. Behind its bars is the sum of all up to there.
        if has_book {
            let looked = self.looked_at();
            let wide = half - split;
            let high = 88. / BARS as f32;
            for side in 0..2 {
                let bars = &now[3 + side * BARS..3 + (side + 1) * BARS];
                let total: f32 = bars.iter().sum::<f32>().max(f32::EPSILON);
                let tone = Self::tone(side == 1, &ink);
                let mut sum = 0.;
                let mut hill = vec![];
                let order: Vec<usize> = if side == 0 {
                    (0..BARS).rev().collect()
                } else {
                    (0..BARS).collect()
                };
                for i in order {
                    let foot = 94. - high * i as f32;
                    let (near, far) = if side == 0 {
                        (foot - high, foot)
                    } else {
                        (foot, foot - high)
                    };
                    if hill.is_empty() && bars[i] > 0. {
                        hill.push((half, near));
                    }
                    if hill.is_empty() {
                        continue;
                    }
                    sum += bars[i];
                    let x = half - wide * 0.96 * sum / total;
                    hill.extend([(x, near), (x, far)]);
                }
                if let Some(last) = hill.last().copied() {
                    let edge = if side == 0 { 100. } else { 0. };
                    hill.extend([(last.0, edge), (half, edge)]);
                    f.poly(&hill, tone.with_alpha(0.2));
                }
                // What the order would take shines.
                let takes = (side == 1) == (looked > 0.) && looked != 0.;
                let worst = self.quote(looked).worst as f32;
                for (i, bar) in bars.iter().enumerate() {
                    let foot = 94. - high * i as f32;
                    let price = low + (now[2] - now[1]) * (i as f32 + 0.5) / BARS as f32;
                    let step = (now[2] - now[1]) / BARS as f32;
                    let taken = takes
                        && if side == 1 {
                            price - step * 0.5 <= worst
                        } else {
                            price + step * 0.5 >= worst
                        };
                    let strong = match () {
                        () if taken => 1.,
                        () if looked != 0. => 0.4,
                        () => 0.82,
                    };
                    let long = wide * 0.74 * bar;
                    let place = [half - long, foot - high + 0.5, long + 2., high - 1.];
                    f.rect(place, 0.7, tone.with_alpha(strong));
                }
                if takes {
                    let at = y(worst).clamp(2., 98.);
                    let line = ink.of(0, [0.2, 0.96], 0.01);
                    let mut x = -half;
                    while x < half {
                        f.rect([x, at - 0.35, 2.6, 0.7], 0., line);
                        x += 4.6;
                    }
                }
            }
        }
        // The price now.
        let at = y(now[0]);
        let line = ink.of(0, [0.3, 0.86], 0.02);
        f.rect([-half, at - 0.3, half * 2., 0.6], 0., line.with_alpha(0.55));
        if small {
            return;
        }
        let high = font::line_height(font.0) + 2.;
        let o = f.at(split, at);
        let x = o.x - t.spacing.s0_5;
        let place = Rect::new(x, o.y - high * 0.5, long, high);
        f.c.fill_rounded_rect(place, CornerRadii::all(t.radii.sm), line);
        text(
            f.c,
            t,
            place,
            &words,
            font,
            super::home_parts::ink_on(line, t),
            0.5,
        );
    }
}
live_card!(OrderBook);
