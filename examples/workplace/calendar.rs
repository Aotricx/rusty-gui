//! The calendar uses local wall times, like the rest of this in-memory workplace.
//! Only the dates on screen are expanded. A series has one stored appointment.
use super::{
    data::Link,
    data::*,
    mail::{answer_key, answer_of},
    parts::*,
};
use rusty_gui::{
    civil::{civil_from_days, days_from_civil},
    locale,
    platform::Waker,
    prelude::*,
    runtime::{Instant, TimerId, TimerThread},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

const DAY: i64 = 1440;
const CLOCK: SimpleDate = SimpleDate {
    year: 2026,
    month: 3,
    day: 8,
};
const CLOCK_NOTE: &str = "Clocks go forward from 2 to 3 am. Choose a time outside that hour.";

fn date(day: i64) -> SimpleDate {
    let (year, month, day) = civil_from_days(day);
    SimpleDate { year, month, day }
}
fn number(d: SimpleDate) -> i64 {
    days_from_civil(d.year, d.month, d.day)
}
fn local(d: SimpleDate, minute: u16) -> At {
    At(number(d) * DAY + i64::from(minute))
}
fn validate(from: At, to: At, repeats: RepeatRule) -> Result<(), &'static str> {
    if [from, to]
        .iter()
        .any(|at| date(at.day()) == CLOCK && (120..180).contains(&at.minute()))
    {
        return Err(CLOCK_NOTE);
    }
    if to <= from {
        return Err("Choose an end after the start.");
    }
    if repeats.dates(date(from.day())).next().is_none() {
        return Err("Choose a repeat day before the series ends.");
    }
    Ok(())
}
fn writable(data: &Data, event: &Appointment) -> bool {
    data.calendars
        .get(event.calendar)
        .is_some_and(|c| c.writable)
}
fn interval(event: &Appointment, day: i64) -> (u16, u16) {
    let minute = |at: At| (at.0 - day * DAY).clamp(0, DAY) as u16;
    (minute(event.from), minute(event.to))
}

fn openings<'a>(
    day: SimpleDate,
    duration: u16,
    events: impl Iterator<Item = &'a Appointment>,
) -> Availability {
    let meetings: Vec<_> = events
        .filter_map(|e| {
            let (from, to) = interval(e, number(day));
            Meeting::new(e.id.to_string(), &e.title, day, from, to)
        })
        .collect();
    Availability::new(day, &meetings)
        .with_hours(9 * 60, 18 * 60)
        .with_duration(duration)
}

fn segments(data: &Data, first: i64, last: i64) -> Vec<DaySegment> {
    let mut parts = Vec::new();
    for event in data.events_between(first, last) {
        // Different occurrences of a series move independently in the grid's preview.
        let key = format!("{}/{}", event.id, event.from.day());
        for d in first.max(event.from.day())..=last.min(At(event.to.0 - 1).day()) {
            let part = if event.all_day {
                DaySegment::all_day(&key, date(d))
            } else {
                let (start, end) = interval(&event, d);
                DaySegment::new(&key, date(d), start, end)
            };
            if let Ok(part) = part {
                let mut part = part
                    .with_title(&event.title)
                    .with_source(event.calendar)
                    .with_editable(writable(data, &event));
                if event.answer == Answer::No {
                    part = part.with_state(SegmentState::Declined);
                }
                parts.push(part);
            }
        }
    }
    parts
}

fn occurrence(key: &str) -> Option<(u64, i64)> {
    let (id, day) = key.split_once('/')?;
    Some((id.parse().ok()?, day.parse().ok()?))
}

// A failed refresh leaves the local copy intact, including changes made offline.
fn disconnected(data: &Data, index: usize) -> bool {
    data.calendars.get(index).is_some_and(|calendar| {
        data.connections
            .iter()
            .any(|c| c.account == calendar.account && c.state == Link::SignedOut)
    })
}

type Agenda = (Shared<List>, Vec<(u64, i64)>);
pub struct Schedule {
    question: Option<Question>,
    desk: Desk,
    day: SimpleDate,
    tabs: Shared<Tabs>,
    previous: Shared<IconButton>,
    next: Shared<IconButton>,
    today: Shared<Button>,
    new: Shared<Button>,
    heading: Shared<Text>,
    header: Shared<Pages>,
    status: Slot,
    retry: Shared<Button>,
    reconnect: Option<&'static str>,
    body: Slot,
    month: Shared<EventMonth>,
    grid: Shared<TimeGrid>,
    agenda: Option<Agenda>,
    editor: Option<Editor>,
}

