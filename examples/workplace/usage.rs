//! The exhibition team's allowance. The period changes the report, never the live meters.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

const SERVICES: [&str; 3] = ["Transcription", "Translation", "Search"];
const TEAM: usize = 4;

#[derive(Default, Clone, Copy)]
struct Total {
    actions: u64,
    tokens: u64,
}

struct Reading {
    people: [Total; TEAM],
    services: [Total; SERVICES.len()],
    total: Total,
    daily: u64,
    hourly: u64,
}

impl Reading {
    // Replay the same sample activity for each report. Bins start at local midnight.
    fn through(end: At, days: i64) -> Self {
        let mut report = Self {
            people: [Total::default(); TEAM],
            services: [Total::default(); SERVICES.len()],
            total: Total::default(),
            daily: 0,
            hourly: 0,
        };
        for day in end.day() + 1 - days..=end.day() {
            let minutes = if day == end.day() {
                end.minute() as usize + 1
            } else {
                1440
            };
            for minute in 0..minutes {
                // Quiet overnight, busiest when the galleries open.
                if !(480..1080).contains(&minute) && minute % 15 != 0 {
                    continue;
                }
                let index = day as usize * 1440 + minute;
                let person = [0, 1, 0, 2, 1, 0, 3][index % 7];
                let service = [0, 2, 0, 1, 2][index % 5];
                let tokens = [840, 420, 90][service] + (index % 83) as u64;
                for total in [
                    &mut report.people[person],
                    &mut report.services[service],
                    &mut report.total,
                ] {
                    total.actions += 1;
                    total.tokens += tokens;
                }
                if day == end.day() {
                    report.daily += 1;
                    if minute / 60 == end.minute() as usize / 60 {
                        report.hourly += 1;
                    }
                }
            }
        }
        report
    }
}

pub fn count(n: u64) -> String {
    let mut digits = n.to_string();
    for i in (1..digits.len()).rev().skip(2).step_by(3) {
        digits.insert(i, ',');
    }
    digits
}

