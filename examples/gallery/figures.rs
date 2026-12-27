//! Numbers and dials, each with something to change.
use super::stage::{Parts, Stage};
use rusty_gui::{
    ActivityCalendar, AnimatedNumber, BarChart, Gauge, GaugeZone, GlowFrame, NumberSize,
    SimpleDate, ZoneTone, prelude::*,
};

/// A number and what changes it.
pub struct Sales {
    pub number: AnimatedNumber,
    order: Button,
    refund: Button,
    orders: u32,
}
impl Parts for Sales {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.number, &self.order, &self.refund]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.number, &mut self.order, &mut self.refund]
    }
}
pub fn sales() -> Stage<Sales> {
    let parts = Sales {
        number: AnimatedNumber::new(48_209.5)
            .with_decimals(2)
            .with_prefix("$")
            .with_size(NumberSize::Hero)
            .with_label("Sales today")
            .with_announcements(true),
        order: Button::new("New order").with_variant(ButtonVariant::Primary),
        refund: Button::new("Refund").with_variant(ButtonVariant::Secondary),
        orders: 0,
    };
    let play = |s: &mut Sales, _| {
        let now = s.number.value();
        if s.order.was_clicked() {
            s.orders += 1;
            // Orders of different size, always the same ones.
            let worth = 180. + f64::from(s.orders * 7_919 % 1_300) + 0.75;
            s.number.set_value(now + worth);
            return true;
        }
        if s.refund.was_clicked() {
            s.number.set_value(now - 64.);
            return true;
        }
        false
    };
    Stage::new(parts, play, |_| false)
}

/// A dial that follows a slider.
pub struct Heat {
    pub gauge: Gauge,
    slider: Slider,
}
impl Parts for Heat {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.gauge, &self.slider]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.gauge, &mut self.slider]
    }
}
pub fn heat() -> Stage<Heat> {
    let parts = Heat {
        gauge: Gauge::new(20., 110., 78.)
            .with_label("Processor")
            .with_unit("°C")
            .with_zones([
                GaugeZone::new(70., "Normal", ZoneTone::Good),
                GaugeZone::new(90., "Warm", ZoneTone::Warning),
                GaugeZone::new(110., "Hot", ZoneTone::Danger),
            ]),
        slider: Slider::new(20., 110., 78.).with_label("Temperature"),
    };
    let play = |s: &mut Heat, _| {
        let to = f64::from(s.slider.value());
        let changed = s.gauge.value() != to;
        s.gauge.set_value(to);
        changed
    };
    Stage::new(parts, play, |_| false)
}
/// One color, and a goal to reach.
pub fn pace() -> Box<dyn Widget> {
    Box::new(
        Gauge::new(0., 10_000., 7_240.)
            .with_label("Steps")
            .with_goal(8_000.),
    )
}

/// A year of made-up commits.
pub fn year() -> Box<dyn Widget> {
    let counts = (0..371_u32).map(|day| {
        let mixed = day.wrapping_mul(2_654_435_761) >> 24;
        let weekend = matches!(day % 7, 3 | 4);
        let season = 6. + 5. * (day as f32 / 58.).sin();
        if mixed % 5 == 0 || (weekend && mixed % 3 != 0) {
            0
        } else {
            (season * (mixed % 16) as f32 / 9.) as u32
        }
    });
    let end = SimpleDate::new(2026, 5, 20).unwrap_or(SimpleDate {
        year: 2026,
        month: 1,
        day: 1,
    });
    let calendar = ActivityCalendar::new(end, counts);
    Box::new(
        calendar
            .with_unit("commit", "commits")
            .with_label("Commits"),
    )
}

/// The loans of a library by month.
pub fn loans() -> Box<dyn Widget> {
    let months = ["January", "February", "March", "April", "May", "June"];
    let chart = BarChart::new(
        months
            .into_iter()
            .zip([1_204, 1_116, 1_389, 948, 1_430, 1_512]),
    );
    Box::new(chart.with_label("Loans"))
}

/// Two years side by side, with a loss.
pub fn quarters() -> Box<dyn Widget> {
    let chart = BarChart::grouped(
        ["Spring", "Summer", "Autumn", "Winter"],
        [
            ("2025", vec![18.2, 24.5, 12.1, -6.4]),
            ("2026", vec![21.7, 29.3, -3.8, 9.9]),
        ],
    );
    Box::new(
        chart
            .with_label("Profit in thousand euros")
            .with_format(|value| format!("{value:.0} k€").replace('-', "\u{2212}")),
    )
}

/// Names that need a line of their own.
pub fn subjects() -> Box<dyn Widget> {
    let chart = BarChart::new([
        ("Novels and short stories", 4_210),
        ("Children's books", 3_876),
        ("History and biographies", 1_954),
        ("Cooking, garden and home", 1_388),
        ("Natural sciences", 702),
    ]);
    Box::new(chart.with_label("Loans by subject"))
}

/// A card that works for a while.
pub struct Work {
    pub card: GlowFrame<Card>,
    button: Button,
    left: f32,
}
impl Parts for Work {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.card, &self.button]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.card, &mut self.button]
    }
}
fn work_button(works: bool) -> Button {
    Button::new(if works { "Stop" } else { "Summarize" }).with_variant(ButtonVariant::Secondary)
}
pub fn work() -> Stage<Work> {
    let card = Card::new()
        .with_title("Quarterly report")
        .with_subtitle("Reading 42 pages")
        .with_footer_text("What changed since spring?");
    let parts = Work {
        card: GlowFrame::new(card)
            .with_active(true)
            .with_status("Summarizing"),
        button: work_button(true),
        left: 30_000.,
    };
    let play = |s: &mut Work, dt: f32| {
        let before = s.card.is_active();
        if s.button.was_clicked() {
            s.card.set_active(!before);
            s.left = 30_000.;
        }
        s.left -= dt;
        if s.left <= 0. {
            s.card.set_active(false);
        }
        let now = s.card.is_active();
        if now != before {
            s.button = work_button(now);
        }
        now != before
    };
    Stage::new(parts, play, |_| false)
}

/// Every sample by the name the example takes, in the order the gallery shows them.
#[allow(clippy::type_complexity)]
pub const SAMPLES: [(&str, fn() -> Box<dyn Widget>); 10] = [
    ("animated-number", || Box::new(sales())),
    ("glow-frame", || Box::new(work())),
    ("gauge", || Box::new(heat())),
    ("gauge-goal", pace),
    ("bar-chart", loans),
    ("bar-chart-groups", quarters),
    ("bar-chart-names", subjects),
    ("bar-chart-stacked", || {
        Box::new(
            BarChart::grouped(
                ["Mon", "Tue", "Wed", "Thu", "Fri"],
                [
                    ("Delivered", vec![8, 12, 14, 9, 10]),
                    ("Failed", vec![2, 1, 3, 2, 0]),
                ],
            )
            .with_stacked(true)
            .with_label("Deliveries"),
        )
    }),
    ("goals", || {
        Box::new(
            SeriesChart::goals(
                "Funds raised",
                [
                    ("North", 92300., Some(85000.)),
                    ("Harbor", 63000., Some(90000.)),
                    ("Central", 108000., Some(100000.)),
                    ("East", 48000., Some(80000.)),
                    ("West", 78000., None),
                ],
            )
            .with_format(|v| format!("€{:.1}k", v / 1000.))
            .most_behind_first(),
        )
    }),
    ("activity-calendar", year),
];