impl Schedule {
    pub fn new(desk: Desk, screen: &str) -> (Self, impl Widget + 'static) {
        let s = space();
        let day = if screen == "clock" {
            CLOCK
        } else {
            date(today())
        };
        let mode = match screen {
            "month" => "month",
            "day" | "clock" | "calendar-scope" | "calendar-source" => "day",
            _ => "week",
        };
        let tabs = Tabs::new(vec![
            TabItem::new("month", "Month"),
            TabItem::new("week", "Week"),
            TabItem::new("day", "Day"),
        ])
        .with_variant(TabsVariant::Pill)
        .with_label("Calendar view")
        .with_selected(mode);
        let mut month = EventMonth::new(day);
        month.set_today(date(today()));
        let mut view = Self {
            desk,
            day,
            tabs: shared(tabs),
            month: shared(month),
            previous: shared(IconButton::new(IconName::ChevronLeft, "Previous")),
            next: shared(IconButton::new(IconName::ChevronRight, "Next")),
            today: shared(Button::new("Today").with_variant(ButtonVariant::Secondary)),
            new: main_button("New event"),
            header: shared(Pages::new()),
            heading: shared(
                Text::new("")
                    .weight(FontWeight::SemiBold)
                    .with_font_size(Theme::default_dark().type_scale.heading),
            ),
            retry: shared(Button::new("Retry")),
            reconnect: None,
            status: slot(Text::new("Loading calendar…")),
            body: slot(Space::fixed(0., 0.)),
            grid: shared(TimeGrid::new([day])),
            question: None,
            agenda: None,
            editor: None,
        };
        let controls = || {
            Row::new()
                .with_gap(s.s2)
                .push(view.previous.clone())
                .push(view.next.clone())
                .push(view.today.clone())
        };
        let phone = Column::new()
            .with_gap(s.s2)
            .push_sized(
                Row::new()
                    .with_gap(s.s2)
                    .push_sized(view.tabs.clone(), rest())
                    .push(view.new.clone()),
                rest(),
            )
            .push_sized(
                Row::new()
                    .with_gap(s.s2)
                    .push_sized(view.heading.clone(), rest())
                    .push(controls()),
                rest(),
            );
        let wide = Row::new()
            .with_gap(s.s4)
            .push_sized(view.heading.clone(), rest())
            .push(controls())
            .push(view.tabs.clone())
            .push(view.new.clone());
        // EventMonth supplies its own date arrows and, on a phone, the add action.
        let month_phone = Row::new()
            .with_gap(s.s2)
            .push_sized(view.tabs.clone(), rest())
            .push(view.today.clone());
        let month_wide = Row::new()
            .with_gap(s.s4)
            .push_sized(PageHeader::new("Calendar"), rest())
            .push(view.today.clone())
            .push(view.tabs.clone())
            .push(view.new.clone());
        *view.header.borrow_mut() = Pages::new()
            .push("hours", Responsive::new(phone, wide))
            .push("month", Responsive::new(month_phone, month_wide));
        let page = Column::new()
            .with_gap(s.s2)
            .push_sized(view.header.clone(), rest())
            .push_sized(view.status.clone(), rest())
            .push_sized(view.body.clone(), Sizing::fill());
        view.show(day);
        if screen == "calendar-scope" {
            let event = view.desk.store.borrow().occurrence(201, today());
            if let Some(original) = event {
                let mut next = original.clone();
                next.from.0 += 15;
                next.to.0 += 15;
                view.ask_scope(Change {
                    original,
                    after: Some(next),
                    moving: true,
                });
            }
        }
        (view, padded(page, s.s3, s.s3))
    }
    fn failed<'a>(&self, data: &'a Data) -> Option<&'a super::data::Calendar> {
        data.calendars
            .iter()
            .enumerate()
            .find(|(i, c)| c.shown && disconnected(data, *i))
            .map(|(_, c)| c)
    }

    fn retry_source(&mut self, root: &mut Root) {
        if let Some(answer) = root.take_answer("calendar-source") {
            if let Some(account) = self
                .reconnect
                .take()
                .filter(|_| answer == DialogResult::Confirmed)
            {
                let mut data = self.desk.store.borrow_mut();
                if !data.online {
                    self.desk.trouble("Go online to reconnect the calendar.");
                    return;
                }
                if let Some(link) = data
                    .connections
                    .iter_mut()
                    .find(|c| c.account == account && c.state == Link::SignedOut)
                {
                    link.state = Link::Connected;
                    link.problem = None;
                    data.changed();
                    self.desk.say("Calendar up to date", None);
                }
            }
        }
        if self.retry.borrow_mut().was_clicked() {
            let data = self.desk.store.borrow();
            if let Some(source) = self.failed(&data) {
                self.reconnect = Some(source.account);
                let dialog = Dialog::new(format!("Reconnect {}?", source.name))
                    .with_body(format!(
                        "Sign in again as {} to refresh this calendar and sync changes saved on this device.",
                        source.account
                    ))
                    .with_actions("Cancel", "Reconnect");
                self.desk.ask("calendar-source", dialog);
            }
        }
    }
    fn month(&self) -> bool {
        self.tabs.borrow().selected() == Some("month")
    }
    fn range(&self) -> (i64, i64) {
        let day = number(self.day);
        match self.tabs.borrow().selected() {
            Some("month") => {
                let first = number(self.month.borrow().first_date());
                (first, first + 41)
            }
            Some("week") => {
                let monday = day - i64::from((self.day.weekday() + 6) % 7);
                (monday, monday + 6)
            }
            _ => (day, day),
        }
    }
    fn show(&mut self, day: SimpleDate) {
        self.day = day;
        self.month.borrow_mut().set_date(day);
        self.header
            .borrow_mut()
            .show(if self.month() { "month" } else { "hours" });
        if self.month() {
            put(
                &self.body,
                Responsive::new(Scrollable::new(self.month.clone()), self.month.clone()),
            );
        } else {
            let (first, last) = self.range();
            let mut grid = TimeGrid::new((first..=last).map(date)).with_step(15);
            grid.set_now(date(today()), now().minute());
            grid.set_day(day);
            if (first..=last).contains(&number(CLOCK)) {
                grid.set_gap(CLOCK, 120..180);
                grid.reveal(60);
            }
            self.grid = shared(grid);
            put(&self.body, self.grid.clone());
        }
        self.refresh();
    }
    fn step(&mut self, n: i32) {
        let day = match self.tabs.borrow().selected() {
            Some("week") => self.day.add_days(7 * n),
            _ => self.day.add_days(n),
        };
        self.show(day);
    }
    fn create(&mut self, day: SimpleDate) {
        // A generic command starts at a free hour. Explicit grid selections always win.
        let d = number(day);
        let earliest = if d == today() {
            now().minute().div_ceil(60) * 60
        } else {
            9 * 60
        };
        let start = {
            let data = self.desk.store.borrow();
            let events = data.events_between(d, d);
            let busy = events
                .iter()
                .filter(|e| e.answer != Answer::No && writable(&data, e));
            openings(day, 60, busy)
                .openings()
                .into_iter()
                .find(|slot| slot.start >= earliest)
                .map_or(earliest, |slot| slot.start)
        };
        self.draft(local(day, start), local(day, start + 60));
    }
    fn draft(&mut self, from: At, to: At) {
        let calendar = self
            .desk
            .store
            .borrow()
            .calendars
            .iter()
            .position(|c| c.writable && c.shown);
        let Some(calendar) = calendar else {
            return self.desk.trouble("Show a calendar you can edit first.");
        };
        self.edit(Appointment {
            id: 0,
            title: String::new(),
            from,
            to,
            all_day: false,
            calendar,
            place: String::new(),
            people: vec![],
            note: String::new(),
            online: false,
            repeats: RepeatRule::default(),
            answer: Answer::Yes,
            reminder: Some(15),
        });
    }
    fn edit(&mut self, event: Appointment) {
        let data = self.desk.store.borrow();
        if !writable(&data, &event) {
            let when = if event.all_day {
                format!(
                    "{} – {} · All day",
                    day_name(event.from.day()),
                    day_name(At(event.to.0 - 1).day())
                )
            } else {
                format!(
                    "{} · {} – {}",
                    day_name(event.from.day()),
                    event.from.clock(),
                    event.to.clock()
                )
            };
            let info = [
                when.as_str(),
                &event.place,
                &event.note,
                "Shared calendar · Read only",
            ]
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
            self.desk.ask(
                "shared",
                Dialog::new(event.title)
                    .with_body(info)
                    .with_actions("Close", "Show day"),
            );
            return;
        }
        let (editor, dialog) = Editor::new(event, &data);
        self.editor = Some(editor);
        self.desk.ask("event", dialog);
    }
    fn existing(&mut self, (id, day): (u64, i64)) {
        let event = self.desk.store.borrow().occurrence(id, day);
        match event {
            Some(event) => self.edit(event),
            None => self
                .desk
                .trouble("This event is no longer on the calendar."),
        }
    }
    fn agenda(&mut self, day: SimpleDate) {
        let d = number(day);
        self.day = day;
        self.grid.borrow_mut().set_day(day);
        let events = self.desk.store.borrow().events_between(d, d);
        let mut ids = vec![];
        let rows = events
            .iter()
            .map(|e| {
                ids.push((e.id, e.from.day()));
                let when = if e.all_day {
                    "All day".to_owned()
                } else {
                    let (start, end) = interval(e, d);
                    locale::current().time_range(start, end)
                };
                ListRowItem::new(e.id.to_string(), &e.title).with_description(when)
            })
            .collect();
        let list = shared(
            List::new(rows)
                .with_variant(ListVariant::Plain)
                .with_label("Agenda"),
        );
        let mut dialog = Dialog::new(locale::current().long_weekday_month_day(day))
            .with_actions("Close", "Plan event");
        if ids.is_empty() {
            dialog = dialog.with_body("No events on this day.");
        } else {
            dialog = dialog.with_form(list.clone(), Some(list.id()));
        }
        self.agenda = Some((list, ids));
        self.desk.ask("agenda", dialog);
    }
    fn change(&mut self, intent: ScheduleIntent) {
        let (start, end) = intent.interval();
        let (from, to) = (local(start.date, start.minute), local(end.date, end.minute));
        let key = match &intent {
            ScheduleIntent::Create { .. } => {
                self.day = start.date;
                self.grid.borrow_mut().set_day(start.date);
                return self.draft(from, to);
            }
            ScheduleIntent::Move { key, .. } | ScheduleIntent::Resize { key, .. } => key,
        };
        let Some((id, day)) = occurrence(key) else {
            return;
        };
        let mut data = self.desk.store.borrow_mut();
        let Some(mut event) = data.occurrence(id, day) else {
            return;
        };
        let original = event.clone();
        if matches!(intent, ScheduleIntent::Move { .. }) {
            // A multi-day event may start above the top of the grid.
            let delta = from.0 - event.from.0.max(self.range().0 * DAY);
            event.from.0 += delta;
            event.to.0 += delta;
        } else {
            if event.to.0 > (self.range().1 + 1) * DAY {
                return self
                    .desk
                    .trouble("Resize on the last day or edit the end date.");
            }
            event.to = to;
        }
        if event == original {
            return;
        }
        if event.repeats.frequency != Frequency::Never {
            drop(data);
            return self.ask_scope(Change {
                original,
                after: Some(event),
                moving: true,
            });
        }
        if let Err(error) = validate(event.from, event.to, event.repeats) {
            return self.desk.trouble(error);
        }
        if let Some(token) = data.move_event(id, event.from, event.to) {
            self.desk.say("Event updated", Some(token));
        }
    }
}