fn breakdown(title: &str, rows: impl Iterator<Item = (&'static str, Total)>) -> Column {
    let s = space();
    let mut group = Column::new().with_gap(s.s3).push(SectionTitle::new(title));
    for (name, total) in rows {
        let words = Column::new()
            .with_gap(0.)
            .push(Text::new(name).weight(FontWeight::SemiBold))
            .push(Text::new(format!("{} tokens", count(total.tokens))).tone(Tone::Neutral));
        let row = Row::new()
            .with_gap(s.s2)
            .push_sized(words, rest())
            .push(Text::new(format!("{} actions", count(total.actions))));
        group = group
            .push_sized(Rule::horizontal(), rest())
            .push_sized(row, rest());
    }
    group
}

#[derive(Default)]
pub struct Meter {
    through: At,
}

pub fn sample() -> Meter {
    Meter { through: now() }
}

impl Data {
    fn refresh_usage(&mut self) {
        self.usage.through.0 += 1;
        self.changed();
    }
}

/// Each report copies just the rows still switched on, at the displayed position.
#[derive(Default)]
pub(super) struct Export {
    chart: Option<Shared<SeriesChart>>,
    button: Option<Shared<Button>>,
}
impl Export {
    pub(super) fn view(&mut self, chart: SeriesChart) -> Column {
        let chart = shared(chart.with_legend());
        let button = shared(Button::new("Copy CSV"));
        self.chart = Some(chart.clone());
        self.button = Some(button.clone());
        Column::new()
            .with_gap(space().s2)
            .push_sized(chart, rest())
            .push(button)
    }
    pub(super) fn react(&self, desk: &Desk) {
        let (Some(chart), Some(button)) = (&self.chart, &self.button) else {
            return;
        };
        if !button.borrow_mut().was_clicked() {
            return;
        }
        let csv = chart.borrow().shown_csv();
        let rows = csv.lines().count().saturating_sub(1);
        if rows == 0 {
            return desk.trouble("Switch on a row to copy it.");
        }
        #[cfg(test)]
        let mut clipboard = MemoryClipboard::new();
        #[cfg(not(test))]
        let mut clipboard = SystemClipboard::new();
        if clipboard.write_text(&csv).is_err() {
            return desk.trouble("Could not copy the report.");
        }
        desk.say(
            format!("{rows} {} copied", if rows == 1 { "row" } else { "rows" }),
            None,
        );
    }
}

pub struct Usage {
    export: Export,
    measure: Shared<SegmentedControl>,
    desk: Desk,
    columns: Shared<PageColumns>,
    update: Shared<Button>,
    period: Shared<SegmentedControl>,
    body: Slot,
    displayed: Option<(At, i64, bool)>,
}
impl Usage {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let period = shared(
            SegmentedControl::new(vec![
                SegmentOption::new("1", "Today"),
                SegmentOption::new("7", "7 days"),
                SegmentOption::new("30", "30 days"),
            ])
            .with_label("Report period"),
        );
        let body = slot(Space::fill());
        let update = shared(Button::new("Refresh"));
        let content = Column::new()
            .with_gap(s.s4)
            .push(period.clone())
            .push_sized(body.clone(), rest());
        let columns = beyond(
            PageColumn::new("Usage", Scrollable::new(page(content, 920.)))
                .with_tools(update.clone()),
        );
        (
            Self {
                desk,
                columns: columns.clone(),
                period,
                update,
                body,
                displayed: None,
                export: Export::default(),
                measure: shared(
                    SegmentedControl::new(vec![
                        SegmentOption::new("actions", "Actions"),
                        SegmentOption::new("tokens", "Tokens"),
                    ])
                    .with_label("Compare services by"),
                ),
            },
            columns,
        )
    }
}
impl Screen for Usage {
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        self.export.react(&self.desk);
        let changed =
            self.period.borrow_mut().take_changed() | self.measure.borrow_mut().take_changed();
        if self.update.borrow_mut().was_clicked() {
            if self.desk.store.borrow().online {
                self.desk.store.borrow_mut().refresh_usage();
            } else {
                self.desk.trouble("Reconnect to update usage.");
            }
        }
        if changed {
            self.displayed = None;
            self.refresh();
            root.repaint();
        }
    }
    fn deep(&self) -> bool {
        true
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let s = space();
        let end = data.usage.through;
        let days = self
            .period
            .borrow()
            .selected()
            .and_then(|d| d.parse().ok())
            .unwrap_or(1);
        let key = (end, days, data.online);
        if self.displayed == Some(key) {
            return;
        }
        self.displayed = Some(key);
        let report = Reading::through(end, days);
        let quota = |label, used, limit, minutes| {
            let mut meter = QuotaWindow::new(label).with_unit("actions");
            meter.set_usage(used, Some(limit));
            let reset = At((end.0 / minutes + 1) * minutes);
            let state = if data.online {
                ResetState::Current
            } else {
                ResetState::Stale
            };
            meter.set_reset(format!("at {} · {used} of {limit}", reset.clock()), state);
            meter
        };
        let totals = Grid::fitting(145.)
            .with_gap(s.s3)
            .push(StatTile::new("Actions", count(report.total.actions)))
            .push(StatTile::new("Tokens", count(report.total.tokens)));
        let limits = Grid::fitting(280.)
            .with_gap(s.s3)
            .push(quota("Hourly limit", report.hourly, 50, 60))
            .push(quota("Daily limit", report.daily, 650, 1440));
        let tokens = self.measure.borrow().selected() == Some("tokens");
        let plan = if tokens {
            [220000., 60000., 36000.]
        } else {
            [250., 130., 270.]
        };
        let rows =
            SERVICES
                .into_iter()
                .zip(report.services)
                .zip(plan)
                .map(|((name, total), goal)| {
                    let used = if tokens { total.tokens } else { total.actions };
                    (name, used as f64, Some(goal * days as f64))
                });
        let goals = SeriesChart::goals(
            if tokens {
                "Token budget"
            } else {
                "Planned actions"
            },
            rows,
        )
        .with_format(|n| count(n as u64));
        let services = Column::new()
            .with_gap(s.s3)
            .push(SectionTitle::new("By service"))
            .push(self.measure.clone())
            .push_sized(self.export.view(goals), rest());
        let people = breakdown(
            "By person",
            report
                .people
                .into_iter()
                .enumerate()
                .map(|(i, t)| (data.person(i).name, t)),
        );
        let lists = Grid::fitting(320.)
            .with_gap(s.s6)
            .push(services)
            .push(people);
        let date = |day| rusty_gui::locale::current().month_day(At(day * 1440).civil());
        let range = if days == 1 {
            date(end.day())
        } else {
            format!("{} – {}", date(end.day() + 1 - days), date(end.day()))
        };
        let status = if data.online {
            "Updated"
        } else {
            "Offline · Last update"
        };
        put(
            &self.body,
            Column::new()
                .with_gap(s.s4)
                .push(
                    Text::new(format!("{range}  ·  {status} {}", end.clock())).tone(Tone::Neutral),
                )
                .push_sized(totals, rest())
                .push(SectionTitle::new("Current limits"))
                .push_sized(limits, rest())
                .push_sized(lists, rest()),
        );
    }
}
