//! Run with --widget group-schedule --compact --light --snapshot FILE or --proof group-schedule for all four.
#[path = "gallery/sheet.rs"]
mod sheet;
use rusty_gui::{Availability, CodeEditor, Meeting, SimpleDate, prelude::*, syntax::Lang};
#[allow(clippy::type_complexity)]
pub(crate) const SAMPLES: &[(&str, fn() -> Box<dyn Widget>)] = &[
    ("trim-range", trim),
    ("shortcut", shortcut),
    ("permissions", permissions),
    ("repeat", repeat),
    ("contrast", contrast),
    ("group-schedule", meeting),
    ("review-rule", reviews),
    ("code-editor", code),
];
/// A build file with one part folded away.
fn code() -> Box<dyn Widget> {
    let source = "\
plugins {
    id 'application'
}

// What the program needs
dependencies {
    implementation 'com.example:tides:2.4'
    testImplementation 'com.example:checks:1.9'
}

application {
    mainClass = 'com.example.Harbor'
    if (project.hasProperty('demo')) {
        applicationDefaultJvmArgs = ['-Ddemo=true']
    }
}
";
    let mut editor = CodeEditor::new(source, Lang::Groovy);
    editor.toggle_fold(6);
    Box::new(editor)
}
fn meeting() -> Box<dyn Widget> {
    let Some(day) = SimpleDate::new(2026, 5, 4) else {
        return Box::new(Text::new("Invalid day"));
    };
    let busy = |times: &[(u16, u16)]| {
        times
            .iter()
            .filter_map(|&(a, b)| Meeting::new("event", "Busy", day, a, b))
            .collect::<Vec<_>>()
    };
    Box::new(Availability::new(day, &[]).with_duration(45).with_people([
        ("Mira", busy(&[(540, 585), (780, 840)])),
        ("Leon", busy(&[(600, 630), (780, 870)])),
        ("Sol", busy(&[(675, 720), (915, 955)])),
        ("Nina", vec![]),
        ("Lucia Marin Navarro", busy(&[(600, 630)])),
    ]))
}

#[allow(dead_code)] // Also included as a gallery section.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--proof") {
        let name = args.next().ok_or("Supply a sample name")?;
        if !SAMPLES.iter().any(|(n, _)| *n == name) {
            return Err("Unknown sample".into());
        }
        std::fs::create_dir_all(".private/evidence")?;
        for (i, flags) in [
            vec![],
            vec!["--light"],
            vec!["--compact"],
            vec!["--compact", "--light"],
        ]
        .iter()
        .enumerate()
        {
            if !std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--widget",
                    &name,
                    "--snapshot",
                    &format!(".private/evidence/{name}{i}.png"),
                ])
                .args(flags)
                .status()?
                .success()
            {
                return Err("Render failed".into());
            }
        }
        return Ok(());
    }
    sheet::run("Studio", SAMPLES)
}