impl Screen for Schedule {
    fn open(&mut self, target: &Target) {
        match target {
            Target::Command("event") => {
                self.show(date(today()));
                self.create(self.day);
            }
            Target::Occurrence(id, day) => {
                self.show(date(*day));
                self.existing((*id, *day));
            }
            Target::Event(id) => {
                let day = {
                    let data = self.desk.store.borrow();
                    data.events_between(today(), today())
                        .iter()
                        .find(|e| e.id == *id)
                        .map(|e| e.from.day())
                        .or_else(|| data.event(*id).map(|e| e.from.day()))
                };
                if let Some(day) = day {
                    self.show(date(day));
                    self.existing((*id, day));
                }
            }
            _ => {}
        }
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let (first, last) = self.range();
        let rows = segments(&data, first, last);
        let mut status = vec![];
        if !data.online {
            status.push("Offline · Changes stay on this device");
        }
        if (first..=last).contains(&number(CLOCK)) && !self.month() {
            status.push("March 8 · Clocks go forward from 2 to 3 am");
        } else if rows.is_empty() {
            status.push("No events here. Choose a time to plan one.");
        }
        let failed = self.failed(&data).filter(|_| data.online);
        if status.is_empty() && failed.is_none() {
            put(&self.status, Space::fixed(0., 0.));
        } else {
            let mut messages = Column::new().with_gap(space().s2);
            if let Some(source) = failed {
                let info = Text::new(format!(
                    "{} · Sign in to sync. Showing saved events.",
                    source.name
                ))
                .tone(Tone::Warning);
                messages = messages.push_sized(
                    Row::new()
                        .with_gap(space().s2)
                        .with_align(Alignment::Center)
                        .push_sized(info, rest())
                        .push(self.retry.clone()),
                    rest(),
                );
            }
            if !status.is_empty() {
                messages = messages.push(Text::new(status.join("\n")).tone(Tone::Neutral));
            }
            put(&self.status, messages);
        }
        if self.month() {
            self.month.borrow_mut().set_segments(rows);
        } else {
            self.heading
                .borrow_mut()
                .set_text(locale::current().month_year(self.day));
            self.grid.borrow_mut().set_segments(rows);
        }
    }
    fn react(&mut self, root: &mut Root, _event: &Event) {
        self.retry_source(root);
        if self.question.is_some() {
            self.answer_scope(root);
            return;
        }
        if let Some(editor) = &mut self.editor {
            match editor.react(root, &self.desk) {
                Edit::Stay => return,
                Edit::Choose(change) => {
                    self.desk.close();
                    self.ask_scope(*change);
                    return;
                }
                Edit::Close => {}
                Edit::Reveal(at) => {
                    self.show(date(at.day()));
                    if !self.month() && at.minute() > 0 {
                        self.grid
                            .borrow_mut()
                            .reveal(at.minute().saturating_sub(60));
                    }
                }
            }
            self.editor = None;
            self.desk.close();
            return;
        }
        if root.take_answer("shared") == Some(DialogResult::Confirmed) {
            self.tabs.borrow_mut().set_selected("day");
            self.show(self.day);
        }
        if let Some((list, ids)) = &self.agenda {
            let chosen = list.borrow_mut().was_activated();
            let answer = root.take_answer("agenda");
            if chosen || answer.is_some() {
                let id = list
                    .borrow()
                    .selected_index()
                    .and_then(|i| ids.get(i))
                    .copied();
                self.agenda = None;
                self.desk.close();
                if let (true, Some(id)) = (chosen, id) {
                    self.existing(id);
                } else if answer == Some(DialogResult::Confirmed) {
                    self.create(self.day);
                }
            }
            return;
        }
        if self.tabs.borrow_mut().take_changed() {
            self.show(self.day);
        } else if self.today.borrow_mut().was_clicked() {
            self.show(date(today()));
        } else if self.previous.borrow_mut().was_clicked() {
            self.step(-1);
        } else if self.next.borrow_mut().was_clicked() {
            self.step(1);
        } else if self.new.borrow_mut().was_clicked() {
            self.create(self.day);
        } else if self.month() {
            let cursor = self.month.borrow().cursor();
            let changed = (cursor.month, cursor.year) != (self.day.month, self.day.year);
            self.day = cursor;
            if changed {
                self.refresh();
            }
            let action = self.month.borrow_mut().take_action();
            match action {
                Some(MonthAction::Create(day)) => self.create(day),
                Some(MonthAction::Open(key, _)) => {
                    if let Some(id) = occurrence(&key) {
                        self.existing(id);
                    }
                }
                Some(MonthAction::More(day, _)) => self.agenda(day),
                None => {}
            }
        } else {
            let mut grid = self.grid.borrow_mut();
            let intent = grid.take_intent();
            let action = grid.take_action();
            let day = grid.cursor().date;
            drop(grid);
            if day != self.day {
                self.day = day;
                self.heading
                    .borrow_mut()
                    .set_text(locale::current().month_year(day));
            }
            if let Some(intent) = intent {
                self.change(intent);
            } else if let Some(hit) = action {
                match hit {
                    GridHit::Event(key, day) => {
                        self.grid.borrow_mut().set_day(day);
                        self.day = day;
                        if let Some(id) = occurrence(&key) {
                            self.existing(id);
                        }
                    }
                    GridHit::Agenda(day) => self.agenda(day),
                    GridHit::Slot(slot) => self.create(slot.date),
                }
            }
        }
    }
}

