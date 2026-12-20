//! Date-based scheduling and meeting responses for a host-supplied calendar.
use super::agent::common::{Chrome, Doc, Model, Shell, Stop, metrics, model_widget, text_width};
use crate::{
    AccessRole, ButtonVariant, EventResponse, Point, Rect, Semantics, SimpleDate, UiContext,
};

/// Current response to a calendar invitation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rsvp {
    /// No response yet.
    Pending,
    /// Attending.
    Accepted,
    /// May attend.
    Tentative,
    /// Not attending.
    Declined,
}
/// An interval on a single day in the host's display time zone.
#[derive(Debug, Clone)]
pub struct Meeting {
    id: String,
    title: String,
    date: SimpleDate,
    start: u16,
    end: u16,
    online: bool,
    location: String,
    attendees: Vec<String>,
    response: Rsvp,
}
impl Meeting {
    /// Start and exclusive end are minutes from midnight, with 1440 allowed as the end.
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        date: SimpleDate,
        start: u16,
        end: u16,
    ) -> Option<Self> {
        SimpleDate::new(date.year, date.month, date.day)?;
        (start < end && end <= 1440).then(|| Self {
            id: id.into(),
            title: title.into(),
            date,
            start,
            end,
            online: false,
            location: String::new(),
            attendees: Vec::new(),
            response: Rsvp::Pending,
        })
    }
    /// Enable a host-handled Join action.
    #[must_use]
    pub fn online(mut self) -> Self {
        self.online = true;
        self
    }
    /// Room name or dial-in description.
    #[must_use]
    pub fn with_location(mut self, location: impl Into<String>) -> Self {
        self.location = location.into();
        self
    }
    /// Participants shown when expanded.
    #[must_use]
    pub fn with_attendees(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.attendees = names.into_iter().map(Into::into).collect();
        self
    }
    /// Set the initial invitation response.
    #[must_use]
    pub fn with_response(mut self, response: Rsvp) -> Self {
        self.response = response;
        self
    }
    /// Local date for use in a calendar.
    #[must_use]
    pub fn date(&self) -> SimpleDate {
        self.date
    }
}
/// Request for the host, keyed by meeting ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgendaAction {
    /// Request a meeting connection.
    Join(String),
    /// Request that the new response be saved.
    Respond(String, Rsvp),
}
/// Day and Monday-first week agenda with expandable invitations and conflict detection.
pub struct Agenda {
    shell: Shell,
    date: SimpleDate,
    meetings: Vec<Meeting>,
    expanded: Option<usize>,
    week: bool,
    action: Option<AgendaAction>,
}
impl Agenda {
    /// Sorts invitations chronologically. Supply a unique ID per occurrence.
    #[must_use]
    pub fn new(date: SimpleDate, mut meetings: Vec<Meeting>) -> Self {
        meetings.sort_by_key(|m| (m.date, m.start));
        Self {
            shell: Shell::new(),
            date: SimpleDate::new(date.year, date.month, date.day)
                .unwrap_or_else(SimpleDate::today),
            meetings,
            expanded: None,
            week: false,
            action: None,
        }
    }
    /// Reveal another date while retaining saved responses.
    pub fn set_date(&mut self, date: SimpleDate) {
        if date != self.date && SimpleDate::new(date.year, date.month, date.day).is_some() {
            self.date = date;
            self.expanded = None;
        }
    }
    /// Selected date, also used as the anchor for week view.
    #[must_use]
    pub fn date(&self) -> SimpleDate {
        self.date
    }
    /// Current meetings including local responses.
    #[must_use]
    pub fn meetings(&self) -> &[Meeting] {
        &self.meetings
    }
    /// Whether all seven days are visible.
    #[must_use]
    pub fn is_week(&self) -> bool {
        self.week
    }
    /// Response for an occurrence.
    #[must_use]
    pub fn response(&self, id: &str) -> Option<Rsvp> {
        self.meetings
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.response)
    }
    /// True for overlapping non-declined meetings. Adjacent meetings do not conflict.
    #[must_use]
    pub fn conflicts(&self, id: &str) -> bool {
        self.meetings
            .iter()
            .find(|m| m.id == id)
            .is_some_and(|m| self.overlaps(m))
    }
    fn on(&self, d: SimpleDate) -> std::ops::Range<usize> {
        self.meetings.partition_point(|m| m.date < d)
            ..self.meetings.partition_point(|m| m.date <= d)
    }
    fn overlaps(&self, m: &Meeting) -> bool {
        m.response != Rsvp::Declined
            && self.meetings[self.on(m.date)].iter().any(|n| {
                m.id != n.id && n.response != Rsvp::Declined && m.start < n.end && n.start < m.end
            })
    }
    /// Take the latest action once.
    pub fn take_action(&mut self) -> Option<AgendaAction> {
        self.action.take()
    }
}

