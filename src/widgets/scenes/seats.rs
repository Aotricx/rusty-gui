use super::*;
use crate::input::CursorIcon;
use crate::layout::ClipPolicy;
use crate::widgets::draw_icon;
use std::collections::{HashMap, HashSet};

/// Where a seat stands: its row from the front and its column from the left.
struct Seat {
    label: String,
    row: usize,
    col: usize,
}

struct Row {
    /// The letter or number every label in the row begins with, or nothing.
    name: String,
    /// A row without seats is a narrow cross-aisle.
    empty: bool,
}

/// Measures of the seating plan at one width.
struct Plan {
    seat: f32,
    /// Left edge of every column, from the left edge of the first.
    xs: Vec<f32>,
    content: f32,
    /// Room for the row names, which stay while a wide plan moves.
    rail: f32,
    overflow: bool,
}

/// Seat selection for a coach, cinema, hall or plane.
/// Availability comes from the app. Changes are requests, never reservations.
///
/// A plan wider than the widget moves sideways inside it: by finger, by mouse
/// drag, by horizontal or Shift scroll, and by itself to follow the keyboard.
pub struct SeatPicker {
    id: WidgetId,
    name: String,
    seats: Vec<Seat>,
    rows: Vec<Row>,
    /// Per column: no row has a seat there.
    aisle: Vec<bool>,
    /// Two seats, an aisle and two seats.
    coach: bool,
    windows: bool,
    front: String,
    taken: HashSet<String>,
    details: HashMap<String, String>,
    pair: Button,
    pair_focus: bool,
    party: usize,
    selected: Vec<String>,
    changed: bool,
    cursor: Option<usize>,
    hover: Option<usize>,
    pressed: Option<usize>,
    bounds: Rect,
    map: Rect,
    view: Rect,
    cells: Vec<Rect>,
    /// Where the person left a wide plan. Until then it is centred.
    scroll: Option<f32>,
    offset: f32,
    max_offset: f32,
    /// The next layout brings the current seat into view.
    reveal: bool,
    /// A mouse press on a wide plan: where, the offset then, and if it moved.
    drag: Option<(Point, f32, bool)>,
}

/// The leading letters or digits of a label such as `A12` or `12F`.
fn head(label: &str) -> &str {
    let digits = label.starts_with(|c: char| c.is_ascii_digit());
    let end = label
        .find(|c: char| c.is_ascii_digit() != digits)
        .unwrap_or(label.len());
    &label[..end]
}

fn row_name(row: &[String]) -> String {
    let mut labels = row.iter().filter(|s| !s.is_empty());
    let Some(first) = labels.next() else {
        return String::new();
    };
    let shared = head(first);
    let fits = |l: &String| head(l) == shared && shared.len() < l.len();
    if fits(first) && labels.all(fits) {
        shared
            .trim_end_matches(|c: char| !c.is_alphanumeric())
            .into()
    } else {
        String::new()
    }
}