const REMINDERS: [Option<u16>; 5] = [None, Some(0), Some(15), Some(60), Some(1440)];

enum Edit {
    Choose(Box<Change>),
    Stay,
    Close,
    Reveal(At),
}

struct Editor {
    layers: std::rc::Rc<std::cell::RefCell<LayerStack>>,
    original: Appointment,
    title: Shared<TextBox>,
    start: Shared<DatePicker>,
    end: Shared<DatePicker>,
    times: Slot,
    start_time: Shared<TimeField>,
    end_time: Shared<TimeField>,
    all_day: Shared<Checkbox>,
    untimed: bool,
    repeat: Shared<RepeatEditor>,
    calendar: Shared<PickList>,
    calendars: Vec<usize>,
    place: Shared<TextBox>,
    online: Shared<Checkbox>,
    note: Shared<TextEditor>,
    answer: Shared<SegmentedControl>,
    reminder: Shared<PickList>,
    guests: Shared<TagInput>,
    busy: Shared<BusyRows>,
    when: Shared<Text>,
    openings: Shared<Availability>,
    selected: Shared<Text>,
    suggestions: Slot,
    checked: Option<(SimpleDate, Option<u16>, u64)>,
    first_date: SimpleDate,
    error: Slot,
    invalid: bool,
    delete: Shared<Button>,
}

fn field<W: Widget>(label: &str, widget: W) -> FormRow<W> {
    FormRow::new(label, widget).with_label_above()
}

