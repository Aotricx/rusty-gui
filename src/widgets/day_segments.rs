//! Day-local slices of caller-expanded occurrences and deterministic collision groups.
use crate::SimpleDate;
use std::{cmp::Reverse, collections::BinaryHeap};

/// Reason a slice cannot be placed. Skip or correct that input before layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentError {
    /// Not a real Gregorian date.
    InvalidDate,
    /// Empty, reversed or outside a single day.
    InvalidTime,
}

/// Presentation and editing state of an occurrence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SegmentState {
    /// Ordinary appointment.
    #[default]
    Scheduled,
    /// The person declined this invitation.
    Declined,
    /// A change is being saved. Editing is suspended.
    Pending,
    /// Cancelled by the organizer. Editing is disabled.
    Cancelled,
}

/// One display day of an occurrence. Reuse the key across its midnight splits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaySegment {
    key: String,
    date: SimpleDate,
    start: u16,
    end: u16,
    all_day: bool,
    pub(super) title: String,
    pub(super) source: usize,
    pub(super) state: SegmentState,
    editable: bool,
}
impl DaySegment {
    /// Minutes from local midnight, including the start and excluding the end.
    /// Split overnight events before calling. Editing requires explicit permission.
    pub fn new(
        key: impl Into<String>,
        date: SimpleDate,
        start: u16,
        end: u16,
    ) -> Result<Self, SegmentError> {
        SimpleDate::new(date.year, date.month, date.day).ok_or(SegmentError::InvalidDate)?;
        if start >= end || end > 1440 {
            return Err(SegmentError::InvalidTime);
        }
        Ok(Self {
            key: key.into(),
            date,
            start,
            end,
            all_day: false,
            title: String::new(),
            source: 0,
            state: SegmentState::default(),
            editable: false,
        })
    }
    /// Make an untimed band, separate from a midnight-to-midnight timed block.
    pub fn all_day(key: impl Into<String>, date: SimpleDate) -> Result<Self, SegmentError> {
        Ok(Self {
            all_day: true,
            ..Self::new(key, date, 0, 1440)?
        })
    }
    /// Set the visible and accessible title. Empty titles have a neutral fallback.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    /// Set a stable source index into the theme's data palette.
    #[must_use]
    pub fn with_source(mut self, index: usize) -> Self {
        self.source = index;
        self
    }
    /// Set the response or update state.
    #[must_use]
    pub fn with_state(mut self, state: SegmentState) -> Self {
        self.state = state;
        self
    }
    /// Allow proposals to move or resize a timed occurrence.
    #[must_use]
    pub fn with_editable(mut self, allowed: bool) -> Self {
        self.editable = allowed;
        self
    }
    /// Stable occurrence identifier supplied by the caller.
    pub fn key(&self) -> &str {
        &self.key
    }
    /// Local display date.
    pub fn date(&self) -> SimpleDate {
        self.date
    }
    /// First included minute.
    pub fn start(&self) -> u16 {
        self.start
    }
    /// Exclusive end, up to and including 1440.
    pub fn end(&self) -> u16 {
        self.end
    }
    /// Whether this belongs in the untimed strip.
    pub fn is_all_day(&self) -> bool {
        self.all_day
    }
    /// Whether this slice currently accepts a move or resize proposal.
    pub fn editable(&self) -> bool {
        self.editable
            && !self.all_day
            && !matches!(self.state, SegmentState::Cancelled | SegmentState::Pending)
    }
}

/// Horizontal placement within one connected cluster of timed events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lane<'a> {
    /// Original event, including its local date.
    pub segment: &'a DaySegment,
    /// Zero-based leftmost lane.
    pub column: usize,
    /// Simultaneous capacity of this group.
    pub count: usize,
    /// Number of contiguous lanes available for the entire duration.
    pub span: usize,
}

/// Arrange independent days in order of start, longer first, then occurrence key.
/// Untimed items are omitted. Touching intervals share a lane.
#[must_use]
pub fn arrange_day(rows: &[DaySegment]) -> Vec<Lane<'_>> {
    let mut lanes: Vec<_> = rows
        .iter()
        .filter(|s| !s.all_day)
        .map(|segment| Lane {
            segment,
            column: 0,
            count: 1,
            span: 1,
        })
        .collect();
    lanes.sort_by_key(|l| {
        let s = l.segment;
        (s.date, s.start, Reverse(s.end), s.key())
    });
    let mut rest = lanes.as_mut_slice();
    while let Some(first) = rest.first() {
        let day = first.segment.date;
        let mut end = first.segment.end;
        let mut n = 1;
        while n < rest.len() && rest[n].segment.date == day && rest[n].segment.start < end {
            end = end.max(rest[n].segment.end);
            n += 1;
        }
        let (group, next) = rest.split_at_mut(n);
        if n > 1 {
            place(group);
        }
        rest = next;
    }
    lanes
}

fn place(group: &mut [Lane<'_>]) {
    let mut active = BinaryHeap::new();
    let mut free = BinaryHeap::new();
    let mut count = 0;
    for lane in &mut *group {
        while let Some(&Reverse((end, col))) = active.peek() {
            if end > lane.segment.start {
                break;
            }
            active.pop();
            free.push(Reverse(col));
        }
        lane.column = free.pop().map_or_else(
            || {
                count += 1;
                count - 1
            },
            |Reverse(col)| col,
        );
        active.push(Reverse((lane.segment.end, lane.column)));
    }
    // Sweep from right to left. At each minute remember the nearest occupied
    // column. This bounds work even for very dense calendars.
    let mut right = [count; 1440];
    let mut order: Vec<_> = group.iter_mut().collect();
    order.sort_unstable_by_key(|l| Reverse(l.column));
    for lane in order {
        let s = lane.segment;
        let minutes = &mut right[s.start as usize..s.end as usize];
        lane.span = minutes.iter().copied().min().unwrap_or(count) - lane.column;
        lane.count = count;
        minutes.fill(lane.column);
    }
}