fn trim() -> Box<dyn Widget> {
    Box::new(
        Column::new()
            .push(Text::new("Recording · 2:00").weight(FontWeight::SemiBold))
            .push_sized(
                RangeSlider::new(0., 120., 24., 92.)
                    .with_label("Recording")
                    .with_format(|v| format!("{}:{:02}", v as u32 / 60, v as u32 % 60))
                    .with_min_gap(1.)
                    .with_histogram((0..84).map(|i| {
                        let x = i as f32;
                        0.08 + (x * 0.17).sin().abs() * (0.52 + 0.46 * (x * 1.76).cos())
                    }))
                    .with_kept_length(true)
                    .with_named_markers([
                        (12., "Birdsong"),
                        (24., "Footsteps"),
                        (56., "Wind in the reeds"),
                        (92., "Boat leaves"),
                        (108., "Quiet"),
                    ]),
                Sizing::new(Length::Fill, Length::Shrink),
            )
            .push(Text::new("Tap a cue or drag either end to trim.")),
    )
}
fn shortcut() -> Box<dyn Widget> {
    let mut recorder = ShortcutRecorder::new(
        "Show outline for all open chapters",
        rusty_gui::input::Keystroke::parse("secondary-shift-o").ok(),
    )
    .with_suggestions(
        ["secondary-o", "alt-shift-o", "f6"]
            .into_iter()
            .filter_map(|k| rusty_gui::input::Keystroke::parse(k).ok()),
    );
    recorder.set_conflict(Some("Used by Open recent chapter"));
    Box::new(recorder)
}
fn permissions() -> Box<dyn Widget> {
    Box::new(
        PermissionMatrix::new(
            ["Guest", "Editor", "Owner"],
            [
                "Read",
                "Add notes",
                "Edit shared chapters",
                "Invite others",
                "Delete",
            ],
        )
        .with_grant(0, 0, true)
        .with_grant(1, 0, true)
        .with_grant(1, 1, true)
        .with_grant(1, 2, true)
        .with_grant(2, 0, true)
        .with_grant(2, 1, true)
        .with_grant(2, 2, true)
        .with_grant(2, 3, true)
        .with_grant(2, 4, true)
        .with_lock_reason(2, 4, "An owner must be able to delete the document.")
        .with_lock_reason(0, 4, "Guests cannot delete documents."),
    )
}
fn repeat() -> Box<dyn Widget> {
    let start = SimpleDate {
        year: 2026,
        month: 6,
        day: 17,
    };
    Box::new(RepeatEditor::new().with_start(start).with_rule(RepeatRule {
        frequency: Frequency::Weekly,
        interval: 2,
        days: [true, false, true, false, true, false, false],
        end: RepeatEnd::Until(SimpleDate {
            year: 2026,
            month: 9,
            day: 30,
        }),
        ..RepeatRule::default()
    }))
}
fn contrast() -> Box<dyn Widget> {
    Box::new({
        let palette = Theme::default_light().palette;
        Column::new()
            .push(Text::new("Caption color").weight(FontWeight::SemiBold))
            .push_sized(
                ColorPicker::new(palette.accent_ink)
                    .with_label("Caption color")
                    .with_contrast_against(palette.surface),
                Sizing::new(Length::Fill, Length::Shrink),
            )
    })
}