impl Editor {
    fn new(event: Appointment, data: &Data) -> (Self, Dialog) {
        let layers = std::rc::Rc::new(std::cell::RefCell::new(LayerStack::default()));
        let picker = |day, name| {
            let mut picker = DatePicker::new()
                .with_layers(layers.clone())
                .with_label(name);
            picker.set_date(date(day));
            shared(picker)
        };
        let time = |at: At, name| {
            let mut field = TimeField::new((*locale::current()).clone())
                .with_label(name)
                .with_layers(layers.clone());
            field.set_time(at.minute());
            shared(field)
        };
        let choice = |items: &[&str], index: Option<usize>| {
            let mut field = PickList::new(items.iter().copied()).with_layers(layers.clone());
            if let Some(i) = index {
                field.set_selected(i);
            }
            shared(field)
        };
        let calendars: Vec<_> = data
            .calendars
            .iter()
            .enumerate()
            .filter(|(_, c)| c.writable && c.shown)
            .map(|(i, _)| i)
            .collect();
        let names: Vec<_> = calendars.iter().map(|&i| data.calendars[i].name).collect();
        let known: Vec<_> = data.people.iter().skip(1).map(|p| p.name).collect();
        let guests = TagInput::new(event.people.iter().map(|&i| data.person(i).name))
            .with_label("Guests")
            .with_placeholder("Add a name")
            .with_suggestions(known.clone())
            .with_check(move |tag| known.iter().any(|name| name.eq_ignore_ascii_case(tag)));
        let answer = SegmentedControl::new(vec![
            SegmentOption::new("yes", "Yes"),
            SegmentOption::new("maybe", "Maybe"),
            SegmentOption::new("no", "No"),
        ])
        .without_selection()
        .with_selected(answer_key(event.answer).unwrap_or_default());
        let mut editor = Self {
            title: shared(
                TextBox::new()
                    .with_value(&event.title)
                    .with_placeholder("What are you planning?"),
            ),
            start: picker(event.from.day(), "Start date"),
            end: picker(At(event.to.0 - i64::from(event.all_day)).day(), "End date"),
            times: slot(Space::fixed(0., 0.)),
            start_time: time(event.from, "Start time"),
            end_time: time(event.to, "End time"),
            all_day: shared(Checkbox::new("All day").with_checked(event.all_day)),
            untimed: event.all_day,
            repeat: shared(
                RepeatEditor::new()
                    .with_layers(layers.clone())
                    .with_start(date(event.from.day()))
                    .with_rule(event.repeats),
            ),
            calendar: choice(&names, calendars.iter().position(|&i| i == event.calendar)),
            calendars,
            place: shared(
                TextBox::new()
                    .with_value(&event.place)
                    .with_placeholder("Add a location"),
            ),
            online: shared(Checkbox::new("Online meeting").with_checked(event.online)),
            note: shared(
                TextEditor::new()
                    .with_value(&event.note)
                    .with_placeholder("Add a note"),
            ),
            answer: shared(answer),
            reminder: choice(
                &[
                    "None",
                    "At the start",
                    "15 minutes before",
                    "1 hour before",
                    "1 day before",
                ],
                REMINDERS.iter().position(|&r| r == event.reminder),
            ),
            guests: shared(guests),
            busy: shared(BusyRows::new(0..1440)),
            when: shared(Text::new("").tone(Tone::Neutral)),
            openings: shared(Availability::new(date(event.from.day()), &[])),
            selected: shared(Text::new("").weight(FontWeight::SemiBold)),
            suggestions: slot(Space::fixed(0., 0.)),
            checked: None,
            first_date: date(event.from.day()),
            error: slot(Space::fixed(0., 0.)),
            invalid: false,
            delete: shared(Button::new("Delete event").with_variant(ButtonVariant::Secondary)),
            original: event,
            layers,
        };
        editor.show_times();
        let draft = editor.read(data);
        editor.availability(data, draft.as_ref().ok());
        let dialog = Self::dialog(&editor);
        (editor, dialog)
    }
    fn dialog(editor: &Self) -> Dialog {
        let s = space();
        let event = &editor.original;
        let series = event.repeats.frequency != Frequency::Never;
        let heading = if event.id == 0 {
            "New event"
        } else if series {
            "Edit occurrence"
        } else {
            "Edit event"
        };
        let mut form = Column::new()
            .with_gap(s.s3)
            .push_sized(editor.error.clone(), rest())
            .push_sized(field("Title", editor.title.clone()), rest());
        if series {
            form = form
                .push(Text::new("Choose which dates to change when you save.").tone(Tone::Neutral));
        }
        if event.id != 0 && !event.people.is_empty() {
            form = form.push_sized(field("Your answer", editor.answer.clone()), rest());
        }
        let pair = || Grid::fitting(s.s8 * 6.).with_gap(s.s3);
        form = form
            .push(
                WrapRow::new()
                    .with_gap(s.s4)
                    .push(editor.all_day.clone())
                    .push(editor.online.clone()),
            )
            .push_sized(
                pair()
                    .push(field("Start date", editor.start.clone()))
                    .push(field("End date", editor.end.clone())),
                rest(),
            )
            .push_sized(editor.times.clone(), rest())
            .push_sized(field("Reminder", editor.reminder.clone()), rest())
            .push_sized(
                pair()
                    .push(field("Calendar", editor.calendar.clone()))
                    .push(field("Location", editor.place.clone())),
                rest(),
            )
            .push_sized(field("Guests", editor.guests.clone()), rest())
            .push_sized(editor.when.clone(), rest())
            .push_sized(editor.busy.clone(), rest())
            .push_sized(editor.suggestions.clone(), rest())
            .push_sized(editor.repeat.clone(), rest())
            .push_sized(field("Notes", editor.note.clone()), rest());
        if event.id != 0 {
            form = form.push(editor.delete.clone());
        }
        Dialog::new(heading)
            .with_size(DialogSize::Lg)
            .with_layers(editor.layers.clone())
            .with_actions("Cancel", "Save")
            .with_form(form, Some(editor.title.id()))
    }
    fn show_times(&self) {
        if self.untimed {
            put(
                &self.times,
                Text::new("Includes the end date.").tone(Tone::Neutral),
            );
        } else {
            put(
                &self.times,
                Grid::new(2)
                    .with_gap(space().s3)
                    .push(field("Start time", self.start_time.clone()))
                    .push(field("End time", self.end_time.clone())),
            );
        }
    }
    fn people(&self, data: &Data) -> Result<Vec<usize>, &'static str> {
        self.guests
            .borrow()
            .tags()
            .map(|tag| {
                data.people
                    .iter()
                    .position(|p| p.name.eq_ignore_ascii_case(tag))
                    .filter(|&i| i != ME)
                    .ok_or("Choose guests by their full name in the directory.")
            })
            .collect()
    }
    fn availability(&mut self, data: &Data, draft: Option<&Appointment>) {
        let day = self.start.borrow().date();
        let duration = draft
            .filter(|e| {
                !e.all_day && e.from.day() == e.to.day() && !e.people.is_empty() && data.online
            })
            .map(|e| (e.to.0 - e.from.0) as u16);
        let checked = day.map(|day| (day, duration, data.revision));
        if !self.guests.borrow_mut().take_changed() && self.checked == checked {
            return;
        }
        self.checked = checked;
        self.selected.borrow_mut().set_text("Free for everyone");
        put(&self.suggestions, Space::fixed(0., 0.));
        let Some(day) = day else {
            self.busy.borrow_mut().set_rows(vec![]);
            self.when
                .borrow_mut()
                .set_text("Choose a date to see free time.");
            return;
        };
        let d = number(day);
        let events = data.events_between(d, d);
        let guests = self.people(data).unwrap_or_default();
        let busy = |person, e: &Appointment| {
            e.id != self.original.id
                && if person == ME {
                    e.answer != Answer::No && writable(data, e)
                } else {
                    e.people.contains(&person)
                }
        };
        if let Some(duration) = duration {
            let meetings = events
                .iter()
                .filter(|e| busy(ME, e) || guests.iter().any(|&i| busy(i, e)));
            *self.openings.borrow_mut() = openings(day, duration, meetings);
            put(
                &self.suggestions,
                Column::new()
                    .with_gap(space().s2)
                    .push_sized(self.selected.clone(), rest())
                    .push_sized(self.openings.clone(), rest()),
            );
        }
        let rows = std::iter::once(ME)
            .chain(guests)
            .map(|person| {
                let row = BusyRow::new(
                    person.to_string(),
                    if person == ME {
                        "You"
                    } else {
                        data.person(person).name
                    },
                );
                if !data.online && person != ME {
                    return row.with_status(BusyStatus::Unknown);
                }
                row.with_busy(
                    events
                        .iter()
                        .filter(|e| busy(person, e))
                        .map(|e| interval(e, d)),
                )
            })
            .collect();
        self.busy.borrow_mut().set_rows(rows);
        let label = if data.online {
            "Busy times"
        } else {
            "Offline · Guest times unavailable"
        };
        self.when.borrow_mut().set_text(format!(
            "{label} · {}",
            locale::current().weekday_month_day(day)
        ));
    }
    fn read(&self, data: &Data) -> Result<Appointment, &'static str> {
        let mut event = self.original.clone();
        event.title = self.title.borrow().value().to_owned();
        let start = self
            .start
            .borrow()
            .date()
            .ok_or("Enter a valid start date.")?;
        let end = self.end.borrow().date().ok_or("Enter a valid end date.")?;
        event.all_day = self.untimed;
        if event.all_day {
            event.from = local(start, 0);
            event.to = local(end, 1440);
        } else {
            let minute = |field: &Shared<TimeField>| {
                let (h, m) = locale::Formats::parse_time(field.borrow().draft())
                    .ok_or("Enter a valid time.")?;
                Ok::<_, &'static str>(u16::from(h) * 60 + u16::from(m))
            };
            event.from = local(start, minute(&self.start_time)?);
            event.to = local(end, minute(&self.end_time)?);
        }
        let repeat = self.repeat.borrow();
        if !repeat.is_valid() {
            return Err("Choose a valid last date on or after the start.");
        }
        let mut rule = repeat.value();
        if rule.frequency == Frequency::Never {
            rule = RepeatRule::default();
        } else if rule.frequency != Frequency::Weekly
            || (rule.days.iter().filter(|&&d| d).count() == 1
                && rule.days[((start.weekday() + 6) % 7) as usize])
        {
            rule.days = [false; 7];
        }
        event.repeats = rule;
        if let Some(i) = self.reminder.borrow().selected() {
            event.reminder = REMINDERS[i];
        }
        event.answer = answer_of(self.answer.borrow().selected());
        if let Some(i) = self.calendar.borrow().selected() {
            event.calendar = self.calendars[i];
        }
        event.online = self.online.borrow().is_checked();
        event.place = self.place.borrow().value().into();
        event.note = self.note.borrow().value().into();
        event.people = self.people(data)?;
        validate(
            event.from,
            event.to,
            if self.original.repeats.frequency == Frequency::Never {
                event.repeats
            } else {
                RepeatRule::default()
            },
        )?;
        Ok(event)
    }
    fn react(&mut self, root: &mut Root, desk: &Desk) -> Edit {
        let mut data = desk.store.borrow_mut();
        if self.delete.borrow_mut().was_clicked() && writable(&data, &self.original) {
            if self.original.repeats.frequency != Frequency::Never {
                return Edit::Choose(Box::new(Change {
                    original: self.original.clone(),
                    after: None,
                    moving: false,
                }));
            }
            let undo = data.delete_event(self.original.id);
            desk.say("Removed from calendar", undo);
            return Edit::Close;
        }
        let answer = root.take_answer("event");
        if matches!(
            answer,
            Some(DialogResult::Cancelled | DialogResult::Discarded)
        ) {
            return Edit::Close;
        }
        // Keep the dates together for a single-day event. Leave a chosen end date alone.
        if let Some(day) = self.start.borrow().date() {
            if day != self.first_date && self.end.borrow().date() == Some(self.first_date) {
                self.end.borrow_mut().set_date(day);
            }
            if day != self.first_date {
                let mut rule = self.repeat.borrow().value();
                if rule.days.iter().filter(|&&d| d).count() == 1
                    && rule.days[((self.first_date.weekday() + 6) % 7) as usize]
                {
                    rule.days = [false; 7];
                }
                *self.repeat.borrow_mut() = RepeatEditor::new()
                    .with_layers(self.layers.clone())
                    .with_start(day)
                    .with_rule(rule);
            }
            self.first_date = day;
        }
        if self.untimed != self.all_day.borrow().is_checked() {
            self.untimed = !self.untimed;
            if !self.untimed && self.start_time.borrow().time() == self.end_time.borrow().time() {
                self.start_time.borrow_mut().set_time(9 * 60);
                self.end_time.borrow_mut().set_time(10 * 60);
            }
            self.show_times();
        }
        if answer.is_some() {
            self.guests.borrow_mut().commit_draft();
        }
        if let Some(slot) = self.openings.borrow_mut().take_selection() {
            self.start_time.borrow_mut().set_time(slot.start);
            self.end_time.borrow_mut().set_time(slot.end);
            self.selected.borrow_mut().set_text(format!(
                "Selected · {}",
                locale::current().time_range(slot.start, slot.end)
            ));
        }
        let draft = self.read(&data);
        self.availability(&data, draft.as_ref().ok());
        let dirty =
            draft.as_ref() != Ok(&self.original) || !self.guests.borrow().draft().is_empty();
        root.set_dialog_dirty(dirty);
        if self.invalid
            && draft
                .as_ref()
                .is_ok_and(|event| !event.title.trim().is_empty())
        {
            self.title.borrow_mut().set_error(false);
            self.invalid = false;
            put(&self.error, Space::fixed(0., 0.));
        }
        if answer.is_none() {
            return Edit::Stay;
        }
        let result = draft.and_then(|event| {
            if event.title.trim().is_empty() {
                self.title.borrow_mut().set_error(true);
                return Err("Give this event a title.");
            }
            if !writable(&data, &event)
                || (event.id != 0
                    && data.occurrence(event.id, self.original.from.day()).as_ref()
                        != Some(&self.original))
            {
                return Err("The event changed. Reopen it to see the latest details.");
            }
            Ok(event)
        });
        match result {
            Ok(event) => {
                let reveal = event.id == 0 || event.from != self.original.from;
                let at = event.from;
                if event != self.original {
                    if self.original.repeats.frequency != Frequency::Never {
                        return Edit::Choose(Box::new(Change {
                            original: self.original.clone(),
                            after: Some(event),
                            moving: false,
                        }));
                    }
                    let local = disconnected(&data, event.calendar);
                    let undo = data.save_event(event);
                    desk.say(
                        if local {
                            "Saved on this device. Retry to sync."
                        } else {
                            "Event saved"
                        },
                        Some(undo),
                    );
                }
                if reveal {
                    Edit::Reveal(at)
                } else {
                    Edit::Close
                }
            }
            Err(message) => {
                self.invalid = true;
                put(&self.error, Text::new(message).tone(Tone::Danger));
                Edit::Stay
            }
        }
    }
}

