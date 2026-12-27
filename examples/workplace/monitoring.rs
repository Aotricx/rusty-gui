//! One set of hourly readings feeds the chart, totals and incident list.
use super::{data::*, parts::*, usage::count};
use rusty_gui::prelude::*;
use std::collections::BTreeSet;

const OPERATIONS: [&str; 3] = ["Open file", "Upload", "Preview"];

struct Incident {
    at: At,
    operation: usize,
    problem: &'static str,
    // Each failed attempt has a caller. A retry counts again, the person does not.
    callers: &'static [usize],
}

#[derive(Default)]
pub struct Readings {
    incidents: Vec<Incident>,
    through: At,
}
impl Data {
    fn refresh_monitoring(&mut self) {
        self.monitoring.through.0 += 1;
        self.changed();
    }
}
pub fn sample() -> Readings {
    Readings {
        through: now(),
        incidents: vec![
            Incident {
                at: at(0, 9, 54),
                operation: 1,
                problem: "Upload interrupted",
                callers: &[1, 1, 4],
            },
            Incident {
                at: at(0, 8, 12),
                operation: 0,
                problem: "File unavailable",
                callers: &[4],
            },
            Incident {
                at: at(-1, 23, 36),
                operation: 2,
                problem: "Preview timed out",
                callers: &[2, 2, 2, 5],
            },
        ],
    }
}

pub struct Monitoring {
    desk: Desk,
    header: Shared<PageHeader>,
    hours: Shared<SegmentedControl>,
    content: Slot,
    displayed: Option<(At, bool)>,
}

impl Monitoring {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let screen = Self {
            desk,
            header: shared(PageHeader::new("Monitoring").with_action("Refresh")),
            hours: shared(
                SegmentedControl::new(vec![
                    SegmentOption::new("6", "6 hours"),
                    SegmentOption::new("12", "12 hours"),
                    SegmentOption::new("24", "24 hours"),
                ])
                .with_selected("12")
                .with_label("Hours shown"),
            ),
            displayed: None,
            content: slot(Space::fill()),
        };
        let page = page(
            Column::new()
                .with_gap(s.s4)
                .push_sized(screen.header.clone(), rest())
                .push(screen.hours.clone())
                .push_sized(screen.content.clone(), rest()),
            960.,
        );
        (screen, Scrollable::new(page))
    }

    fn report(&self, data: &Data) -> Column {
        let s = space();
        let end = data.monitoring.through;
        let hours = self
            .hours
            .borrow()
            .selected()
            .and_then(|x| x.parse().ok())
            .unwrap_or(12);
        let start = end.0 / 60 + 1 - hours;
        let mut labels = vec![];
        let mut counts = [0; 3];
        let mut series = [vec![], vec![], vec![]];
        for hour in start..=end.0 / 60 {
            let h = hour % 24;
            labels.push(rusty_gui::locale::current().hour(h as u8));
            let minutes = (end.0 - hour * 60 + 1).min(60);
            let rate = match h {
                0..=5 => 1,
                8..=11 => 9,
                12..=17 => 6,
                _ => 3,
            };
            let requests = (minutes * rate) as u32;
            let uploads = requests / 5;
            let previews = requests / 3;
            for (i, n) in [requests - uploads - previews, uploads, previews]
                .into_iter()
                .enumerate()
            {
                counts[i] += n;
                series[i].push(n);
            }
        }
        let mut errors = [0; 3];
        let mut affected = BTreeSet::new();
        let section = |name| Column::new().with_gap(s.s2).push(SectionTitle::new(name));
        let mut issues = section("Errors and people affected");
        for incident in data
            .monitoring
            .incidents
            .iter()
            .filter(|i| i.at.0 >= start * 60 && i.at <= end)
        {
            let n = incident.callers.len();
            errors[incident.operation] += n;
            affected.extend(incident.callers.iter().copied());
            let names = incident
                .callers
                .iter()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .map(|i| data.person(i).name)
                .collect::<Vec<_>>()
                .join(", ");
            let summary = format!(
                "{}  ·  {}  ·  {n} failed",
                day_name(incident.at.day()),
                incident.at.clock()
            );
            issues = issues.push_sized(Rule::horizontal(), rest()).push_sized(
                Column::new()
                    .with_gap(0.)
                    .push(Text::new(incident.problem).weight(FontWeight::SemiBold))
                    .push(Text::new(summary).tone(Tone::Neutral))
                    .push(Text::new(names)),
                rest(),
            );
        }
        let total: u32 = counts.iter().sum();
        let failed: usize = errors.iter().sum();
        if failed == 0 {
            issues = issues.push(Text::new("No errors in this period."));
        }
        let mut operations = section("Operations");
        for (i, name) in OPERATIONS.iter().enumerate() {
            let row = Row::new()
                .with_gap(s.s2)
                .with_align(Alignment::Center)
                .push_sized(Text::new(*name).weight(FontWeight::SemiBold), rest())
                .push(Text::new(format!(
                    "{} requests",
                    count(u64::from(counts[i]))
                )))
                .push(
                    Badge::new(format!("{} failed", errors[i])).with_tone(if errors[i] == 0 {
                        Tone::Neutral
                    } else {
                        Tone::Warning
                    }),
                );
            operations = operations
                .push_sized(Rule::horizontal(), rest())
                .push_sized(row, rest());
        }
        let pair = |a, b| Grid::fitting(160.).with_gap(s.s3).push(a).push(b);
        let summary = Grid::new(2)
            .with_gap(s.s3)
            .push(pair(
                StatTile::new("Requests", count(u64::from(total))),
                StatTile::new(
                    "Success",
                    format!("{:.2}%", 100. - 100. * failed as f64 / total as f64),
                ),
            ))
            .push(pair(
                StatTile::new("Errors", failed.to_string()),
                StatTile::new("Affected", affected.len().to_string()),
            ));
        let chart = BarChart::grouped(labels, OPERATIONS.into_iter().zip(series))
            .with_stacked(true)
            .with_direction(BarDirection::Up)
            .with_label("Requests by hour");
        let details = Grid::fitting(360.)
            .with_gap(s.s6)
            .push(operations)
            .push(issues);
        let status = if data.online {
            "Updated"
        } else {
            "Offline since"
        };
        Column::new()
            .with_gap(s.s4)
            .push_sized(summary, rest())
            .push_sized(
                Row::new()
                    .with_gap(s.s2)
                    .push_sized(SectionTitle::new("By hour"), rest())
                    .push(Text::new(format!("{status} {}", end.clock())).tone(Tone::Neutral)),
                rest(),
            )
            .push_sized(chart, rest())
            .push_sized(details, rest())
    }
}
impl Screen for Monitoring {
    fn react(&mut self, root: &mut Root, _: &Event) {
        let changed = self.hours.borrow_mut().take_changed();
        if self.header.borrow_mut().was_clicked() {
            if self.desk.store.borrow().online {
                self.desk.store.borrow_mut().refresh_monitoring();
            } else {
                self.desk.trouble("Reconnect to refresh monitoring.");
            }
        }
        if changed {
            self.displayed = None;
            self.refresh();
            root.repaint();
        }
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let key = (data.monitoring.through, data.online);
        if self.displayed != Some(key) {
            self.displayed = Some(key);
            put(&self.content, self.report(&data));
        }
    }
}
