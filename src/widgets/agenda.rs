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
                    Rect::new(next, y + m.row - t.focus_width, size, t.focus_width),
                    t.radii.pill,
                    Some(p.accent_ink),
                    None,
                )
            }
            next += size + s.s2;
        }
        y += m.row + s.s3;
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
                let time = |n: u16| format!("{:02}:{:02}", n / 60, n % 60);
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
                    time(item.start),
                    time(item.end)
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