impl Model for Agenda {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "Agenda"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group).named(format!("Agenda for {}", self.date.format_iso()))
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let m = metrics(ctx);
        let mut d = Doc::new();
        let x = o.x + m.pad;
        let width = w - 2. * m.pad;
        let mut y = o.y + m.pad;
        // Keep the active rule outside the largest focus ring, even on pointer input.
        let rule_y = y + m.row + t.focus_offset + t.focus_width + s.s0_5;
        let mut next = x;
        for (i, name) in ["Day", "Week"].into_iter().enumerate() {
            let size = (text_width(name, m.copy) + s.s6).max(m.row);
            let rect = Rect::new(next, y, size, m.row);
            d.stop(
                Stop::new(i as u64, rect, name)
                    .chrome(Chrome::Button(ButtonVariant::Secondary))
                    .arrow(),
            );
            if i == usize::from(self.week) {
                d.rect(
                    Rect::new(rect.x, rule_y, rect.width, t.focus_width),
                    t.radii.pill,
                    Some(p.accent_ink),
                    None,
                )
            }
            next += size + s.s2.max(m.gap);
        }
        y = rule_y + t.focus_width + s.s2;
        let start = if self.week {
            self.date
                .add_days(-i32::from((self.date.weekday() + 6) % 7))
        } else {
            self.date
        };
        for offset in 0..if self.week { 7 } else { 1 } {
            let date = start.add_days(offset);
            if offset > 0 && date == start.add_days(offset - 1) {
                break;
            }
            let day = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][date.weekday() as usize];
            let range = self.on(date);
            let suffix = if range.is_empty() {
                "    No meetings"
            } else {
                ""
            };
            d.text(
                Rect::new(x, y, width, t.control_heights.xs),
                &format!("{day}   {}{suffix}", date.format_iso()),
                m.copy,
                p.text,
            );
            y += t.control_heights.xs + s.s2;
            d.line(Point::new(x, y), Point::new(x + width, y), p.border);
            y += s.s2;
            for i in range {
                let item = &self.meetings[i];
                let open = self.expanded == Some(i);
                let key = 10 + i as u64 * 5;
                let title =
                    d.disclosure(Rect::new(x, y, width, m.row), key, &item.title, open, ctx);
                d.text(title, &item.title, m.copy, p.text);
                y += m.row + s.s1;

                let status = match item.response {
                    Rsvp::Pending => "Invited",
                    Rsvp::Accepted => "Accepted",
                    Rsvp::Tentative => "Tentative",
                    Rsvp::Declined => "Declined",
                };
                let warning = if self.overlaps(item) {
                    "   ·   Conflict"
                } else {
                    ""
                };
                let detail = format!(
                    "{} – {}   ·   {status}{warning}",
                    clock(item.start),
                    clock(item.end)
                );
                y += d.para(x + s.s2, y, width - s.s2, &detail, m.label, p.muted) + s.s3;
                if open {
                    for line in [&item.location, &item.attendees.join(", ")] {
                        if !line.is_empty() {
                            y += d.para(x + s.s2, y, width - s.s2, line, m.copy, p.text) + s.s2
                        }
                    }
                    let mut left = x;
                    for (j, name) in ["Accept", "Tentative", "Decline", "Join"]
                        .iter()
                        .enumerate()
                    {
                        if j == 3 && !item.online {
                            continue;
                        }
                        let b = (text_width(name, m.copy) + s.s6).max(m.row).min(width);
                        if left > x && left + b > x + width {
                            left = x;
                            y += m.row + s.s2;
                        }
                        let variant = if j == 3 {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        };
                        d.stop(
                            Stop::new(key + 1 + j as u64, Rect::new(left, y, b, m.row), *name)
                                .chrome(Chrome::Button(variant))
                                .arrow(),
                        );
                        left += b + s.s2;
                    }
                    y += m.row + s.s4;
                }
            }
        }
        d.height = y - o.y + m.pad;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn activate(&mut self, key: u64, _: &UiContext<'_>) -> EventResponse {
        if key < 2 {
            self.week = key == 1
        } else if key >= 10 {
            let i = ((key - 10) / 5) as usize;
            let Some(m) = self.meetings.get_mut(i) else {
                return EventResponse::IGNORED;
            };
            match (key - 10) % 5 {
                0 => self.expanded = (self.expanded != Some(i)).then_some(i),
                4 => self.action = Some(AgendaAction::Join(m.id.clone())),
                k => {
                    m.response = [Rsvp::Accepted, Rsvp::Tentative, Rsvp::Declined][k as usize - 1];
                    self.action = Some(AgendaAction::Respond(m.id.clone(), m.response));
                }
            }
        }
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(Agenda);

/// Free/busy strip and suggested start times for one day. Supply the union of
/// calendars for attendees whose availability matters.
pub struct Availability {
    shell: Shell,
    day: SimpleDate,
    hours: std::ops::Range<u16>,
    duration: u16,
    busy: Vec<std::ops::Range<u16>>,
    selection: Option<std::ops::Range<u16>>,
}
impl Availability {
    /// Show half-hour openings between 09:00 and 17:00 by default.
    #[must_use]
    pub fn new(day: SimpleDate, meetings: &[Meeting]) -> Self {
        let mut result = Self {
            shell: Shell::new(),
            day,
            hours: 540..1020,
            duration: 30,
            busy: Vec::new(),
            selection: None,
        };
        result.update(day, meetings);
        result
    }
    /// Update the day or attendee calendars. Overlaps are coalesced once here.
    pub fn update(&mut self, day: SimpleDate, meetings: &[Meeting]) {
        self.day = day;
        self.selection = None;
        let mut ranges: Vec<_> = meetings
            .iter()
            .filter(|m| m.date == day && m.response != Rsvp::Declined)
            .map(|m| m.start..m.end)
            .collect();
        ranges.sort_unstable_by_key(|r| r.start);
        self.busy.clear();
        for r in ranges {
            if let Some(last) = self.busy.last_mut() {
                if last.end >= r.start {
                    last.end = last.end.max(r.end);
                    continue;
                }
            }
            self.busy.push(r)
        }
    }
    /// Override the work interval in minutes from midnight. Invalid intervals are ignored.
    #[must_use]
    pub fn with_hours(mut self, start: u16, end: u16) -> Self {
        if start < end && end <= 1440 {
            self.hours = start..end
        }
        self
    }
    /// Meeting duration in minutes, clamped to one minute through one day.
    #[must_use]
    pub fn with_duration(mut self, minutes: u16) -> Self {
        self.duration = minutes.clamp(1, 1440);
        self
    }
    /// Non-overlapping appointments on a grid anchored at the start of working hours.
    #[must_use]
    pub fn openings(&self) -> Vec<std::ops::Range<u16>> {
        let mut busy = self.busy.iter().peekable();
        self.hours
            .clone()
            .step_by(self.duration as usize)
            .filter_map(|start| {
                let end = start + self.duration;
                while busy.peek().is_some_and(|r| r.end <= start) {
                    busy.next();
                }
                (end <= self.hours.end && busy.peek().is_none_or(|r| end <= r.start))
                    .then_some(start..end)
            })
            .collect()
    }
    /// Take the proposed interval for a new meeting. No invitation is sent.
    pub fn take_selection(&mut self) -> Option<std::ops::Range<u16>> {
        self.selection.take()
    }
}
fn clock(n: u16) -> String {
    format!("{:02}:{:02}", n / 60, n % 60)
}
impl Model for Availability {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "Availability"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named(format!("Available times for {}", self.day.format_iso()))
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let m = metrics(ctx);
        let mut d = Doc::new();
        let x = o.x + m.pad;
        let mut y = o.y + m.pad;
        let width = (w - 2. * m.pad).max(0.);
        let label = format!(
            "{} – {}    ·    {} min slots",
            clock(self.hours.start),
            clock(self.hours.end),
            self.duration
        );
        y += d.para(x, y, width, &label, m.copy, p.text) + s.s3;
        let bar = Rect::new(x, y, width, s.s3);
        d.rect(bar, t.radii.pill, Some(p.border_subtle), None);
        let scale = width / f32::from(self.hours.end - self.hours.start);
        for r in &self.busy {
            let a = r.start.max(self.hours.start);
            let b = r.end.min(self.hours.end);
            if a < b {
                d.rect(
                    Rect::new(
                        x + f32::from(a - self.hours.start) * scale,
                        y,
                        f32::from(b - a) * scale,
                        s.s3,
                    ),
                    t.radii.pill,
                    Some(p.muted),
                    None,
                )
            }
        }
        y += s.s3 + s.s4;
        let slots = self.openings();
        let mut left = x;
        if slots.is_empty() {
            y += d.para(x, y, width, "No openings in working hours", m.copy, p.muted)
        } else {
            for r in slots.iter().take(4) {
                let name = clock(r.start);
                let b = (text_width(&name, m.copy) + s.s6).max(m.row).min(width);
                if left > x && left + b > x + width {
                    left = x;
                    y += m.row + s.s2
                }
                d.stop(
                    Stop::new(u64::from(r.start), Rect::new(left, y, b, m.row), name)
                        .chrome(Chrome::Button(ButtonVariant::Secondary))
                        .arrow(),
                );
                left += b + s.s2;
            }
            y += m.row;
        }
        d.height = y - o.y + m.pad;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn activate(&mut self, key: u64, _: &UiContext<'_>) -> EventResponse {
        self.selection = self
            .openings()
            .into_iter()
            .find(|r| u64::from(r.start) == key);
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(Availability);
