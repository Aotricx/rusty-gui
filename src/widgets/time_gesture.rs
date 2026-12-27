//! Editable local ranges. No time zone conversion or persistence happens here.
use crate::{
    DaySegment, SimpleDate, TimeSlot,
    civil::{civil_from_days, days_from_civil},
};

/// A draft for host validation and confirmation. Endpoints are exclusive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleIntent {
    /// Propose a new appointment.
    Create {
        /// First included minute.
        start: TimeSlot,
        /// First excluded minute.
        end: TimeSlot,
    },
    /// Change the start, preserving duration.
    Move {
        /// Original occurrence.
        key: String,
        /// Proposed start.
        start: TimeSlot,
        /// Proposed end.
        end: TimeSlot,
    },
    /// Change the end while keeping the start.
    Resize {
        /// Original occurrence.
        key: String,
        /// Unchanged start.
        start: TimeSlot,
        /// New end.
        end: TimeSlot,
    },
}
impl ScheduleIntent {
    /// Proposed half-open civil interval.
    pub fn interval(&self) -> (TimeSlot, TimeSlot) {
        match *self {
            Self::Create { start, end }
            | Self::Move { start, end, .. }
            | Self::Resize { start, end, .. } => (start, end),
        }
    }
}
impl TimeSlot {
    fn number(self) -> i64 {
        days_from_civil(self.date.year, self.date.month, self.date.day) * 1440
            + i64::from(self.minute)
    }
    pub(super) fn offset(self, by: i64) -> Option<Self> {
        let n = self.number() + by;
        let (y, m, d) = civil_from_days(n.div_euclid(1440));
        Some(Self::new(
            SimpleDate::new(y, m, d)?,
            n.rem_euclid(1440) as u16,
        ))
    }
}
struct Grab {
    key: String,
    original: TimeSlot,
    duration: i64,
    resize: bool,
}

/// Stateful selection, move and resize previews. The end of a day is the next midnight.
pub struct TimeGesture {
    step: u16,
    anchor: Option<TimeSlot>,
    grab: Option<Grab>,
    preview: Option<ScheduleIntent>,
}
impl TimeGesture {
    /// Snap in minutes, clamped to the range from one minute to one day.
    #[must_use]
    pub fn new(step: u16) -> Self {
        Self {
            step: step.clamp(1, 1440),
            anchor: None,
            grab: None,
            preview: None,
        }
    }
    fn snap(&self, slot: TimeSlot) -> TimeSlot {
        TimeSlot::new(slot.date, slot.minute.min(1439) / self.step * self.step)
    }
    /// Start a selection at a blank slot.
    pub fn begin(&mut self, slot: TimeSlot) {
        self.cancel();
        self.anchor = Some(self.snap(slot));
        self.update(slot)
    }
    /// Start dragging a timed event. Set `resize` for its trailing edge.
    /// Cancel when host permissions or the occurrence change during a drag.
    pub fn grab(&mut self, row: &DaySegment, at: TimeSlot, resize: bool) -> bool {
        self.grab_range(row, row, at, resize)
    }
    pub(super) fn grab_range(
        &mut self,
        row: &DaySegment,
        last: &DaySegment,
        at: TimeSlot,
        resize: bool,
    ) -> bool {
        self.cancel();
        if !row.editable() {
            return false;
        }
        self.anchor = Some(self.snap(at));
        self.grab = Some(Grab {
            key: row.key().into(),
            original: TimeSlot::new(row.date(), row.start()),
            duration: TimeSlot::new(last.date(), 0).number() + i64::from(last.end())
                - TimeSlot::new(row.date(), row.start()).number(),
            resize,
        });
        self.update(at);
        true
    }
    /// Follow a civil time, including the last slot in either drag direction.
    pub fn update(&mut self, slot: TimeSlot) {
        self.preview = self.proposal(slot)
    }
    fn proposal(&self, slot: TimeSlot) -> Option<ScheduleIntent> {
        let anchor = self.anchor?;
        let current = self.snap(slot);
        if let Some(grab) = &self.grab {
            let key = grab.key.clone();
            let start = grab.original;
            if grab.resize {
                let nearest = (u32::from(slot.minute) + u32::from(self.step) / 2)
                    / u32::from(self.step)
                    * u32::from(self.step);
                let end = TimeSlot::new(slot.date, 0).offset(i64::from(nearest.min(1440)))?;
                return (end > start).then_some(ScheduleIntent::Resize { key, start, end });
            }
            // Keep the grab offset in slots, even for an unsnapped original.
            let start = self
                .snap(start)
                .offset(current.number() - anchor.number())?;
            let end = start.offset(grab.duration)?;
            return Some(ScheduleIntent::Move { key, start, end });
        }
        let start = current.min(anchor);
        let last = current.max(anchor);
        let end = last.offset(i64::from(self.step.min(1440 - last.minute)))?;
        Some(ScheduleIntent::Create { start, end })
    }
    /// Read the tentative change, without saving it.
    pub fn preview(&self) -> Option<&ScheduleIntent> {
        self.preview.as_ref()
    }
    /// Complete this drag once, transferring the proposal to the caller.
    pub fn finish(&mut self) -> Option<ScheduleIntent> {
        self.anchor = None;
        self.grab = None;
        self.preview.take()
    }
    /// Discard a gesture on Escape, blur, permission loss or capture cancellation.
    pub fn cancel(&mut self) {
        self.finish();
    }
}
