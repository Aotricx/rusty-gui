//! Test run summary with suites, durations, failure diffs and a status filter.
use super::kit::{RowList, StopLook, chevron, command, focus_ring, panel, row_focus};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size,
    Theme, UiContext, Widget, WidgetId, WidgetRole, font,
    text::{Direction, TextLayout, bidi},
    untrusted::display_text,
    widgets::{
        activity::{ActivityState, draw_status},
        label,
    },
};

/// Outcome of one test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestStatus {
    /// The test succeeded.
    Passed,
    /// The test failed.
    Failed,
    /// The test did not run.
    Skipped,
}
impl TestStatus {
    /// Lowercase status word.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }
}

/// Which statuses the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusFilter {
    /// Everything.
    #[default]
    All,
    /// Only passing tests.
    Passed,
    /// Only failing tests.
    Failed,
    /// Only skipped tests.
    Skipped,
}
impl StatusFilter {
    const ALL: [Self; 4] = [Self::All, Self::Passed, Self::Failed, Self::Skipped];
    fn matches(self, s: TestStatus) -> bool {
        match self {
            Self::All => true,
            Self::Passed => s == TestStatus::Passed,
            Self::Failed => s == TestStatus::Failed,
            Self::Skipped => s == TestStatus::Skipped,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Passed => "Passed",
            Self::Failed => "Failed",
            Self::Skipped => "Skipped",
        }
    }
}

/// Details of a failed assertion.
#[derive(Debug, Clone, Default)]
pub struct TestFailure {
    /// Failure message.
    pub message: String,
    /// Expected value for a diff.
    pub expected: Option<String>,
    /// Actual value for a diff.
    pub actual: Option<String>,
}
impl TestFailure {
    /// A failure with a message.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            ..Self::default()
        }
    }
    /// Adds the expected and actual values.
    #[must_use]
    pub fn with_diff(mut self, expected: impl Into<String>, actual: impl Into<String>) -> Self {
        self.expected = Some(expected.into());
        self.actual = Some(actual.into());
        self
    }
}

/// One test.
#[derive(Debug, Clone)]
pub struct TestCase {
    /// Test name.
    pub name: String,
    /// Outcome.
    pub status: TestStatus,
    /// Run time in milliseconds.
    pub duration_ms: f32,
    /// Failure details, normally only on failed tests.
    pub failure: Option<TestFailure>,
}
impl TestCase {
    /// A passing test.
    #[must_use]
    pub fn passed(name: impl Into<String>, duration_ms: f32) -> Self {
        Self {
            name: name.into(),
            status: TestStatus::Passed,
            duration_ms,
            failure: None,
        }
    }
    /// A skipped test.
    #[must_use]
    pub fn skipped(name: impl Into<String>) -> Self {
        Self {
            status: TestStatus::Skipped,
            ..Self::passed(name, 0.)
        }
    }
    /// A failing test.
    #[must_use]
    pub fn failed(name: impl Into<String>, duration_ms: f32, failure: TestFailure) -> Self {
        Self {
            status: TestStatus::Failed,
            failure: Some(failure),
            ..Self::passed(name, duration_ms)
        }
    }
}

/// A named group of tests.
#[derive(Debug, Clone)]
pub struct TestSuite {
    /// Suite name.
    pub name: String,
    /// Tests in run order.
    pub tests: Vec<TestCase>,
}
impl TestSuite {
    /// Creates a suite.
    #[must_use]
    pub fn new(name: impl Into<String>, tests: Vec<TestCase>) -> Self {
        Self {
            name: name.into(),
            tests,
        }
    }
}

/// Formats milliseconds as `12 ms` or `1.24 s`.
#[must_use]
pub fn format_duration(ms: f32) -> String {
    if ms >= 1000. {
        format!("{:.2} s", ms / 1000.)
    } else {
        format!("{ms:.0} ms")
    }
}

