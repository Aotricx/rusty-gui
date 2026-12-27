//! Observed input, output and spend for individual turns.
use super::super::common::{Doc, Model, Shell, Stop, model_widget, text_width};
use super::{count, named, report::Report};
use crate::{
    AccessRole, EventResponse, Point, Rect, Semantics, UiContext, theme_presets::data_color,
};

/// One event in a run. Prices use integer millionths of the host's currency.
#[derive(Debug, Clone)]
pub struct UsageTurn {
    name: String,
    input: u64,
    output: u64,
    price: Option<u64>,
}
impl UsageTurn {
    /// Give an absent price until the provider reports one.
    #[must_use]
    pub fn new(name: impl AsRef<str>, input: u64, output: u64, price: Option<u64>) -> Self {
        Self {
            name: named(name.as_ref(), "Turn"),
            input,
            output,
            price,
        }
    }
    fn tokens(&self) -> u128 {
        u128::from(self.input) + u128::from(self.output)
    }
}

/// Per-turn usage, with a separate indicator for missing prices. Each pair
/// of bars compares input and output against the largest turn.
#[derive(Debug)]
pub struct UsageStream {
    shell: Shell,
    turns: Vec<UsageTurn>,
    currency: String,
    open: Option<usize>,
}
impl UsageStream {
    /// Start with recorded turns. The default currency is dollars.
    #[must_use]
    pub fn new(turns: Vec<UsageTurn>) -> Self {
        Self {
            shell: Shell::new(),
            turns,
            currency: "$".into(),
            open: None,
        }
    }
    /// Set a shared currency prefix. Values are never converted.
    #[must_use]
    pub fn with_currency(mut self, sign: impl AsRef<str>) -> Self {
        self.currency = super::one_line(sign.as_ref());
        self
    }
    /// Add a turn and return its index.
    pub fn push(&mut self, turn: UsageTurn) -> usize {
        let i = self.turns.len();
        self.turns.push(turn);
        i
    }
    /// Update a charge in millionths, or withdraw an invalid quote.
    pub fn set_price(&mut self, index: usize, price: Option<u64>) {
        if let Some(turn) = self.turns.get_mut(index) {
            turn.price = price;
        }
    }
    /// Exact total in millionths once every price is known.
    #[must_use]
    pub fn total_micros(&self) -> Option<u128> {
        self.turns.iter().map(|t| t.price.map(u128::from)).sum()
    }
    /// Turn whose cumulative spend and token counts are expanded.
    #[must_use]
    pub fn open(&self) -> Option<usize> {
        self.open
    }
    fn price(&self, n: u128) -> String {
        let fractional = format!("{:06}", n % 1_000_000);
        let digits = fractional.trim_end_matches('0').len().max(2);
        format!(
            "{}{}.{}",
            self.currency,
            n / 1_000_000,
            &fractional[..digits]
        )
    }
}
impl Model for UsageStream {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "UsageStream"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group).named("Turn usage")
    }
    fn activate(&mut self, key: u64, _: &UiContext<'_>) -> EventResponse {
        let i = (key / 2) as usize;
        self.open = (self.open != Some(i)).then_some(i);
        EventResponse::HANDLED_REPAINT
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let s = t.spacing;
        let total: u128 = self.turns.iter().map(UsageTurn::tokens).sum();
        let largest = self
            .turns
            .iter()
            .map(UsageTurn::tokens)
            .max()
            .unwrap_or_default()
            .max(1);
        let high = self
            .turns
            .iter()
            .filter_map(|a| a.price)
            .max()
            .filter(|n| *n > 0);
        let missing = self.turns.iter().filter(|a| a.price.is_none()).count();
        let known = self
            .turns
            .iter()
            .filter_map(|a| a.price.map(u128::from))
            .sum();
        let sep = super::report::group_separator();
        let number = |n| super::report::grouped(n, sep);
        let no_prices = missing == self.turns.len();
        let mut summary = if self.turns.is_empty() {
            "No usage reported".to_owned()
        } else if no_prices {
            format!("{}\u{a0}tokens · Cost unknown", number(total))
        } else {
            format!("{}\u{a0}tokens · {}", number(total), self.price(known))
        };
        if missing > 0 && !no_prices {
            summary.push_str(&format!(
                " known{}{} pending",
                if ctx.compact { "\n" } else { " · " },
                count(missing, "price", "prices")
            ));
        }
        let mut r = Report::new(o, w, ctx, "Turn usage", &summary);
        let mut cumulative = 0;
        let mut tokens = 0;
        let mut pending = 0;
        let input = data_color(t, 0);
        let output = data_color(t, 1);
        if !self.turns.is_empty() {
            let lh = crate::font::line_height(r.m.label);
            let mut x = r.x;
            let mut y = r.y;
            for (key, ink, label) in [
                (u64::MAX, input, "Input tokens"),
                (u64::MAX - 1, output, "Output tokens"),
            ] {
                let width = text_width(label, r.m.label);
                if x + s.s3 + s.s1 + width > r.x + r.w && x > r.x {
                    x = r.x;
                    y += lh + s.s1;
                }
                r.doc.rect(
                    Rect::new(x, y + (lh - s.s2) * 0.5, s.s3, s.s2),
                    t.radii.xs,
                    Some(ink),
                    None,
                );
                x += s.s3 + s.s1;
                let rect = Rect::new(x, y, width, lh);
                r.doc.text(rect, label, r.m.label, t.palette.muted);
                r.doc
                    .stop(Stop::new(key, rect, label).passive(AccessRole::StaticText));
                x += width + s.s4;
            }
            r.y = y + lh + s.s2;
        }
        for (i, a) in self.turns.iter().enumerate() {
            let mut price = match a.price {
                Some(n) => {
                    cumulative += u128::from(n);
                    self.price(n.into())
                }
                None => {
                    pending += 1;
                    "Price pending".to_owned()
                }
            };
            if high.is_some() && high == a.price {
                let label = if missing == 0 {
                    "Largest charge"
                } else {
                    "Largest known charge"
                };
                price = format!("{label} · {price}");
            }
            let gap = if ctx.compact && high == a.price && high.is_some() {
                "\n"
            } else {
                " · "
            };
            let counts = format!(
                "{}\u{a0}in · {}\u{a0}out",
                number(a.input.into()),
                number(a.output.into())
            );
            let meta = if no_prices {
                counts
            } else {
                format!("{price}{gap}{counts}")
            };
            tokens += a.tokens();
            let mut detail = format!("Through this turn · {}\u{a0}tokens", number(tokens));
            if pending < i + 1 {
                detail.push_str(&format!("\n{}", self.price(cumulative)));
                if pending > 0 {
                    detail.push_str(&format!(" known · {pending} pending"));
                }
            }
            r.row(i, self.open == Some(i), &a.name, &meta, &detail);
            let track = r.space(s.s2);
            let scale = track.width / largest as f32;
            r.doc
                .rect(track, t.radii.xs, Some(t.palette.surface_sunken), None);
            let mut x = track.x;
            for (n, color) in [(a.input, input), (a.output, output)] {
                let width = n as f32 * scale;
                if width > 0. {
                    r.doc.rect(
                        Rect::new(x, track.y, width, track.height),
                        t.radii.xs,
                        Some(color),
                        None,
                    );
                }
                x += width;
            }
        }
        r.finish()
    }
}
model_widget!(UsageStream);