impl SeatPicker {
    /// Give the rows from front to back, each with its places from left to right.
    /// Labels are unique. An empty string is a gap; a column that is empty in
    /// every row is an aisle, and so is a row without seats.
    ///
    /// Rows of exactly four places are a coach: two and two with an aisle
    /// between them and windows at both sides.
    pub fn new(
        name: impl Into<String>,
        rows: impl IntoIterator<Item = impl IntoIterator<Item = impl Into<String>>>,
    ) -> Self {
        let mut grid: Vec<Vec<String>> = rows
            .into_iter()
            .map(|row| row.into_iter().map(Into::into).collect())
            .collect();
        let coach = !grid.is_empty() && grid.iter().all(|row| row.len() == 4);
        if coach {
            for row in &mut grid {
                row.insert(2, String::new());
            }
        }
        let mut seen = HashSet::new();
        for label in grid.iter_mut().flatten() {
            if !seen.insert(label.clone()) {
                label.clear();
            }
        }
        let width = grid.iter().map(Vec::len).max().unwrap_or(0);
        let used: Vec<bool> = (0..width)
            .map(|c| {
                grid.iter()
                    .any(|row| row.get(c).is_some_and(|s| !s.is_empty()))
            })
            .collect();
        // A coach keeps its shape; elsewhere empty edges are only padding.
        let (first, last) = if coach {
            (0, width)
        } else {
            (
                used.iter().position(|&u| u).unwrap_or(0),
                used.iter().rposition(|&u| u).map_or(0, |i| i + 1),
            )
        };
        let aisle = (first..last)
            .map(|c| if coach { c == 2 } else { !used[c] })
            .collect();
        let names = grid
            .iter()
            .map(|row| Row {
                name: row_name(row),
                empty: row.iter().all(String::is_empty),
            })
            .collect();
        let seats: Vec<Seat> = grid
            .into_iter()
            .enumerate()
            .flat_map(|(row, places)| {
                places
                    .into_iter()
                    .enumerate()
                    .filter(|(_, label)| !label.is_empty())
                    .map(move |(col, label)| Seat {
                        label,
                        row,
                        col: col - first,
                    })
            })
            .collect();
        let mut picker = Self {
            id: WidgetId::next(),
            name: name.into(),
            seats,
            rows: names,
            aisle,
            coach,
            windows: coach,
            front: String::new(),
            taken: HashSet::new(),
            details: HashMap::new(),
            pair: Button::new("Best 2 together").with_round(true),
            pair_focus: false,
            party: 1,
            selected: Vec::new(),
            changed: false,
            cursor: None,
            hover: None,
            pressed: None,
            bounds: Rect::ZERO,
            map: Rect::ZERO,
            view: Rect::ZERO,
            cells: Vec::new(),
            scroll: None,
            offset: 0.,
            max_offset: 0.,
            reveal: false,
            drag: None,
        };
        picker.cursor = picker.first_choice();
        picker
    }
    /// Names what the first row faces, such as `Screen`, `Stage` or `Front`.
    #[must_use]
    pub fn with_front(mut self, label: impl Into<String>) -> Self {
        self.front = label.into();
        self
    }
    /// Says that the outermost places are by a window, as in a plane or train.
    #[must_use]
    pub fn with_windows(mut self) -> Self {
        self.windows = true;
        self
    }
    /// Reads rows of four as four seats side by side, not as a coach.
    #[must_use]
    pub fn without_aisle(mut self) -> Self {
        if std::mem::take(&mut self.coach) {
            self.windows = false;
            self.aisle.remove(2);
            for seat in &mut self.seats {
                seat.col -= usize::from(seat.col > 2);
            }
        }
        self
    }
    /// Supplies an optional short fare or class per label. Long text is
    /// shortened on the cushion but read in full by assistive technology.
    #[must_use]
    pub fn with_details(
        mut self,
        details: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>,
    ) -> Self {
        self.details = details
            .into_iter()
            .map(|(k, v)| (k.into(), v.into()))
            .filter(|(_, v)| !v.is_empty())
            .collect();
        self
    }
    /// Number of passengers, at least one. A lone passenger can switch in one press.
    #[must_use]
    pub fn with_party_size(mut self, count: usize) -> Self {
        self.party = count.max(1);
        self.selected.truncate(self.party);
        self
    }
    /// Replaces the unavailable labels. If someone took a chosen seat the app receives
    /// the remaining choices through [Self::take_changed].
    pub fn set_taken(&mut self, labels: impl IntoIterator<Item = impl Into<String>>) {
        self.taken = labels.into_iter().map(Into::into).collect();
        let old = self.selected.len();
        self.selected.retain(|s| !self.taken.contains(s));
        self.changed |= old != self.selected.len();
        self.pressed = None;
        self.hover = None;
        if !self.cursor.is_some_and(|i| self.free(i)) {
            self.cursor = self.first_choice();
        }
    }
    /// Restores valid, available seat labels in order, without reporting a change.
    pub fn select(&mut self, labels: impl IntoIterator<Item = impl AsRef<str>>) {
        self.selected.clear();
        for label in labels {
            if self.selected.len() == self.party {
                break;
            }
            if let Some(i) = self.seats.iter().position(|s| s.label == label.as_ref()) {
                if self.free(i) && !self.selected.contains(&self.seats[i].label) {
                    self.selected.push(self.seats[i].label.clone());
                    self.cursor = Some(i);
                    self.reveal = true;
                }
            }
        }
        self.changed = false;
    }
    /// Seat labels in passenger order.
    pub fn selected(&self) -> &[String] {
        &self.selected
    }
    /// Latest selection after a toggle or loss of a seat, once.
    pub fn take_changed(&mut self) -> Option<Vec<String>> {
        std::mem::take(&mut self.changed).then(|| self.selected.clone())
    }
    fn free(&self, i: usize) -> bool {
        self.seats
            .get(i)
            .is_some_and(|s| !self.taken.contains(&s.label))
    }
    /// The first free seat of a coach; in a hall the free seat nearest the middle.
    fn first_choice(&self) -> Option<usize> {
        let mut free = (0..self.seats.len()).filter(|&i| self.free(i));
        if self.coach {
            return free.next();
        }
        free.min_by(|&a, &b| {
            let far = |i: usize| self.off_middle(self.seats[i].row, self.seats[i].col as f32);
            far(a).total_cmp(&far(b))
        })
    }
    fn off_middle(&self, row: usize, col: f32) -> f32 {
        let half = |n: usize| n.saturating_sub(1) as f32 * 0.5;
        (row as f32 - half(self.rows.len())).abs() + (col - half(self.aisle.len())).abs()
    }
    /// The free seat directly beside `i`; no aisle or gap between them.
    fn beside(&self, i: usize, right: bool) -> Option<usize> {
        let j = if right { i + 1 } else { i.checked_sub(1)? };
        let (a, b) = (self.seats.get(i)?, self.seats.get(j)?);
        let touching = a.row == b.row && a.col.abs_diff(b.col) == 1;
        (touching && self.free(j)).then_some(j)
    }
    fn toggle(&mut self, i: usize) {
        let name = &self.seats[i].label;
        if let Some(old) = self.selected.iter().position(|s| s == name) {
            self.selected.remove(old);
        } else {
            if self.party == 1 {
                self.selected.clear();
            }
            if self.selected.len() == self.party {
                return;
            }
            self.selected.push(name.clone());
        }
        self.changed = true;
    }
    // A pair never spans an aisle or gap. Prefer keeping a passenger in place,
    // then coach order, or in a hall the middle. Never infer a price from text.
    fn best_pair(&self) -> Option<[usize; 2]> {
        for (passenger, label) in self.selected.iter().enumerate() {
            let i = self.seats.iter().position(|s| &s.label == label)?;
            let inward = (self.seats[i].col as f32) < (self.aisle.len() as f32 - 1.) * 0.5;
            if let Some(n) = self.beside(i, inward).or_else(|| self.beside(i, !inward)) {
                return Some(if passenger == 0 { [i, n] } else { [n, i] });
            }
        }
        let mut pairs = (0..self.seats.len())
            .filter(|&i| self.free(i))
            .filter_map(|i| Some([i, self.beside(i, true)?]));
        if self.coach {
            return pairs.next();
        }
        pairs.min_by(|a, b| {
            let far = |p: &[usize; 2]| {
                self.off_middle(self.seats[p[0]].row, self.seats[p[0]].col as f32 + 0.5)
            };
            far(a).total_cmp(&far(b))
        })
    }
    /// The free seat above or below `i`: nearest row first, then nearest column.
    fn vertical(&self, i: usize, down: bool) -> Option<usize> {
        let from = &self.seats[i];
        (0..self.seats.len())
            .filter(|&j| {
                let row = self.seats[j].row;
                self.free(j) && if down { row > from.row } else { row < from.row }
            })
            .min_by_key(|&j| {
                let to = &self.seats[j];
                (to.row.abs_diff(from.row), to.col.abs_diff(from.col))
            })
    }
    fn pair_context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: (self.pair_focus && ctx.is_focused(self.id)).then_some(self.pair.id()),
            ..*ctx
        }
    }
    fn pair_response(&mut self, response: EventResponse) -> EventResponse {
        if response.request_focus {
            self.pair_focus = true;
            self.pressed = None;
        }
        if self.pair.was_clicked() {
            if let Some(pair) = self.best_pair() {
                let labels = pair.map(|i| self.seats[i].label.clone());
                if self.selected != labels {
                    self.selected = Vec::from(labels);
                    self.cursor = Some(pair[0]);
                    self.reveal = true;
                    self.changed = true;
                }
            }
        }
        response
    }
    fn caption(&self) -> String {
        let count = self.selected.len();
        if self.cursor.is_none() {
            return "No seats available".into();
        }
        if count == 0 {
            return if self.party == 1 {
                "Choose a seat".into()
            } else {
                format!("Choose {} seats", self.party)
            };
        }
        format!("{count} of {}  ·  {}", self.party, self.selected.join(", "))
    }
    fn hit(&self, p: Point) -> Option<usize> {
        if !self.view.contains_half_open(p) {
            return None;
        }
        self.cells
            .iter()
            .position(|r| r.contains_half_open(p))
            .filter(|&i| self.free(i))
    }
    /// Moves a wide plan. False at its ends, so that the gesture goes on to the page.
    fn pan(&mut self, to: f32) -> bool {
        let to = to.clamp(0., self.max_offset);
        let by = to - self.offset;
        if by.abs() < 0.01 {
            return false;
        }
        for cell in &mut self.cells {
            cell.x -= by;
        }
        self.offset = to;
        self.scroll = Some(to);
        true
    }
    fn step(&self, t: &Theme) -> f32 {
        t.control_heights.touch
            + t.spacing.touch_gap
            + if self.details.is_empty() {
                0.
            } else {
                t.type_scale.label + t.spacing.s1
            }
    }
    fn header(t: &Theme) -> f32 {
        t.type_scale.heading + t.type_scale.copy + t.spacing.s8 + t.spacing.s2
    }
    fn front_height(&self, t: &Theme) -> f32 {
        if self.front.is_empty() {
            0.
        } else {
            t.type_scale.label + t.spacing.s5
        }
    }
    /// Top of each row below the front, and the height of them all.
    fn row_tops(&self, t: &Theme) -> (Vec<f32>, f32) {
        let mut y = 0.;
        let tops = self
            .rows
            .iter()
            .map(|row| {
                let top = y;
                y += if row.empty {
                    t.spacing.s6
                } else {
                    self.step(t)
                };
                top
            })
            .collect();
        (tops, y)
    }
    fn rail(&self, t: &Theme) -> f32 {
        if !self.coach && self.rows.iter().any(|row| !row.name.is_empty()) {
            t.spacing.s8
        } else {
            0.
        }
    }
    /// Columns, gaps between seats that touch, and aisles.
    fn counts(&self) -> (f32, f32, f32) {
        let seats = self.aisle.iter().filter(|aisle| !**aisle).count();
        let pairs = self.aisle.windows(2).filter(|w| !w[0] && !w[1]).count();
        (
            seats as f32,
            pairs as f32,
            (self.aisle.len() - seats) as f32,
        )
    }
    fn widest_seat(&self, t: &Theme) -> f32 {
        let c = t.control_heights.touch;
        if self.coach {
            (t.spacing.s8 * 2.).max(c)
        } else {
            c + t.spacing.s1
        }
    }
    fn plan(&self, width: f32, t: &Theme) -> Plan {
        let s = t.spacing;
        let gap = s.touch_gap;
        let rail = self.rail(t);
        let room = width - s.s3 * 4. - rail;
        let (seats, pairs, aisles) = self.counts();
        let seat = ((room - pairs * gap - aisles * s.s8) / seats.max(1.))
            .max(t.control_heights.touch)
            .min(self.widest_seat(t));
        let widest = if self.coach { s.s8 * 2. } else { s.s8 };
        let aisle = ((room - seats * seat - pairs * gap) / aisles.max(1.)).clamp(s.s6, widest);
        let mut x = 0.;
        let xs = self
            .aisle
            .iter()
            .map(|&empty| {
                let left = x;
                // An aisle takes the place of the gap before it.
                x += if empty { aisle - gap } else { seat + gap };
                left
            })
            .collect();
        let content = (x - gap).max(0.);
        Plan {
            seat,
            xs,
            content,
            rail,
            overflow: content > room + 0.5,
        }
    }
    fn seat_name(&self, i: usize) -> String {
        let seat = &self.seats[i];
        let by_aisle = |col: Option<usize>| col.and_then(|c| self.aisle.get(c)) == Some(&true);
        let place = if self.windows && (seat.col == 0 || seat.col + 1 == self.aisle.len()) {
            ", window"
        } else if by_aisle(seat.col.checked_sub(1)) || by_aisle(Some(seat.col + 1)) {
            ", aisle"
        } else {
            ""
        };
        format!(
            "{}{place}{}{}",
            display_text(&seat.label),
            self.details
                .get(&seat.label)
                .map(|d| format!(", {}", display_text(d)))
                .unwrap_or_default(),
            if self.free(i) { "" } else { ", taken" }
        )
    }
    /// What the first row faces, drawn as a bar that stays while the plan moves.
    fn paint_front(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.front.is_empty() {
            return;
        }
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let mid = self.view.center().x;
        let width = (self.view.width * 0.6).min(s.s8 * 10.);
        let bar = Rect::new(mid - width * 0.5, self.map.y + s.s3, width, s.s1);
        c.fill_rounded_rect(bar, CornerRadii::all(t.radii.pill), p.border_strong);
        let size = t.type_scale.label;
        line_label(
            c,
            Rect::new(bar.x, bar.bottom() + s.s0_5, width, size + s.s2),
            &self.front,
            size,
            FontWeight::Medium,
            p.muted,
            true,
        );
    }
    fn paint_seat(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, i: usize, cell: Rect) {
        let t = ctx.theme;
        let (s, a, p) = (t.spacing, t.type_scale, &t.palette);
        let label = &self.seats[i].label;
        let selected = self.selected.contains(label);
        let free = self.free(i);
        let edge = if selected {
            p.accent_ink
        } else if free {
            p.muted
        } else {
            p.border
        };
        let fill = if self.pressed == Some(i) {
            p.press
        } else if selected {
            p.accent
        } else if self.hover == Some(i) {
            p.hover
        } else if free {
            p.surface
        } else {
            p.border_subtle
        };
        let shape = CornerRadii::all(t.radii.md);
        let base = cell.inset(Insets::symmetric(s.s1, s.s0_5));
        // Armrests and the back edge distinguish each seat from a key.
        for x in [base.x - s.s1, base.right()] {
            let arm = Rect::new(x, base.y + s.s3, s.s1, base.height - s.s4);
            c.fill_rounded_rect(arm, CornerRadii::all(t.radii.pill), edge.mix(fill, 0.36));
        }
        c.fill_rounded_rect(base, shape, edge);
        let cushion = Rect::new(base.x, base.y, base.width, base.height - s.s1);
        c.fill_rounded_rect(cushion, shape, fill);
        c.stroke_rounded_rect(cushion, shape, t.border_width(), edge);
        if free {
            let ink = if selected && self.pressed != Some(i) {
                p.accent_text
            } else {
                p.text
            };
            let mut place = cushion;
            if let Some(detail) = self.details.get(label) {
                place.height *= 0.5;
                let mut lower = place;
                lower.y += place.height - s.s0_5;
                place.y += s.s0_5;
                line_label(c, lower, detail, a.label, FontWeight::Regular, ink, true);
            }
            line_label(c, place, label, a.copy, FontWeight::SemiBold, ink, true);
            if selected {
                let mid = base.center();
                c.draw_line(
                    Point::new(mid.x - s.s2, base.bottom() - s.s1),
                    Point::new(mid.x + s.s2, base.bottom() - s.s1),
                    t.focus_width,
                    ink,
                );
            }
        } else {
            draw_icon(
                c,
                Rect::new(
                    cushion.center().x - s.s2,
                    cushion.center().y - s.s2,
                    s.s4,
                    s.s4,
                ),
                IconName::Close,
                t.focus_width,
                p.muted,
            );
        }
        if !self.pair_focus && self.cursor == Some(i) && ctx.is_focus_visible(self.id) {
            c.draw_focus_ring(base, shape, t.focus_width, t.focus_offset, p.focus);
        }
    }
}
impl Widget for SeatPicker {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let s = t.spacing;
        let (seats, pairs, aisles) = self.counts();
        let natural = seats * self.widest_seat(t)
            + pairs * s.touch_gap
            + aisles * s.s8
            + self.rail(t)
            + s.s3 * 4.;
        let width = c.constrain(Size::new(natural.max(s.s8 * 14.), 0.)).width;
        c.constrain(Size::new(
            width,
            Self::header(t)
                + self.front_height(t)
                + self.row_tops(t).1
                + if self.plan(width, t).overflow {
                    s.s3
                } else {
                    0.
                }
                + s.s8
                + s.s4
                + if self.party == 2 && !self.seats.is_empty() {
                    ctx.control_height() + s.s2
                } else {
                    0.
                },
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let s = t.spacing;
        let label = format!("{}, {}", self.name, self.caption());
        let mut node = LayoutNode::new(self.id, &label, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(display_text(&label).as_ref())
                    .live(LivePoliteness::Polite),
            )
            .with_contrast(t.palette.muted, t.palette.surface, false)
            .with_contrast(t.palette.text, t.palette.surface, false)
            .with_contrast(t.palette.accent_text, t.palette.accent, false);
        self.cells.clear();
        self.map = Rect::ZERO;
        self.view = Rect::ZERO;
        if self.seats.is_empty() {
            return node;
        }
        let plan = self.plan(r.width, t);
        let (tops, height) = self.row_tops(t);
        let top = r.y + Self::header(t);
        let first_row = top + self.front_height(t);
        let width = if plan.overflow {
            r.width - s.s3 * 2.
        } else {
            plan.rail + plan.content + s.s3 * 2.
        };
        let bar = if plan.overflow { s.s3 } else { 0. };
        self.map = Rect::new(
            r.center().x - width * 0.5,
            top - s.s2,
            width,
            self.front_height(t) + height + s.s2 + bar,
        );
        // A moving plan is cut inside the rounded corners of the map.
        let cut = if plan.overflow { s.s1 } else { 0. };
        self.view = Rect::new(
            self.map.x + plan.rail.max(cut),
            self.map.y,
            self.map.width - plan.rail.max(cut) - cut,
            self.map.height,
        );
        let room = plan.content + s.s3 * 2.;
        self.max_offset = if plan.overflow {
            (room - self.view.width).max(0.)
        } else {
            0.
        };
        let mut offset = self.scroll.unwrap_or(self.max_offset * 0.5);
        if std::mem::take(&mut self.reveal) && plan.overflow {
            if let Some(seat) = self.cursor.and_then(|i| self.seats.get(i)) {
                let left = plan.xs[seat.col];
                let shown = offset
                    .min(left)
                    .max(left + plan.seat + s.s3 * 2. - self.view.width);
                if shown != offset {
                    offset = shown;
                    self.scroll = Some(shown);
                }
            }
        }
        self.offset = offset.clamp(0., self.max_offset);
        let origin = if plan.overflow {
            self.view.x + s.s3 - self.offset
        } else {
            self.map.x + plan.rail + s.s3
        };
        let mut map = LayoutNode::new(
            self.id.derived(u32::MAX),
            "Seat map",
            WidgetRole::Surface,
            self.view,
        )
        .with_clip_policy(ClipPolicy::ScrollViewport)
        .with_semantics(Semantics::new(AccessRole::Group).named("Seat map"));
        for (i, seat) in self.seats.iter().enumerate() {
            let cell = Rect::new(
                origin + plan.xs[seat.col],
                first_row + tops[seat.row],
                plan.seat,
                self.step(t) - s.touch_gap,
            );
            self.cells.push(cell);
            let name = self.seat_name(i);
            map.children.push(
                LayoutNode::new(self.id.derived(i as u32), &name, WidgetRole::Control, cell)
                    .with_interactive(self.free(i))
                    .with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(&name)
                            .pressed(self.selected.contains(&seat.label))
                            .disabled(!self.free(i)),
                    ),
            );
        }
        node.children.push(map);
        if self.party == 2 {
            self.pair.set_disabled(self.best_pair().is_none());
            self.pair_focus &= !self.pair.is_disabled();
            let size = self.pair.measure(Constraints::loose(r.size()), ctx);
            let area = Rect::new(
                r.center().x - size.width * 0.5,
                self.map.bottom() + s.s8 + s.s2,
                size.width,
                size.height,
            );
            node.children
                .push(self.pair.layout(area, &self.pair_context(ctx)));
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a, p) = (t.spacing, t.type_scale, &t.palette);
        let r = self.bounds;
        let corners = CornerRadii::all(t.radii.xxl);
        c.fill_rounded_rect(r, corners, p.surface);
        c.stroke_rounded_rect(r, corners, t.border_width(), p.border);
        let title = Rect::new(
            r.x + s.s4,
            r.y + s.s3,
            r.width - 2. * s.s4,
            a.heading + s.s1,
        );
        line_label(
            c,
            title,
            &self.name,
            a.heading,
            FontWeight::SemiBold,
            p.text,
            true,
        );
        line_label(
            c,
            Rect::new(title.x, title.bottom(), title.width, a.copy + s.s2),
            &self.caption(),
            a.copy,
            FontWeight::Regular,
            p.muted,
            true,
        );
        if self.cells.is_empty() {
            return;
        }
        let map = self.map;
        c.fill_rounded_rect(map, corners.inner(s.s3), p.surface_sunken);
        self.paint_front(c, ctx);
        let (tops, _) = self.row_tops(t);
        let first_row = r.y + Self::header(t) + self.front_height(t);
        let row_height = self.step(t) - s.touch_gap;
        let rail = self.rail(t);
        if rail > 0. {
            for (row, top) in self.rows.iter().zip(&tops) {
                line_label(
                    c,
                    Rect::new(map.x + s.s1, first_row + top, rail - s.s1, row_height),
                    &row.name,
                    a.label,
                    FontWeight::SemiBold,
                    p.muted,
                    true,
                );
            }
        }
        c.push_clip(self.view);
        if self.windows {
            let blue = p.surface.mix(data_color(t, 0), 0.58);
            let plan = self.plan(r.width, t);
            let origin = self.cells[0].x - plan.xs[self.seats[0].col];
            let edges = [
                origin - s.s3 + s.s0_5,
                origin + plan.content + s.s3 - s.s1_5,
            ];
            for (row, top) in self.rows.iter().zip(&tops) {
                for x in edges.into_iter().filter(|_| !row.empty) {
                    c.fill_rounded_rect(
                        Rect::new(x, first_row + top + s.s2, s.s1, row_height - s.s4),
                        CornerRadii::all(t.radii.pill),
                        blue,
                    );
                }
            }
        }
        for (i, &cell) in self.cells.iter().enumerate() {
            if cell.intersection(&self.view).is_some() {
                self.paint_seat(c, ctx, i, cell);
            }
        }
        c.pop_clip();
        // A thin bar says that there is more to either side.
        if self.max_offset > 0. {
            let track = Rect::new(
                self.view.x + s.s3,
                map.bottom() - s.s2,
                self.view.width - s.s6,
                s.s1,
            );
            let pill = CornerRadii::all(t.radii.pill);
            c.fill_rounded_rect(track, pill, p.border_subtle);
            let width = track.width * self.view.width / (self.view.width + self.max_offset);
            let x = track.x + (track.width - width) * self.offset / self.max_offset;
            c.fill_rounded_rect(Rect::new(x, track.y, width, track.height), pill, p.muted);
        }
        let y = map.bottom() + s.s2;
        let legend = [
            ("Open", p.muted),
            ("Yours", p.accent_ink),
            ("Taken", p.border_strong),
        ];
        let stride = ((r.width - s.s8) / 3.).min(s.s8 * 3.);
        for (i, (word, ink)) in legend.iter().enumerate() {
            let mid = Point::new(r.center().x + (i as f32 - 1.) * stride, y + s.s3);
            let width = crate::font::measure_text(word, a.label, FontWeight::Medium)
                .width
                .ceil()
                + s.s1;
            let x = mid.x - (width + s.s4 + s.s1) * 0.5;
            let key = Rect::new(x, mid.y - s.s1_5, s.s3, s.s3);
            if i == 2 {
                draw_icon(c, key, IconName::Close, t.focus_width, p.muted);
            } else if i == 1 {
                c.fill_rounded_rect(key, CornerRadii::all(t.radii.xs), *ink);
            } else {
                c.stroke_rounded_rect(key, CornerRadii::all(t.radii.xs), t.border_width(), *ink);
            }
            line_label(
                c,
                Rect::new(key.right() + s.s1_5, y, width, s.s6),
                word,
                a.label,
                FontWeight::Medium,
                p.muted,
                false,
            );
        }
        if self.party == 2 {
            self.pair.paint(c, &self.pair_context(ctx));
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } if self.view.contains_half_open(pos) => {
                // Up and down belong to the page unless Shift turns the wheel.
                let by = if delta_x.abs() > delta_y.abs() {
                    delta_x
                } else if modifiers.shift {
                    delta_y
                } else {
                    0.
                };
                if self.pan(self.offset + by) {
                    (self.pressed, self.hover, self.drag) = (None, None, None);
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::PointerMove(pos) => {
                if let Some((from, start, moved)) = self.drag {
                    let (x, y) = ((pos.x - from.x).abs(), (pos.y - from.y).abs());
                    if moved || (x > ctx.theme.spacing.s2 && x > y) {
                        self.drag = Some((from, start, true));
                        (self.pressed, self.hover) = (None, None);
                        self.pan(start + from.x - pos.x);
                        return EventResponse {
                            cursor: Some(CursorIcon::Grabbing),
                            ..EventResponse::HANDLED_REPAINT
                        };
                    }
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.max_offset > 0. && self.view.contains_half_open(pos) => {
                self.drag = Some((pos, self.offset, false));
                if self.hit(pos).is_none() {
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::PointerUp { .. } => {
                if let Some((_, _, true)) = self.drag.take() {
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            _ => {}
        }
        let Some(i) = self.cursor else {
            return EventResponse::IGNORED;
        };
        let focus = EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        };
        let pair = self.party == 2 && !self.pair.is_disabled();
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if ctx.focused.is_none()
                || (ctx.is_focused(self.id) && pair && self.pair_focus == modifiers.shift)
            {
                self.pair_focus = pair
                    && if ctx.focused.is_none() {
                        modifiers.shift
                    } else {
                        !modifiers.shift
                    };
                self.reveal = !self.pair_focus;
                return focus;
            }
            return EventResponse::IGNORED;
        }
        let extra = if pair {
            let result = self.pair.handle_event(e, &self.pair_context(ctx));
            if result.handled {
                return self.pair_response(result);
            }
            result
        } else {
            EventResponse::IGNORED
        };
        match *e {
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) && !self.pair_focus => {
                let n = self.seats.len();
                let target = match key {
                    Key::ArrowLeft => (0..i).rev().find(|&j| self.free(j)),
                    Key::ArrowRight => (i + 1..n).find(|&j| self.free(j)),
                    Key::ArrowUp => self.vertical(i, false),
                    Key::ArrowDown => self.vertical(i, true),
                    Key::Home => (0..n).find(|&j| self.free(j)),
                    Key::End => (0..n).rev().find(|&j| self.free(j)),
                    Key::Character(' ') | Key::Enter => {
                        self.toggle(i);
                        None
                    }
                    _ => return EventResponse::IGNORED,
                };
                if target.is_some() {
                    self.cursor = target;
                }
                self.reveal = true;
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = self.hit(pos);
                if self.pressed.is_none() {
                    return EventResponse::IGNORED;
                }
                self.pair_focus = false;
                self.cursor = self.pressed;
                return focus;
            }
            Event::PointerMove(pos) => {
                let old = self.hover;
                self.hover = self.hit(pos);
                let movable = self.max_offset > 0. && self.view.contains_half_open(pos);
                return EventResponse {
                    needs_repaint: old != self.hover,
                    cursor: self
                        .hover
                        .map(|_| CursorIcon::Pointer)
                        .or(movable.then_some(CursorIcon::Grab)),
                    ..EventResponse::IGNORED
                }
                .merge(extra);
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.pressed.is_some() => {
                if let Some(i) = self.pressed.take().filter(|&j| Some(j) == self.hit(pos)) {
                    self.toggle(i);
                }
            }
            Event::FocusLost => {
                self.hover = None;
                self.pressed = None;
                self.drag = None;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            _ => return extra,
        }
        EventResponse::HANDLED_REPAINT.merge(extra)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if id == self.pair.id() && self.party == 2 && !self.pair.is_disabled() {
            let result = self
                .pair
                .handle_accessibility_action(id, a, &self.pair_context(ctx));
            return self.pair_response(result);
        }
        if matches!(a, AccessAction::Press | AccessAction::Focus) {
            if let Some(i) =
                (0..self.seats.len()).find(|&i| self.id.derived(i as u32) == id && self.free(i))
            {
                self.pair_focus = false;
                self.cursor = Some(i);
                self.reveal = true;
                if *a == AccessAction::Press {
                    self.toggle(i);
                }
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        crate::widget::keyboard_action(self, id, a, ctx)
    }
}