/// Node indices of the chips and summary count down from the top, clear of any row index.
const CHIP_NODE: u32 = u32::MAX;
const SUMMARY_NODE: u32 = u32::MAX - 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Detail {
    Message,
    Expected,
    Actual,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Suite(usize),
    Test(usize, usize),
    /// One wrapped line of a failure: its index in the line list and whether it starts the part.
    Detail(usize, usize, Detail, usize, bool),
}
impl Row {
    fn selectable(self) -> bool {
        !matches!(self, Self::Detail(..))
    }
}

/// Test run results.
#[derive(Debug)]
pub struct TestResults {
    id: WidgetId,
    suites: Vec<TestSuite>,
    open_suite: Vec<bool>,
    open_detail: Vec<Vec<bool>>,
    filter: StatusFilter,
    /// `0..4` addresses the filter chips; `4 + i` addresses row `i`.
    cursor: usize,
    hover: Option<usize>,
    pressed: Option<usize>,
    list: RowList,
    bounds: Rect,
    chips: [Rect; 4],
    opened: Option<(String, String)>,
    counts: (usize, usize, usize),
    duration: f32,
    suite_labels: Vec<String>,
    fonts: u64,
    // A parent can offer a different width during measure than during layout.
    measured: std::sync::Mutex<Option<(f32, u64, usize)>>,
    /// Visible rows and the text of their failure lines, rebuilt when either could change.
    shown: Vec<Row>,
    lines: Vec<String>,
    wrap: f32,
    detail_size: f32,
}
impl TestResults {
    /// Creates results; suites start expanded and failure details are shown.
    #[must_use]
    pub fn new(suites: Vec<TestSuite>) -> Self {
        let mut counts = (0, 0, 0);
        for t in suites.iter().flat_map(|s| &s.tests) {
            match t.status {
                TestStatus::Passed => counts.0 += 1,
                TestStatus::Failed => counts.1 += 1,
                TestStatus::Skipped => counts.2 += 1,
            }
        }
        let mut results = Self {
            id: WidgetId::next(),
            counts,
            duration: suites
                .iter()
                .flat_map(|s| &s.tests)
                .map(|t| t.duration_ms)
                .sum(),
            suite_labels: suites
                .iter()
                .map(|s| {
                    let time = format_duration(s.tests.iter().map(|t| t.duration_ms).sum());
                    let ok = s
                        .tests
                        .iter()
                        .filter(|t| t.status == TestStatus::Passed)
                        .count();
                    format!("{ok}/{}  {time}", s.tests.len())
                })
                .collect(),
            fonts: font::tracking_key(),
            measured: Default::default(),
            shown: Vec::new(),
            lines: Vec::new(),
            wrap: f32::MAX,
            detail_size: Theme::default_dark().type_scale.label,
            open_suite: vec![true; suites.len()],
            open_detail: suites
                .iter()
                .map(|s| s.tests.iter().map(|t| t.failure.is_some()).collect())
                .collect(),
            suites,
            filter: StatusFilter::All,
            cursor: 4,
            hover: None,
            pressed: None,
            list: RowList::default(),
            bounds: Rect::ZERO,
            chips: [Rect::ZERO; 4],
            opened: None,
        };
        results.refresh();
        results
    }
    /// Passed, failed and skipped totals.
    #[must_use]
    pub fn counts(&self) -> (usize, usize, usize) {
        self.counts
    }
    /// Total run time in milliseconds.
    #[must_use]
    pub fn total_duration_ms(&self) -> f32 {
        self.duration
    }
    /// One-line summary such as `12 passed, 2 failed, 1 skipped`.
    #[must_use]
    pub fn summary(&self) -> String {
        let (p, f, s) = self.counts();
        format!("{p} passed, {f} failed, {s} skipped")
    }
    /// Current status filter.
    #[must_use]
    pub fn filter(&self) -> StatusFilter {
        self.filter
    }
    /// Changes the status filter.
    pub fn set_filter(&mut self, filter: StatusFilter) {
        self.filter = filter;
        self.refresh();
        if self.cursor >= 4 {
            self.cursor = self.cursor.min(3 + self.shown.len().max(1));
        }
    }
    /// Number of visible rows (suites, tests and detail lines).
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.shown.len()
    }
    /// Whether the named suite is expanded.
    #[must_use]
    pub fn is_suite_open(&self, name: &str) -> bool {
        self.suites
            .iter()
            .position(|s| s.name == name)
            .is_some_and(|i| self.open_suite[i])
    }
    /// Label of the selected row.
    #[must_use]
    pub fn selected_label(&self) -> Option<String> {
        let i = self.cursor.checked_sub(4)?;
        self.shown.get(i).map(|r| self.row_text(*r))
    }
    /// Takes the `(suite, test)` pair of a test the user opened with Enter on a passing test.
    pub fn take_open_request(&mut self) -> Option<(String, String)> {
        self.opened.take()
    }
    /// Hit rectangle of a filter chip after layout.
    #[must_use]
    pub fn chip_bounds(&self, filter: StatusFilter) -> Rect {
        self.chips[StatusFilter::ALL
            .iter()
            .position(|f| *f == filter)
            .unwrap_or(0)]
    }
    fn refresh(&mut self) {
        self.measured = Default::default();
        self.fonts = font::tracking_key();
        (self.shown, self.lines) = self.rows_at(self.wrap);
    }
    /// The visible rows with failure text wrapped to `width`, so all of it can be read.
    fn rows_at(&self, width: f32) -> (Vec<Row>, Vec<String>) {
        let mut out = Vec::new();
        let mut lines = Vec::new();
        for (si, s) in self.suites.iter().enumerate() {
            let tests: Vec<usize> = (0..s.tests.len())
                .filter(|&ti| self.filter.matches(s.tests[ti].status))
                .collect();
            if tests.is_empty() {
                continue;
            }
            out.push(Row::Suite(si));
            if !self.open_suite[si] {
                continue;
            }
            for ti in tests {
                out.push(Row::Test(si, ti));
                let test = &s.tests[ti];
                if !self.open_detail[si][ti] {
                    continue;
                }
                let Some(f) = &test.failure else {
                    continue;
                };
                let parts = [
                    (
                        Detail::Message,
                        (!f.message.is_empty()).then(|| f.message.clone()),
                    ),
                    (
                        Detail::Expected,
                        f.expected.as_ref().map(|v| format!("Expected: {v}")),
                    ),
                    (
                        Detail::Actual,
                        f.actual.as_ref().map(|v| format!("Actual: {v}")),
                    ),
                ];
                for (kind, text) in parts {
                    let Some(text) = text else {
                        continue;
                    };
                    let layout = TextLayout::wrapped(
                        &display_text(&text),
                        self.detail_size,
                        FontWeight::Medium,
                        width,
                    );
                    for i in 0..layout.lines.len() {
                        out.push(Row::Detail(si, ti, kind, lines.len(), i == 0));
                        lines.push(layout.line_text(i).trim_end().to_owned());
                    }
                }
            }
        }
        (out, lines)
    }
    fn message(&self, suite: usize, test: usize) -> &str {
        let failure = self.suites[suite].tests[test].failure.as_ref();
        failure.map_or("", |f| &f.message)
    }
    fn row_text(&self, row: Row) -> String {
        match row {
            Row::Suite(si) => {
                let s = &self.suites[si];
                format!("{}, {} tests", s.name, s.tests.len())
            }
            Row::Test(si, ti) => {
                let t = &self.suites[si].tests[ti];
                format!(
                    "{}, {}, {}",
                    t.name,
                    t.status.label(),
                    format_duration(t.duration_ms)
                )
            }
            Row::Detail(_, _, _, line, _) => self.lines.get(line).cloned().unwrap_or_default(),
        }
    }
    /// Room for one line of failure text beside its indent and marker.
    fn detail_width(inner: f32, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        (inner - s.s8 - s.s6 - s.s4 - s.s3).max(1.)
    }
    fn header(&self, inner: Rect, ctx: &UiContext<'_>) -> (Vec<Rect>, f32) {
        let t = ctx.theme;
        let s = t.spacing;
        let gap = if ctx.compact { s.touch_gap } else { s.s2 };
        let top = s.s3 + s.s6 + s.s2 + s.s2 + s.s3;
        let available = (inner.width - 2. * s.s3).max(0.);
        let side = ctx.control_height();
        let mut widths = StatusFilter::ALL.map(|f| {
            let label =
                font::measure_text(&self.chip_text(f), t.type_scale.label, FontWeight::Medium);
            (label.width + s.s6 + s.s2).max(side)
        });
        // Keep the four status filters in balanced pairs when one line would overflow.
        if widths.iter().sum::<f32>() + gap * 3. > available {
            let half = ((available - gap) * 0.5).floor();
            widths.fill(if half >= side { half } else { available });
        }
        let (chips, group) = super::kit::flow(
            Point::new(inner.x + s.s3, inner.y + top),
            available,
            side,
            gap,
            widths,
        );
        (chips, top + group.height + s.s2)
    }
    fn toggle(&mut self, row: Row) {
        match row {
            Row::Suite(si) => self.open_suite[si] = !self.open_suite[si],
            Row::Test(si, ti) => {
                if self.suites[si].tests[ti].failure.is_some() {
                    self.open_detail[si][ti] = !self.open_detail[si][ti];
                } else {
                    self.opened = Some((
                        self.suites[si].name.clone(),
                        self.suites[si].tests[ti].name.clone(),
                    ));
                    return;
                }
            }
            Row::Detail(..) => return,
        }
        self.refresh();
    }
    fn set_open(&mut self, row: Row, open: bool) {
        match row {
            Row::Suite(si) => self.open_suite[si] = open,
            Row::Test(si, ti) if self.suites[si].tests[ti].failure.is_some() => {
                self.open_detail[si][ti] = open;
            }
            _ => {}
        }
        self.refresh();
    }
    fn is_open(&self, row: Row) -> Option<bool> {
        match row {
            Row::Suite(si) => Some(self.open_suite[si]),
            Row::Test(si, ti) if self.suites[si].tests[ti].failure.is_some() => {
                Some(self.open_detail[si][ti])
            }
            _ => None,
        }
    }
    fn activate(&mut self) {
        if self.cursor < 4 {
            self.set_filter(StatusFilter::ALL[self.cursor]);
            return;
        }
        if let Some(row) = self.shown.get(self.cursor - 4).copied() {
            self.toggle(row);
        }
        self.cursor = self.cursor.min(3 + self.shown.len().max(1));
    }
    fn step(&mut self, dir: isize) {
        let rows = &self.shown;
        let mut i = self.cursor as isize + dir;
        while i >= 4 && (i as usize - 4) < rows.len() && !rows[i as usize - 4].selectable() {
            i += dir;
        }
        let max = 3 + rows.len() as isize;
        if i >= 4 && i > max {
            return;
        }
        if i < 0 {
            return;
        }
        // Moving up from the first row lands on the active chip.
        if self.cursor >= 4 && i < 4 {
            i = StatusFilter::ALL
                .iter()
                .position(|f| *f == self.filter)
                .unwrap_or(0) as isize;
        }
        self.cursor = i as usize;
    }
    fn hit(&self, p: Point, ctx: &UiContext<'_>) -> Option<usize> {
        if let Some(k) = self.chips.iter().position(|r| r.contains_half_open(p)) {
            return Some(k);
        }
        let rows = &self.shown;
        let i = self.list.hit(p, rows.len(), ctx.control_height())?;
        rows[i].selectable().then_some(i + 4)
    }
    fn reveal(&mut self, ctx: &UiContext<'_>) {
        if self.cursor >= 4 {
            let n = self.shown.len();
            self.list.reveal(self.cursor - 4, n, ctx.control_height());
        }
    }
    fn row_fill(&self, cur: usize, t: &Theme) -> Color {
        let p = &t.palette;
        if self.pressed == Some(cur) && self.hover == Some(cur) {
            p.press
        } else if self.cursor == cur {
            p.selected
        } else if self.hover == Some(cur) {
            p.hover
        } else {
            p.surface
        }
    }
    fn chip_text(&self, f: StatusFilter) -> String {
        let (p, fl, s) = self.counts();
        let n = match f {
            StatusFilter::All => p + fl + s,
            StatusFilter::Passed => p,
            StatusFilter::Failed => fl,
            StatusFilter::Skipped => s,
        };
        format!("{} {n}", f.name())
    }
    fn skipped_glyph(c: &mut Canvas<'_>, center: Point, t: &Theme) {
        let r = t.spacing.s1_5;
        let ink = t.palette.muted;
        c.stroke_rounded_rect(
            Rect::new(center.x - r, center.y - r, r * 2., r * 2.),
            CornerRadii::all(r),
            t.focus_width,
            ink,
        );
        c.draw_line(
            Point::new(center.x - r * 0.5, center.y),
            Point::new(center.x + r * 0.5, center.y),
            t.focus_width,
            ink,
        );
    }
    fn draw_row(
        &self,
        c: &mut Canvas<'_>,
        i: usize,
        row: Row,
        radii: CornerRadii,
        ctx: &UiContext<'_>,
    ) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let r = self.list.row(i, ctx.control_height());
        let cur = i + 4;
        let fill = self.row_fill(cur, t);
        if row.selectable() && fill != p.surface {
            c.fill_rounded_rect(r, radii, fill);
        }
        if row.selectable() && self.cursor == cur && ctx.is_focus_visible(self.id) {
            row_focus(c, r, radii, t);
        }
        let size = t.type_scale.copy;
        let small = t.type_scale.label;
        match row {
            Row::Suite(si) => {
                let suite = &self.suites[si];
                chevron(
                    c,
                    Point::new(r.x + s.s4, r.center().y),
                    self.open_suite[si],
                    p.muted,
                    t,
                );
                let meta = &self.suite_labels[si];
                let mw = font::measure_text(meta, small, FontWeight::Medium).width;
                label(
                    c,
                    Rect::new(r.right() - s.s3 - mw, r.y, mw + 1., r.height),
                    meta,
                    small,
                    p.muted,
                    false,
                );
                label(
                    c,
                    Rect::new(
                        r.x + s.s8,
                        r.y,
                        (r.width - s.s8 - mw - s.s6).max(0.),
                        r.height,
                    ),
                    &suite.name,
                    size,
                    p.text,
                    false,
                );
            }
            Row::Test(si, ti) => {
                let test = &self.suites[si].tests[ti];
                let x = r.x + s.s8;
                let g = Point::new(x + s.s1_5, r.center().y);
                match test.status {
                    TestStatus::Passed => draw_status(c, g, ActivityState::Done, false, t),
                    TestStatus::Failed => draw_status(c, g, ActivityState::Failed, false, t),
                    TestStatus::Skipped => Self::skipped_glyph(c, g, t),
                }
                let time = format_duration(test.duration_ms);
                let tw = font::measure_text(&time, small, FontWeight::Medium).width;
                let mut right = r.right() - s.s3;
                label(
                    c,
                    Rect::new(right - tw, r.y, tw + 1., r.height),
                    &time,
                    small,
                    p.muted,
                    false,
                );
                right -= tw + s.s2;
                if test.failure.is_some() {
                    chevron(
                        c,
                        Point::new(right - s.s2, r.center().y),
                        self.open_detail[si][ti],
                        p.muted,
                        t,
                    );
                    right -= s.s6;
                }
                label(
                    c,
                    Rect::new(x + s.s6, r.y, (right - x - s.s6).max(0.), r.height),
                    &test.name,
                    size,
                    if test.status == TestStatus::Skipped {
                        p.muted
                    } else {
                        p.text
                    },
                    false,
                );
            }
            Row::Detail(si, ti, d, _, first) => {
                let x = r.x + s.s8 + s.s6;
                let text = self.row_text(row);
                // An error starts from its own side. The values have an English word before them.
                let side = match d {
                    Detail::Message => bidi::direction(self.message(si, ti)),
                    Detail::Expected | Detail::Actual => Direction::LeftToRight,
                };
                let (mark, ink) = match d {
                    Detail::Message => (None, p.muted),
                    Detail::Expected => (Some(false), p.success),
                    Detail::Actual => (Some(true), p.danger),
                };
                if let Some(minus) = mark.filter(|_| first) {
                    let m = Point::new(x + s.s1, r.center().y);
                    c.draw_line(
                        Point::new(m.x - s.s1, m.y),
                        Point::new(m.x + s.s1, m.y),
                        t.focus_width,
                        ink,
                    );
                    if !minus {
                        c.draw_line(
                            Point::new(m.x, m.y - s.s1),
                            Point::new(m.x, m.y + s.s1),
                            t.focus_width,
                            ink,
                        );
                    }
                }
                let off = if mark.is_some() { s.s4 } else { 0. };
                let row = Rect::new(x + off, r.y, (r.right() - x - off - s.s3).max(0.), r.height);
                let weight = FontWeight::Medium;
                crate::widgets::paragraph_line(c, row, &text, small, weight, p.text, side);
            }
        }
    }
}
impl Widget for TestResults {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let width = c.constrain(Size::new(s.s8 * 14., 0.)).width;
        let inner = Rect::new(0., 0., width - 2. * s.s1, 0.);
        let (_, header_h) = self.header(inner, ctx);
        let wrap = Self::detail_width(inner.width, ctx);
        let fonts = font::tracking_key();
        let count = if self.wrap == wrap && self.fonts == fonts {
            self.shown.len()
        } else {
            let mut measured = self.measured.lock().unwrap_or_else(|e| e.into_inner());
            match *measured {
                Some((w, f, n)) if (w, f) == (wrap, fonts) => n,
                _ => {
                    let n = self.rows_at(wrap).0.len();
                    *measured = Some((wrap, fonts, n));
                    n
                }
            }
        };
        let rows = RowList::height(
            count.max(1),
            ctx.control_height(),
            super::chat_kit::gap(ctx),
        );
        c.constrain(Size::new(width, header_h + rows + 2. * s.s1))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let ch = ctx.control_height();
        let inner = r.inset(Insets::all(s.s1));
        let (chips, header_h) = self.header(inner, ctx);
        self.chips.copy_from_slice(&chips);
        self.list.gap = super::chat_kit::gap(ctx);
        self.list.bounds = Rect::new(
            inner.x,
            inner.y + header_h,
            inner.width,
            (inner.height - header_h).max(0.),
        );
        let wrap = Self::detail_width(inner.width, ctx);
        if self.wrap != wrap
            || self.detail_size != t.type_scale.label
            || self.fonts != font::tracking_key()
        {
            self.wrap = wrap;
            self.detail_size = t.type_scale.label;
            self.refresh();
        }
        let rows = &self.shown;
        self.list.clamp(rows.len(), ch);
        self.cursor = self.cursor.min(3 + rows.len().max(1));
        let mut node = LayoutNode::new(self.id, "TestResults", WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::Tree)
                    .named("Test results")
                    .described(self.summary()),
            )
            .with_clip_policy(crate::ClipPolicy::ScrollViewport)
            .with_contrast(p.text, p.surface, false);
        node.children.push(
            LayoutNode::new(
                self.id.derived(SUMMARY_NODE),
                self.summary(),
                WidgetRole::Text,
                Rect::new(
                    inner.x + s.s3,
                    inner.y + s.s3,
                    (inner.width - s.s6).max(0.),
                    s.s6,
                ),
            )
            .with_contrast(p.text, p.surface, false),
        );
        for (k, f) in StatusFilter::ALL.iter().enumerate() {
            let name = format!("Show {}", self.chip_text(*f));
            node.children.push(
                LayoutNode::new(
                    self.id.derived(CHIP_NODE - k as u32),
                    name.clone(),
                    WidgetRole::Control,
                    self.chips[k],
                )
                .with_semantics(
                    Semantics::new(AccessRole::Button)
                        .named(name)
                        .pressed(self.filter == *f)
                        .with_actions(&[AccessActionKind::Press, AccessActionKind::Focus]),
                )
                .with_contrast(
                    p.text,
                    StopLook {
                        hover: self.hover == Some(k),
                        pressed: self.pressed == Some(k),
                        active: self.filter == *f,
                        focus: false,
                    }
                    .fill(t),
                    false,
                ),
            );
        }
        for i in self.list.range(rows.len(), ch) {
            let row = rows[i];
            let bounds = self.list.row(i, ch);
            let text = self.row_text(row);
            let node_id = self.id.derived(i as u32);
            node.children.push(if row.selectable() {
                let mut sem = Semantics::new(AccessRole::TreeItem)
                    .named(text.clone())
                    .selected(self.cursor == i + 4);
                if let Some(open) = self.is_open(row) {
                    sem = sem.expanded(open).with_actions(&[
                        AccessActionKind::Press,
                        AccessActionKind::Focus,
                        AccessActionKind::Expand,
                        AccessActionKind::Collapse,
                    ]);
                }
                LayoutNode::new(node_id, text, WidgetRole::Control, bounds)
                    .with_semantics(sem)
                    .with_contrast(p.text, self.row_fill(i + 4, t), false)
            } else {
                LayoutNode::new(node_id, text, WidgetRole::Text, bounds)
                    .with_contrast(p.text, p.surface, false)
            });
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let ch = ctx.control_height();
        focus_ring(c, self.bounds, t.radii.lg, ctx, self.id);
        let radii = panel(c, self.bounds, t);
        let inner = self.bounds.inset(Insets::all(s.s1));
        let (pass, fail, skip) = self.counts();
        let total = (pass + fail + skip).max(1);
        let line = Rect::new(inner.x + s.s3, inner.y + s.s3, inner.width - s.s6, s.s6);
        let time = format_duration(self.total_duration_ms());
        let tw = font::measure_text(&time, t.type_scale.label, FontWeight::Medium).width;
        label(
            c,
            Rect::new(line.right() - tw, line.y, tw + 1., line.height),
            &time,
            t.type_scale.label,
            p.muted,
            false,
        );
        label(
            c,
            Rect::new(
                line.x,
                line.y,
                (line.width - tw - s.s3).max(0.),
                line.height,
            ),
            &self.summary(),
            t.type_scale.copy_lg,
            p.text,
            false,
        );
        // Proportional bar; every segment is separated by a gap and counts are in the text.
        let bar = Rect::new(line.x, line.bottom() + s.s2, line.width, s.s2);
        c.fill_rounded_rect(bar, CornerRadii::all(t.radii.pill), p.border_subtle);
        let mut x = bar.x;
        let segs = [(pass, p.success), (fail, p.danger), (skip, p.border_strong)];
        let gaps = segs
            .iter()
            .filter(|(n, _)| *n > 0)
            .count()
            .saturating_sub(1) as f32
            * s.s0_5;
        for (n, color) in segs {
            if n == 0 {
                continue;
            }
            let w = (bar.width - gaps) * n as f32 / total as f32;
            c.fill_rounded_rect(
                Rect::new(x, bar.y, w, bar.height),
                CornerRadii::all(t.radii.pill),
                color,
            );
            x += w + s.s0_5;
        }
        for (k, f) in StatusFilter::ALL.iter().enumerate() {
            command(
                c,
                self.chips[k],
                None,
                &self.chip_text(*f),
                StopLook {
                    hover: self.hover == Some(k),
                    pressed: self.pressed == Some(k),
                    focus: self.cursor == k && ctx.is_focus_visible(self.id),
                    active: self.filter == *f,
                },
                ctx,
            );
        }
        let sep = self.list.bounds.y - s.s1;
        c.draw_line(
            Point::new(inner.x, sep),
            Point::new(inner.right(), sep),
            t.border_width(),
            p.border_subtle,
        );
        let rows = &self.shown;
        c.push_clip(self.list.bounds);
        for i in self.list.range(rows.len(), ch) {
            self.draw_row(c, i, rows[i], radii, ctx);
        }
        c.pop_clip();
        if rows.is_empty() {
            label(
                c,
                self.list.bounds,
                "No tests match this filter",
                t.type_scale.copy,
                p.muted,
                true,
            );
        }
        self.list.thumb(c, rows.len(), ch, t);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let old = self.hover;
        let ch = ctx.control_height();
        match e {
            Event::PointerMove(pos) => self.hover = self.hit(*pos, ctx),
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.hit(*pos, ctx);
                self.pressed = self.hover;
                if let Some(i) = self.hover {
                    self.cursor = i;
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
                return EventResponse {
                    release_focus: ctx.is_focused(self.id),
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.hit(*pos, ctx);
                if let Some(i) = self.pressed.take() {
                    if self.hover == Some(i) {
                        self.cursor = i;
                        self.activate();
                    }
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::Scroll { pos, delta_y, .. } if self.list.bounds.contains(*pos) => {
                let n = self.shown.len();
                if self.list.scroll_by(*delta_y, n, ch) {
                    self.hover = self.hit(*pos, ctx);
                    return EventResponse::HANDLED_REPAINT;
                }
                return EventResponse::IGNORED;
            }
            Event::FocusLost => {
                self.pressed = None;
                self.hover = None;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                let rows = &self.shown;
                let in_chips = self.cursor < 4;
                match key {
                    Key::ArrowRight if in_chips => self.cursor = (self.cursor + 1).min(3),
                    Key::ArrowLeft if in_chips => self.cursor = self.cursor.saturating_sub(1),
                    Key::ArrowDown => {
                        if in_chips {
                            if rows.is_empty() {
                                return EventResponse::IGNORED;
                            }
                            self.cursor = 4;
                        } else {
                            self.step(1);
                        }
                    }
                    Key::ArrowUp => self.step(-1),
                    Key::Home if !in_chips => self.cursor = 4,
                    Key::End if !in_chips => {
                        if let Some(last) = rows.iter().rposition(|r| r.selectable()) {
                            self.cursor = 4 + last;
                        }
                    }
                    Key::ArrowRight if !in_chips => {
                        if let Some(row) = rows.get(self.cursor - 4).copied() {
                            if self.is_open(row) == Some(false) {
                                self.set_open(row, true);
                            } else {
                                self.step(1);
                            }
                        }
                    }
                    Key::ArrowLeft if !in_chips => {
                        if let Some(row) = rows.get(self.cursor - 4).copied() {
                            if self.is_open(row) == Some(true) {
                                self.set_open(row, false);
                            } else if let Row::Test(si, _) | Row::Detail(si, ..) = row {
                                if let Some(pos) = rows.iter().position(|r| *r == Row::Suite(si)) {
                                    self.cursor = 4 + pos;
                                }
                            }
                        }
                    }
                    Key::Enter | Key::Character(' ') => self.activate(),
                    _ => return EventResponse::IGNORED,
                }
                self.pressed = None;
                self.reveal(ctx);
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        EventResponse {
            needs_repaint: old != self.hover,
            ..EventResponse::IGNORED
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let rows = &self.shown;
        let cursor = (0..4)
            .find(|&k| self.id.derived(CHIP_NODE - k as u32) == target)
            .or_else(|| {
                (0..rows.len())
                    .find(|&i| self.id.derived(i as u32) == target && rows[i].selectable())
                    .map(|i| i + 4)
            });
        let Some(cursor) = cursor else {
            return crate::widget::keyboard_action(self, target, action, ctx);
        };
        self.cursor = cursor;
        let row = cursor.checked_sub(4).and_then(|i| rows.get(i).copied());
        match action {
            AccessAction::Press => self.activate(),
            AccessAction::Expand => {
                if let Some(row) = row {
                    self.set_open(row, true);
                }
            }
            AccessAction::Collapse => {
                if let Some(row) = row {
                    self.set_open(row, false);
                }
            }
            AccessAction::Focus => {
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            _ => return EventResponse::IGNORED,
        }
        self.reveal(ctx);
        EventResponse::HANDLED_REPAINT
    }
}