// One predicate drives both the follow-up form and the rows in the table.
struct Review {
    title: &'static str,
    state: &'static str,
    owner: &'static str,
    due: &'static str,
    pages: &'static str,
}
const REVIEWS: &[Review] = &[
    Review {
        title: "Orchard",
        state: "Open",
        owner: "",
        due: "2026-06-22",
        pages: "16",
    },
    Review {
        title: "Reef",
        state: "Open",
        owner: "Ira",
        due: "2026-06-15",
        pages: "8",
    },
    Review {
        title: "Footpaths",
        state: "Closed",
        owner: "",
        due: "2026-06-10",
        pages: "20",
    },
    Review {
        title: "Valley",
        state: "Open",
        owner: "Lio",
        due: "2026-06-24",
        pages: "6",
    },
];
impl Review {
    fn matches(&self, rule: &QueryBuilder) -> bool {
        rule.matches(|key| match key {
            "state" => Some(self.state),
            "owner" => Some(self.owner),
            "due" => Some(self.due),
            "pages" => Some(self.pages),
            "assigned" => Some(if self.owner.is_empty() {
                "false"
            } else {
                "true"
            }),
            _ => None,
        })
    }
}
struct Reviews {
    body: Column,
    rule: Shared<QueryBuilder>,
    pick: Shared<PickList>,
    details: Shared<Text>,
    follow: Shared<Pages>,
    hits: Shared<Table>,
    count: Shared<Text>,
}
fn reviews() -> Box<dyn Widget> {
    let rule = shared(
        QueryBuilder::new([
            QueryField::new(
                "state",
                "Status",
                QueryKind::Choice(vec!["Open".into(), "Closed".into()]),
            ),
            QueryField::new("owner", "Owner", QueryKind::Text),
            QueryField::new("due", "Due date", QueryKind::Date),
            QueryField::new("pages", "Pages", QueryKind::Number),
            QueryField::new("assigned", "Assigned", QueryKind::YesNo),
        ])
        .with_value(QueryRule::All(vec![
            QueryRule::test("state", QueryOp::Is, "Open"),
            QueryRule::Any(vec![
                QueryRule::test("owner", QueryOp::Empty, ""),
                QueryRule::test("due", QueryOp::Before, "2026-06-17"),
            ]),
        ])),
    );
    let pick = shared(PickList::new(REVIEWS.iter().map(|v| v.title)).with_label("Review"));
    pick.borrow_mut().set_selected(0);
    let details = shared(Text::new(""));
    let mut follow = Pages::new().push("skip", Text::new("No follow-up needed."));
    let fill = Sizing::new(Length::Fill, Length::Shrink);
    for review in REVIEWS {
        let mut date = DatePicker::new().with_label("Follow-up date");
        date.set_date(SimpleDate {
            year: 2026,
            month: 6,
            day: 18,
        });
        let next = TextBox::new()
            .with_label("Follow-up note")
            .with_placeholder("Next step");
        follow = follow.push(
            review.title,
            Column::new()
                .push_sized(
                    FormRow::new("Follow-up note", next).with_label_above(),
                    fill,
                )
                .push_sized(
                    FormRow::new("Follow-up date", date).with_label_above(),
                    fill,
                ),
        );
    }
    let follow = shared(follow);
    let hits = shared(
        Table::new(
            vec![
                TableColumn::new("title", "Review"),
                TableColumn::new("owner", "Owner"),
            ],
            vec![],
        )
        .with_label("Matching reviews"),
    );
    let count = shared(Text::new("").weight(FontWeight::SemiBold));
    let body = Column::new()
        .push(Text::new("Follow-up rule").weight(FontWeight::SemiBold))
        .push_sized(rule.clone(), fill)
        .push(Text::new("Review · June 17").weight(FontWeight::SemiBold))
        .push_sized(pick.clone(), fill)
        .push(details.clone())
        .push_sized(follow.clone(), fill)
        .push(count.clone())
        .push_sized(hits.clone(), fill);
    let mut app = Reviews {
        body,
        rule,
        pick,
        details,
        follow,
        hits,
        count,
    };
    app.refresh();
    Box::new(app)
}
impl Reviews {
    fn refresh(&mut self) {
        let rule = self.rule.borrow();
        let current = &REVIEWS[self.pick.borrow().selected().unwrap_or_default()];
        let owner = |r: &Review| {
            if r.owner.is_empty() { "None" } else { r.owner }
        };
        self.details.borrow_mut().set_text(format!(
            "{} · {} · Due {}",
            current.state,
            owner(current),
            SimpleDate::parse_iso(current.due)
                .map(|v| rusty_gui::locale::current().date(v))
                .unwrap_or_default()
        ));
        self.follow.borrow_mut().show(if current.matches(&rule) {
            current.title
        } else {
            "skip"
        });
        let rows = REVIEWS
            .iter()
            .filter(|r| r.matches(&rule))
            .map(|r| TableRow::new(r.title, vec![r.title.into(), owner(r).into()]))
            .collect::<Vec<_>>();
        self.count
            .borrow_mut()
            .set_text(format!("Matches · {}", rows.len()));
        self.hits.borrow_mut().set_rows(rows);
    }
    fn update(&mut self, mut r: EventResponse) -> EventResponse {
        let changed = self.rule.borrow_mut().take_changed();
        if self.pick.borrow_mut().take_changed().is_some() || changed {
            self.refresh();
            r.needs_repaint = true;
        }
        r
    }
}
impl Widget for Reviews {
    fn id(&self) -> WidgetId {
        self.body.id()
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        self.body.measure(l, c)
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.body.layout(r, c)
    }
    fn paint(&self, p: &mut Canvas<'_>, c: &UiContext<'_>) {
        self.body.paint(p, c)
    }
    fn wants_tick(&self) -> bool {
        self.body.wants_tick()
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.body.ime_cursor_rect(c)
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let r = self.body.handle_event(e, c);
        self.update(r)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &rusty_gui::AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        let r = self.body.handle_accessibility_action(id, a, c);
        self.update(r)
    }
}
