use super::*;
mod input;
mod view;
#[derive(Clone, Copy, Eq, PartialEq)]
enum Action {
    Slot(Pos),
    Extend(Pos),
    More,
    Prev,
    Next,
    View,
    Day(usize),
    Earlier,
    Later,
}
#[derive(Clone, Copy)]
struct Job<'a> {
    start: i32,
    end: i32,
    role: &'a str,
}
impl<'a> Job<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let (first, role) = text.split_once(' ').unwrap_or((text, ""));
        if !first.contains(':') {
            return Some(Self {
                start: 540,
                end: 1020,
                role: text,
            });
        }
        let clock = |s: &str| -> Option<i32> {
            let (h, m) = s.split_once(':')?;
            let h = h.parse::<i32>().ok()?;
            let m = m.parse::<i32>().ok()?;
            if !(0..24).contains(&h) || !(0..60).contains(&m) {
                return None;
            }
            Some(h * 60 + m)
        };
        let (a, b) = first.split_once(['-', '–'])?;
        let start = clock(a)?;
        let mut end = clock(b)?;
        if end == start {
            return None;
        }
        if end < start {
            end += 1440
        }
        Some(Self {
            start,
            end,
            role: if role.is_empty() {
                "Shift"
            } else {
                role.trim()
            },
        })
    }
    fn hours(self) -> f32 {
        (self.end - self.start) as f32 / 60.
    }
    fn clock(m: i32) -> String {
        format!("{:02}:{:02}", m / 60 % 24, m % 60)
    }
    fn time(self) -> String {
        format!("{}–{}", Self::clock(self.start), Self::clock(self.end))
    }
}
struct Drag {
    from: Pos,
    resizing: bool,
    origin: P,
    proposed: Option<String>,
    over: Option<Pos>,
}
/// Staffing calendar with an open pool, handoff checks, day and week views.
pub struct ShiftBoard {
    hits: Hits<Action>,
    roles: Categories,
    people: Vec<String>,
    days: Vec<String>,
    jobs: Rows,
    open: Vec<String>,
    target: Vec<f32>,
    rest: f32,
    totals: Vec<f32>,
    edits: Vec<Pos>,
    history: Vec<Vec<(Pos, String)>>,
    cursor: Pos,
    grab: Option<Pos>,
    drag: Option<Drag>,
    notice: String,
    first: Pos,
    room: Pos,
    one: bool,
    area: R,
    edit: R,
}
desk!(ShiftBoard);
impl ShiftBoard {
    /// Indices of the last transaction's shifts, with row zero for open shifts and one for the first person.
    /// Read once after each input, including undo.
    pub fn take_edits(&mut self) -> Vec<(usize, usize)> {
        std::mem::take(&mut self.edits)
    }
    /// Whether this is an empty slot or a shift that the editor can accept.
    pub fn valid_shift(text: &str) -> bool {
        text.is_empty() || Job::parse(text).is_some()
    }
    /// One assignment per person per day, for example `08:00-16:00 Studio`.
    /// A bare role uses 09:00–17:00. Empty strings are available. Overnight spans cross midnight.
    pub fn new(
        people: impl IntoIterator<Item = impl Into<String>>,
        days: impl IntoIterator<Item = impl Into<String>>,
        jobs: impl IntoIterator<Item = impl IntoIterator<Item = impl Into<String>>>,
    ) -> Self {
        let people = strings(people);
        let days = strings(days);
        let mut jobs = records(jobs);
        jobs.resize_with(jobs.len().max(people.len()), Vec::new);
        let totals = jobs
            .iter()
            .map(|r| {
                r.iter()
                    .take(days.len())
                    .filter_map(|v| Job::parse(v))
                    .map(Job::hours)
                    .sum()
            })
            .collect();
        let mut roles = Categories::default();
        for job in jobs
            .iter()
            .take(people.len())
            .flat_map(|row| row.iter().take(days.len()))
            .filter_map(|v| Job::parse(v))
        {
            roles.add(job.role)
        }
        Self {
            roles,
            hits: Hits::new(),
            target: vec![40.; people.len()],
            open: vec![String::new(); days.len()],
            people,
            days,
            jobs,
            rest: 11.,
            totals,
            edits: vec![],
            history: vec![],
            cursor: (0, 0),
            grab: None,
            drag: None,
            notice: String::new(),
            first: (0, 0),
            room: (1, 1),
            one: false,
            area: R::ZERO,
            edit: R::ZERO,
        }
    }
    /// Supply unassigned shifts in day order.
    pub fn with_open(mut self, values: impl IntoIterator<Item = impl Into<String>>) -> Self {
        for (dst, src) in self.open.iter_mut().zip(values) {
            *dst = src.into();
            if let Some(job) = Job::parse(dst) {
                self.roles.add(job.role)
            }
        }
        self
    }
    /// Choose a theme data palette index for a role, overriding first-appearance order.
    pub fn with_role_color(mut self, role: &str, index: usize) -> Self {
        self.roles.assign(role, index);
        self
    }
    /// Set each person's hours target for the supplied period (default 40).
    pub fn with_targets(mut self, values: impl IntoIterator<Item = f32>) -> Self {
        for (t, v) in self.target.iter_mut().zip(values) {
            *t = v.max(0.)
        }
        self
    }
    /// Set the minimum break between shifts in hours. Zero disables short rest warnings.
    pub fn with_rest(mut self, hours: f32) -> Self {
        self.rest = hours.max(0.);
        self
    }
    /// Show a skeleton until the schedule arrives.
    pub fn set_loading(&mut self, v: bool) {
        self.hits.loading = v
    }
    /// Current assignments in input order.
    pub fn shifts(&self) -> &[Vec<String>] {
        &self.jobs
    }
    /// Unassigned shifts in day order.
    pub fn open_shifts(&self) -> &[String] {
        &self.open
    }
    /// Scheduled hours for one zero-based person.
    pub fn hours(&self, person: usize) -> f32 {
        self.totals.get(person).copied().unwrap_or_default()
    }
    /// Timing warning for a zero-based person and day, including overnight overlaps.
    pub fn warning(&self, person: usize, day: usize) -> Option<&'static str> {
        if person >= self.people.len() || day >= self.days.len() {
            return None;
        }
        let text = self.get((person + 1, day));
        if text.is_empty() {
            return None;
        }
        let Some(current) = Job::parse(text) else {
            return Some("Check time");
        };
        let previous = day
            .checked_sub(1)
            .and_then(|d| Job::parse(self.get((person + 1, d))))?;
        let gap = current.start + 1440 - previous.end;
        if gap < 0 {
            Some("Overlap")
        } else if (gap as f32) < self.rest * 60. {
            Some("Short rest")
        } else {
            None
        }
    }
    fn person(&self, i: usize) -> &str {
        if i == 0 { "Open" } else { &self.people[i - 1] }
    }
    fn get(&self, (i, k): Pos) -> &str {
        let row = if i == 0 {
            &self.open
        } else {
            &self.jobs[i - 1]
        };
        row.get(k).map_or("", String::as_str)
    }
    fn set(&mut self, (i, k): Pos, text: String) -> String {
        if let Some(job) = Job::parse(&text) {
            self.roles.add(job.role)
        }
        let row = if i == 0 {
            &mut self.open
        } else {
            &mut self.jobs[i - 1]
        };
        if k >= row.len() {
            row.resize(k + 1, String::new())
        }
        let old = std::mem::replace(&mut row[k], text);
        if i > 0 {
            self.totals[i - 1] +=
                Job::parse(&row[k]).map_or(0., Job::hours) - Job::parse(&old).map_or(0., Job::hours)
        }
        old
    }
    fn apply(&mut self, at: Pos, text: String, source: Option<Pos>) {
        if self.days.is_empty() {
            return;
        }
        if source == Some(at) {
            return;
        }
        if source.is_some() && !self.get(at).is_empty() {
            self.notice = "Already staffed".into();
            return;
        }
        let (i, k) = at;
        if i > 0 {
            if let Some(job) = Job::parse(&text) {
                let prev = k
                    .checked_sub(1)
                    .filter(|&j| source != Some((i, j)))
                    .and_then(|j| Job::parse(self.get((i, j))));
                let next = if source == Some((i, k + 1)) {
                    None
                } else {
                    Job::parse(self.get((i, k + 1)))
                };
                if prev.is_some_and(|p| p.end > 1440 + job.start)
                    || next.is_some_and(|n| job.end > 1440 + n.start)
                {
                    self.notice = "Shift overlap".into();
                    return;
                }
            }
        }
        let mut before = vec![(at, self.set(at, text))];
        if let Some(p) = source {
            before.push((p, self.set(p, String::new())))
        }
        self.edits = before.iter().map(|c| c.0).collect();
        self.history.push(before);
        self.select(at);
        self.notice.clear()
    }
    fn undo(&mut self) {
        if let Some(transaction) = self.history.pop() {
            self.edits = transaction.iter().map(|c| c.0).collect();
            for (at, v) in transaction {
                self.set(at, v);
                self.select(at)
            }
            self.notice.clear();
            self.grab = None
        }
    }
    fn select(&mut self, (i, k): Pos) {
        let i = i.min(self.people.len());
        let k = k.min(self.days.len().saturating_sub(1));
        self.cursor = (i, k);
        if i > 0 {
            self.first.0 = self.first.0.min(i - 1).max(i.saturating_sub(self.room.0))
        }
        self.first.1 = self.first.1.min(k).max((k + 1).saturating_sub(self.room.1))
    }
}
