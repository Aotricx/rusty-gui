//! A library's loan goals and the readings behind them. Only a clock simulates a request.
use rusty_gui::{AccessAction, prelude::*};

const BRANCHES: [&str; 2] = ["Harbor", "Grove"];
const COPY: &str = "Copy table";
const SECTION_GAP: f32 = Spacing::for_density(Density::Comfortable).s5;
struct Range {
    samples: [&'static [u32]; 2],
    goal: [u32; 2],
    previous: [u32; 2],
    positions: &'static [&'static str],
    trend: &'static str,
    comparison: &'static str,
}
const WEEK: Range = Range {
    samples: [&[42, 50, 55, 60, 80, 70, 63], &[40, 45, 60, 46, 54, 65, 50]],
    goal: [400, 400],
    previous: [390, 390],
    positions: &[
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    trend: "Daily loans",
    comparison: "Week over week",
};
const MONTH: Range = Range {
    samples: [&[380, 410, 390, 420], &[360, 390, 390, 360]],
    goal: [1700, 1450],
    previous: [1650, 1500],
    positions: &["Week 1", "Week 2", "Week 3", "Week 4"],
    trend: "Weekly loans",
    comparison: "Month over month",
};
const YEAR: Range = Range {
    samples: [
        &[
            1500, 1600, 1680, 1700, 1450, 1540, 1800, 1710, 1600, 1540, 1650, 1600,
        ],
        &[
            1350, 1420, 1610, 1510, 1490, 1550, 1650, 1580, 1440, 1400, 1500, 1500,
        ],
    ],
    goal: [19500, 18500],
    previous: [18300, 19100],
    positions: &[
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    trend: "Monthly loans",
    comparison: "Year over year",
};

impl Range {
    fn total(&self, i: usize) -> f64 {
        f64::from(self.samples[i].iter().sum::<u32>())
    }
    fn goals(&self, visible: [bool; 2]) -> SeriesChart {
        let mut chart = SeriesChart::goals(
            "Loan goals",
            (0..2).map(|i| (BRANCHES[i], self.total(i), Some(f64::from(self.goal[i])))),
        )
        .with_legend();
        for (i, show) in visible.into_iter().enumerate() {
            chart.set_series_visible(i, show);
        }
        chart
    }
    fn comparisons(&self, visible: [bool; 2]) -> Column {
        let fill = Sizing::new(Length::Fill, Length::Shrink);
        if !visible.contains(&true) {
            return Column::new().push_sized(
                Text::new("Choose a branch to compare loans.").with_tab_stop(false),
                fill,
            );
        }
        let selected = (0..2).filter(|&i| visible[i]);
        let trend = SeriesChart::trends(
            self.trend,
            selected.clone().map(|i| {
                (
                    BRANCHES[i],
                    self.samples[i].iter().copied().map(f64::from).collect(),
                )
            }),
        )
        .with_positions(self.positions.iter().copied());
        let periods = SeriesChart::periods(
            self.comparison,
            ["Previous", "Current"],
            selected.map(|i| (BRANCHES[i], f64::from(self.previous[i]), self.total(i))),
        );
        Column::new()
            .with_gap(SECTION_GAP)
            .push_sized(trend, fill)
            .push_sized(periods, fill)
    }
}

pub struct Report<C> {
    body: Column,
    range: Shared<SegmentedControl>,
    action: Shared<Button>,
    goals: Shared<SeriesChart>,
    comparisons: Shared<Column>,
    visible: [bool; 2],
    failed_once: bool,
    phase: Phase,
    pub clipboard: C,
}

#[derive(Clone, Copy)]
enum Phase {
    Ready,
    Loading(f32),
    Failed,
    Receipt(f32),
}

pub fn new<C: Clipboard>(clipboard: C) -> Report<C> {
    let range = shared(
        SegmentedControl::new(vec![
            SegmentOption::new("week", "Week"),
            SegmentOption::new("month", "Month"),
            SegmentOption::new("year", "Year"),
        ])
        .with_label("Report range"),
    );
    let action = shared(Button::new(COPY));
    let visible = [true; 2];
    let goals = shared(WEEK.goals(visible));
    let comparisons = shared(WEEK.comparisons(visible));
    let fill = Sizing::new(Length::Fill, Length::Shrink);
    let header = Row::new()
        .with_align(Alignment::Center)
        .push_sized(PageHeader::new("Book loans"), fill)
        .push(action.clone());
    let toolbar = Column::new()
        .push_sized(header, fill)
        .push_sized(range.clone(), fill);
    let body = Column::new()
        .with_gap(SECTION_GAP)
        .push_sized(toolbar, fill)
        .push_sized(goals.clone(), fill)
        .push_sized(comparisons.clone(), fill);
    Report {
        body,
        range,
        action,
        goals,
        comparisons,
        visible,
        failed_once: false,
        phase: Phase::Ready,
        clipboard,
    }
}

impl<C: Clipboard> Report<C> {
    fn data(&self) -> &'static Range {
        match self.range.borrow().selected() {
            Some("month") => &MONTH,
            Some("year") => &YEAR,
            _ => &WEEK,
        }
    }
    fn load(&mut self) {
        self.phase = Phase::Loading(420.);
        self.goals.borrow_mut().set_state(SeriesState::Loading);
        *self.comparisons.borrow_mut() = Column::new();
        let mut button = self.action.borrow_mut();
        button.set_label(COPY);
        button.set_disabled(true);
    }
    fn finish(&mut self) {
        if !self.failed_once && self.range.borrow().selected() == Some("year") {
            self.failed_once = true;
            self.phase = Phase::Failed;
            self.goals.borrow_mut().set_state(SeriesState::Failed(
                "The yearly report took too long.".into(),
            ));
            let mut button = self.action.borrow_mut();
            button.set_label("Try again");
            button.set_disabled(false);
        } else {
            *self.goals.borrow_mut() = self.data().goals(self.visible);
            self.update_comparisons();
        }
    }
    fn update_comparisons(&mut self) {
        self.phase = Phase::Ready;
        *self.comparisons.borrow_mut() = self.data().comparisons(self.visible);
        let mut button = self.action.borrow_mut();
        button.set_label(COPY);
        button.set_disabled(!self.visible.contains(&true));
    }
    fn after(&mut self, mut response: EventResponse) -> EventResponse {
        let changed = self.range.borrow_mut().take_changed();
        let clicked = self.action.borrow_mut().was_clicked();
        if changed || (clicked && matches!(self.phase, Phase::Failed)) {
            self.load();
            response.needs_repaint = true;
        } else if matches!(self.phase, Phase::Ready | Phase::Receipt(_)) {
            let visible = std::array::from_fn(|i| self.goals.borrow().series_visible(i));
            if self.visible != visible {
                self.visible = visible;
                self.update_comparisons();
                response.needs_repaint = true;
            }
            if clicked {
                let csv = self.goals.borrow().shown_csv();
                let ok = !csv.is_empty() && self.clipboard.write_text(&csv).is_ok();
                self.action
                    .borrow_mut()
                    .set_label(if ok { "Copied" } else { "Copy failed" });
                self.phase = Phase::Receipt(1600.);
                response.needs_repaint = true;
            }
        }
        response.request_tick |= self.wants_tick();
        response
    }
}

impl<C: Clipboard> Widget for Report<C> {
    fn id(&self) -> WidgetId {
        self.body.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.body.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.body
            .layout(r, ctx)
            .with_semantics(Semantics::new(AccessRole::Group).named("Library loan report"))
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.body.paint(c, ctx)
    }
    fn wants_tick(&self) -> bool {
        matches!(self.phase, Phase::Loading(_) | Phase::Receipt(_)) || self.body.wants_tick()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut r = self.body.handle_event(e, ctx);
        if let Event::Tick { dt_ms } = e {
            if let Phase::Loading(left) | Phase::Receipt(left) = &mut self.phase {
                *left -= dt_ms.max(0.);
                if *left <= 0. {
                    if matches!(self.phase, Phase::Loading(_)) {
                        self.finish();
                    } else {
                        self.action.borrow_mut().set_label(COPY);
                        self.phase = Phase::Ready;
                    }
                    r.needs_repaint = true;
                }
            }
        }
        self.after(r)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let r = self.body.handle_accessibility_action(id, a, ctx);
        self.after(r)
    }
}