// Half-open series bounds and holes avoid expanding an unbounded schedule.
// A changed occurrence becomes its own event. A changed tail starts a new series.
#[derive(Clone, Default)]
struct Span {
    // Original series and day offset, or a fixed original day for a detached event.
    origin: Option<AlarmKey>,
    until: Option<i64>,
    skipped: BTreeSet<i64>,
}
impl Span {
    fn shifted(&self, id: u64, days: i64) -> Self {
        let (source, offset) = self.origin.unwrap_or((id, 0));
        Self {
            origin: Some((source, offset - days)),
            until: self.until.map(|d| d + days),
            skipped: self.skipped.iter().map(|d| d + days).collect(),
        }
    }
}
#[derive(Default)]
pub struct Series(BTreeMap<u64, Span>);
impl Series {
    pub fn includes(&self, id: u64, day: i64) -> bool {
        self.0.get(&id).is_none_or(|span| {
            span.until.is_none_or(|end| day < end) && !span.skipped.contains(&day)
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    One,
    Following,
    All,
}

struct Change {
    original: Appointment,
    after: Option<Appointment>,
    moving: bool,
}

impl Data {
    fn occurrence(&self, id: u64, day: i64) -> Option<Appointment> {
        self.events_between(day, day)
            .into_iter()
            .find(|e| e.id == id && e.from.day() == day)
    }
    fn change_repeats(&mut self, change: Change, scope: Scope) -> Result<u64, &'static str> {
        let id = change.original.id;
        let day = change.original.from.day();
        let stale = "This event has changed. Open it again.";
        if self.occurrence(id, day).as_ref() != Some(&change.original)
            || !writable(self, &change.original)
        {
            return Err(stale);
        }
        let index = self.events.iter().position(|e| e.id == id).ok_or(stale)?;
        let first = self.events[index].from.day();
        let scope = if scope == Scope::Following && first == day {
            Scope::All
        } else {
            scope
        };
        let mut after = change.after;
        let mut added = None;
        let before = self.series.0.get(&id).cloned();
        let mut old_span = before.clone().unwrap_or_default();
        if let Some(event) = after.as_mut() {
            let shift = event.from.day() - day;
            if scope == Scope::One {
                event.repeats = RepeatRule::default();
            } else if scope == Scope::Following && event.repeats.end == change.original.repeats.end
            {
                if let RepeatEnd::After(total) = event.repeats.end {
                    let past = self.events[index]
                        .dates()
                        .take_while(|&date| date < day)
                        .count();
                    event.repeats.end = RepeatEnd::After(total.saturating_sub(past as u32));
                }
            }
            validate(event.from, event.to, event.repeats)?;
            if scope == Scope::All {
                let delta = (day - first) * DAY;
                event.from.0 -= delta;
                event.to.0 -= delta;
                validate(event.from, event.to, event.repeats)?;
            } else {
                event.id = self.id();
                added = Some(event.id);
            }
            if event.repeats.frequency != Frequency::Never {
                self.series.0.insert(event.id, old_span.shifted(id, shift));
            } else {
                let origin = self.series.key(&change.original);
                self.series.0.insert(
                    event.id,
                    Span {
                        origin: Some(origin),
                        ..Span::default()
                    },
                );
            }
        }
        let original = self.events[index].clone();
        match scope {
            Scope::All => {
                self.events.remove(index);
                if after.is_none() {
                    self.series.0.remove(&id);
                }
            }
            Scope::One | Scope::Following => {
                if scope == Scope::One {
                    old_span.skipped.insert(day);
                } else {
                    old_span.until = Some(day);
                }
                self.series.0.insert(id, old_span);
            }
        }
        self.events.extend(after);
        Ok(self.undoable(move |data| {
            data.events.retain(|e| e.id != id && Some(e.id) != added);
            data.events.insert(index.min(data.events.len()), original);
            data.series
                .0
                .retain(|&key, _| key != id && Some(key) != added);
            if let Some(span) = before {
                data.series.0.insert(id, span);
            }
        }))
    }
}

struct Question {
    change: Change,
    radios: [Shared<Radio>; 3],
    selected: usize,
}
impl Schedule {
    fn ask_scope(&mut self, change: Change) {
        let removing = change.after.is_none();
        let verb = if removing {
            "Delete"
        } else if change.moving {
            "Move"
        } else {
            "Edit"
        };
        let event = &change.original;
        let mut when = format!("{} · {}", day_name(event.from.day()), event.from.clock());
        if let Some(after) = &change.after {
            if after.from != event.from {
                if after.from.day() != event.from.day() {
                    when.push_str(&format!(
                        " → {} · {}",
                        day_name(after.from.day()),
                        after.from.clock()
                    ));
                } else {
                    when.push_str(&format!(" → {}", after.from.clock()));
                }
            } else if after.to != event.to {
                when.push_str(&format!(" – {}", after.to.clock()));
            }
        }
        let radios =
            ["This one", "This and following", "All events"].map(|label| shared(Radio::new(label)));
        radios[0].borrow_mut().set_selected(true);
        let mut form = Column::new()
            .with_gap(space().s2)
            .push(Text::new(&event.title).weight(FontWeight::SemiBold))
            .push(Text::new(when).tone(Tone::Neutral))
            .push(Rule::horizontal());
        for radio in &radios {
            form = form.push_sized(radio.clone(), rest());
        }
        let mut dialog = Dialog::new(format!("{verb} repeating event"))
            .with_actions("Cancel", if removing { "Delete" } else { "Apply" })
            .with_form(form, Some(radios[0].id()));
        if removing {
            dialog = dialog.with_danger();
        }
        self.question = Some(Question {
            change,
            radios,
            selected: 0,
        });
        self.desk.ask("calendar-scope", dialog);
    }
    fn answer_scope(&mut self, root: &mut Root) {
        let Some(q) = &mut self.question else { return };
        for (i, radio) in q.radios.iter().enumerate() {
            if i != q.selected && radio.borrow().is_selected() {
                q.radios[q.selected].borrow_mut().set_selected(false);
                q.selected = i;
                break;
            }
        }
        let Some(answer) = root.take_answer("calendar-scope") else {
            return;
        };
        let Some(q) = self.question.take() else {
            return;
        };
        self.desk.close();
        if answer != DialogResult::Confirmed {
            if let Some(editor) = &self.editor {
                self.desk.ask("event", Editor::dialog(editor));
            }
            return;
        }
        let scope = [Scope::One, Scope::Following, Scope::All][q.selected];
        let reveal = q.change.after.as_ref().map(|e| e.from);
        let result = self.desk.store.borrow_mut().change_repeats(q.change, scope);
        match result {
            Ok(token) => {
                self.editor = None;
                if let Some(time) = reveal {
                    self.show(date(time.day()));
                }
                self.desk.say(
                    if reveal.is_some() {
                        "Calendar updated"
                    } else {
                        "Removed from calendar"
                    },
                    Some(token),
                );
            }
            Err(error) => {
                if let Some(editor) = &self.editor {
                    put(&editor.error, Text::new(error).tone(Tone::Danger));
                    self.desk.ask("event", Editor::dialog(editor));
                } else {
                    self.desk.trouble(error);
                }
            }
        }
    }
}

// An occurrence keeps its reminder when an edit splits it from the series.
// Single appointments have a stable identity even across a change of date.
type AlarmKey = (u64, i64);
impl Series {
    fn key(&self, event: &Appointment) -> AlarmKey {
        let (id, offset) = self
            .0
            .get(&event.id)
            .and_then(|s| s.origin)
            .unwrap_or((event.id, 0));
        (
            id,
            offset
                + if event.repeats.frequency == Frequency::Never {
                    0
                } else {
                    event.from.day()
                },
        )
    }
}

const MINUTE_MS: i64 = 60_000;
fn elapsed_at(at: At) -> i64 {
    (at.0 - now().0) * MINUTE_MS
}

// Native windows sleep until a single deadline. Headless hosts supply the same
// elapsed time through Tick, with no timer thread or frame requests.
struct AlarmClock {
    start: Instant,
    timers: TimerThread,
    wake: Waker,
    pending: Option<TimerId>,
}
impl AlarmClock {
    fn arm(&mut self, next: Option<i64>) {
        if let Some(id) = self.pending.take() {
            self.timers.cancel(id);
        }
        if let Some(deadline) =
            next.and_then(|ms| self.start.checked_add(Duration::from_millis(ms as u64)))
        {
            let wake = self.wake.clone();
            self.pending = Some(self.timers.schedule_at(deadline, move |_| wake()));
        }
    }
}

enum Response {
    Dismiss,
    Later(i64),
    Start,
}
struct Notice {
    upcoming: bool,
    key: AlarmKey,
    event: Appointment,
    join: Shared<Button>,
    open: Shared<Button>,
    delay: Shared<PickList>,
}
#[derive(Default)]
pub struct Reminders {
    clock: Option<AlarmClock>,
    elapsed: f64,
    revision: Option<u64>,
    next: Option<i64>,
    answers: BTreeMap<AlarmKey, Response>,
    shown: Vec<Notice>,
}

impl Reminders {
    pub fn new(screen: &str, wake: Option<Waker>, data: &mut Data) -> Self {
        let mut reminders = Self {
            clock: wake.map(|wake| AlarmClock {
                start: Instant::now(),
                timers: TimerThread::new(),
                wake,
                pending: None,
            }),
            ..Self::default()
        };
        if matches!(screen, "reminder" | "reminders") {
            reminders.elapsed = elapsed_at(at(0, 10, 45)) as f64;
            if screen == "reminders" {
                if let Some(lunch) = data.events.iter_mut().find(|e| e.id == 204) {
                    lunch.from = at(0, 11, 45);
                    lunch.to = at(0, 12, 30);
                    lunch.reminder = Some(60);
                }
            }
        }
        reminders
    }

    pub fn react(&mut self, desk: &Desk, root: &mut Root, event: &Event) {
        if let Some(clock) = &self.clock {
            self.elapsed = clock.start.elapsed().as_secs_f64() * 1000.;
        } else if let Event::Tick { dt_ms } = event {
            self.elapsed += f64::from(*dt_ms);
        }

        if self.shown.is_empty() {
            return;
        }
        if let Some(answer) = root.take_answer("reminders") {
            for notice in &self.shown {
                let response = if answer != DialogResult::Confirmed {
                    Response::Dismiss
                } else {
                    match notice.delay.borrow().selected() {
                        Some(0) => Response::Later(self.elapsed as i64 + 5 * MINUTE_MS),
                        Some(1) if elapsed_at(notice.event.from) > self.elapsed as i64 => {
                            Response::Start
                        }
                        _ => Response::Dismiss,
                    }
                };
                self.answers.insert(notice.key, response);
            }
        } else if let Some(notice) = self
            .shown
            .iter()
            .find(|n| n.open.borrow_mut().was_clicked())
        {
            self.answers.insert(notice.key, Response::Dismiss);
            desk.go(Target::Occurrence(notice.event.id, notice.event.from.day()));
        } else if let Some(notice) = self
            .shown
            .iter()
            .find(|n| n.join.borrow_mut().was_clicked())
        {
            self.answers.insert(notice.key, Response::Dismiss);
            desk.say(format!("Joining “{}”", notice.event.title), None);
        } else {
            return;
        }
        self.shown.clear();
        self.revision = None;
        root.close_dialog();
    }

    /// The events a person is reminded of at the moment.
    pub fn shown(&self) -> impl Iterator<Item = &Appointment> {
        self.shown.iter().map(|n| &n.event)
    }

    pub fn refresh(&mut self, desk: &Desk, root: &mut Root) {
        let data = desk.store.borrow();
        let time = self.elapsed as i64;
        if self.revision == Some(data.revision) && self.next.is_none_or(|next| next > time) {
            return;
        }
        // A form in progress keeps the keyboard. Re-evaluate the events when it closes.
        if self.shown.is_empty() && root.is_dialog_open() {
            return;
        }
        self.revision = Some(data.revision);
        let (due, next) = self.due(&data, time);
        if self.next != next {
            self.next = next;
            if let Some(clock) = &mut self.clock {
                clock.arm(next);
            }
        }
        if self
            .shown
            .iter()
            .map(|n| (&n.event, n.upcoming))
            .eq(due.iter().map(|e| (e, elapsed_at(e.from) > time)))
        {
            return;
        }
        if !self.shown.is_empty() {
            root.close_dialog();
            self.shown.clear();
        }
        if !due.is_empty() {
            self.show(root, &data, due);
        }
    }

    // Only search up to the first upcoming alarm in each series, even for a
    // calendar that continues indefinitely. An ended or skipped date is silent.
    fn due(&self, data: &Data, time: i64) -> (Vec<Appointment>, Option<i64>) {
        let mut due = Vec::new();
        let mut next = None;
        let current = At(now().0 + time / MINUTE_MS);
        for event in &data.events {
            let Some(lead) = event.reminder else { continue };
            if event.answer == Answer::No
                || !data.calendars.get(event.calendar).is_some_and(|c| c.shown)
            {
                continue;
            }
            let span = data.series.0.get(&event.id);
            let earliest = current.day() - (event.to.0 - event.from.0) / DAY - 1;
            for date in event.dates() {
                if span.and_then(|s| s.until).is_some_and(|end| date >= end) {
                    break;
                }
                if date < earliest || !data.series.includes(event.id, date) {
                    continue;
                }
                let shift = (date - event.from.day()) * DAY;
                let mut here = event.clone();
                here.from.0 += shift;
                here.to.0 += shift;
                if here.to <= current {
                    continue;
                }
                let start = elapsed_at(here.from);
                let alarm = match self.answers.get(&data.series.key(&here)) {
                    Some(Response::Dismiss) => continue,
                    Some(Response::Later(ms)) => *ms,
                    Some(Response::Start) => start,
                    None => start - i64::from(lead) * MINUTE_MS,
                };
                if alarm > time {
                    next = Some(next.unwrap_or(alarm).min(alarm));
                    break;
                }
                if alarm >= 0 {
                    // Drop “Until it starts” if the reminder is still open at the start.
                    if start > time {
                        next = Some(next.unwrap_or(start).min(start));
                    }
                    due.push(here);
                }
            }
        }
        due.sort_by_key(|e| e.from);
        (due, next)
    }

    fn show(&mut self, root: &mut Root, data: &Data, due: Vec<Appointment>) {
        let many = due.len() > 1;
        let s = space();
        let layers = std::rc::Rc::new(std::cell::RefCell::new(LayerStack::default()));
        let mut form = Column::new().with_gap(s.s4);
        for event in due {
            if !self.shown.is_empty() {
                form = form.push(Rule::horizontal());
            }
            let join = shared(Button::new("Join"));
            let open = shared(Button::new("Open"));
            let mut actions = Row::new().with_gap(s.s2).push(open.clone());
            if data.online && event.online {
                actions = actions.push(join.clone());
            }
            let mut options = vec!["5 minutes"];
            let upcoming = elapsed_at(event.from) > self.elapsed as i64;
            if upcoming {
                options.push("Until it starts");
            }
            if many {
                options.push("Dismiss");
            }
            let mut picker = PickList::new(options)
                .with_layers(layers.clone())
                .with_label("Remind me");
            picker.set_selected(0);
            let delay = shared(picker);
            let when = format!(
                "{} · {}",
                if event.from.day() == At(now().0 + self.elapsed as i64 / MINUTE_MS).day() {
                    "Today".into()
                } else {
                    locale::current().long_weekday_month_day(date(event.from.day()))
                },
                if event.all_day {
                    "All day".to_owned()
                } else {
                    event.hours()
                }
            );
            let mut info = Column::new()
                .with_gap(0.)
                .push(Text::new(&event.title).weight(FontWeight::SemiBold))
                .push(Text::new(when).tone(Tone::Neutral));
            if !event.place.is_empty() {
                info = info.push(Text::new(&event.place).tone(Tone::Neutral));
            }
            form = form.push_sized(
                Column::new()
                    .with_gap(s.s2)
                    .push_sized(info, rest())
                    .push(actions)
                    .push_sized(FormRow::new("Remind me", delay.clone()), rest()),
                rest(),
            );
            self.shown.push(Notice {
                upcoming,
                key: data.series.key(&event),
                event,
                join,
                open,
                delay,
            });
        }
        let dialog = Dialog::new(if many {
            "Event reminders"
        } else {
            "Event reminder"
        })
        .with_layers(layers)
        .with_actions(if many { "Dismiss all" } else { "Dismiss" }, "Snooze")
        .with_form(form, None);
        root.show("reminders", dialog);
    }
}
