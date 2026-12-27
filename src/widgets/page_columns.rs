//! Pages side by side, as many as fit, with a way back to the ones that do not.
use super::{IconButton, IconButtonVariant, IconName, card::text_node, claimed, line_label};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Animated, BackPhase, Canvas, Constraints,
    CornerRadii, Easing, Event, EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton,
    OverlapPolicy, Pace, Point, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
    font,
    input::{CursorIcon, ring},
    overlay::safe_area,
};
use std::ops::Range;

/// One of the pages of [`PageColumns`].
pub struct PageColumn {
    title: String,
    title_id: WidgetId,
    header: Option<Box<dyn Widget>>,
    tools: Option<Box<dyn Widget>>,
    body: Box<dyn Widget>,
    least: f32,
    wide: f32,
    most: f32,
    hidden: bool,
    bare: bool,
    /// Resizes this column, at its end.
    divider: WidgetId,
    head_rect: Rect,
    title_rect: Rect,
    tools_rect: Rect,
    body_rect: Rect,
}
impl PageColumn {
    /// A page with its name, which is shown above it.
    pub fn new(title: impl Into<String>, body: impl Widget + 'static) -> Self {
        Self {
            title: title.into(),
            title_id: WidgetId::next(),
            header: None,
            tools: None,
            body: Box::new(body),
            least: 280.,
            wide: 320.,
            most: 480.,
            hidden: false,
            bare: false,
            divider: WidgetId::next(),
            head_rect: Rect::ZERO,
            title_rect: Rect::ZERO,
            tools_rect: Rect::ZERO,
            body_rect: Rect::ZERO,
        }
    }
    /// The narrowest, the first and the widest width beside others. The last column takes what is
    /// left and only keeps to the narrowest one.
    #[must_use]
    pub fn with_width(mut self, least: f32, first: f32, most: f32) -> Self {
        self.least = least.max(1.);
        self.most = most.max(self.least);
        self.wide = first.clamp(self.least, self.most);
        self
    }
    /// Controls at the end of the line with the name.
    #[must_use]
    pub fn with_tools(mut self, tools: impl Widget + 'static) -> Self {
        self.tools = Some(Box::new(tools));
        self
    }
    /// Shows `header` in place of the name. The name still tells a screen reader what this is.
    #[must_use]
    pub fn with_header(mut self, header: impl Widget + 'static) -> Self {
        self.header = Some(Box::new(header));
        self
    }
    /// Leaves out the line above the page, unless it is needed for the way back.
    #[must_use]
    pub fn without_header(mut self) -> Self {
        self.bare = true;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Back,
    Header(usize),
    Tools(usize),
    Body(usize),
    Divider(usize),
}

/// Pages that lead from one to the next, such as folders, a list and what was chosen in it.
///
/// A wide window shows them side by side with lines to drag between them. A narrower one shows the
/// last ones and an arrow back to the others. On a phone there is one at a time, and the next comes
/// in over it as in [`PageStack`](crate::PageStack), with the back gesture of the system. The pages
/// keep their state when the window changes its size.
///
/// ```
/// use rusty_gui::prelude::*;
///
/// let list = shared(List::new(vec![ListRowItem::new("a", "Harbour"), ListRowItem::new("b", "Tides")]));
/// let words = shared(Text::new("Choose a room"));
/// let columns = shared(
///     PageColumns::new()
///         .column(PageColumn::new("Rooms", list.clone()).with_width(200., 260., 400.))
///         .column(PageColumn::new("Room", words.clone())),
/// );
/// let _screen = WindowRoot::new(columns.clone()).with_margin(0.).on_event(move |_, _| {
///     if list.borrow_mut().was_activated() {
///         columns.borrow_mut().show(1);
///     }
/// });
/// ```
pub struct PageColumns {
    id: WidgetId,
    columns: Vec<PageColumn>,
    /// The page the person is at.
    at: usize,
    visible: Range<usize>,
    back: IconButton,
    back_rect: Rect,
    /// The page that slides, and how far it is out, from 0 to 1.
    over: Option<usize>,
    out: Animated<f32>,
    /// The page shown before the last call of `show`, until the next layout.
    before: Option<usize>,
    changed: Option<usize>,
    focus: Option<Part>,
    hover: Option<Part>,
    capture: Option<Part>,
    /// The divider that is dragged, and where it was taken.
    drag: Option<(usize, f32)>,
    overlay: Option<Part>,
    modal: Option<Part>,
    nested: Vec<Part>,
    stops: Vec<Part>,
    bounds: Rect,
}
impl Default for PageColumns {
    fn default() -> Self {
        Self::new()
    }
}

/// Half of the area beside a line that takes the pointer.
const REACH: f32 = 4.;

impl PageColumns {
    /// Creates a place without pages.
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            columns: vec![],
            at: 0,
            visible: 0..0,
            back: IconButton::new(IconName::ChevronLeft, "Back")
                .with_variant(IconButtonVariant::Ghost),
            back_rect: Rect::ZERO,
            over: None,
            out: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            before: None,
            changed: None,
            focus: None,
            hover: None,
            capture: None,
            drag: None,
            overlay: None,
            modal: None,
            nested: vec![],
            stops: vec![],
            bounds: Rect::ZERO,
        }
    }
    /// Adds a page behind the others.
    #[must_use]
    pub fn column(mut self, column: PageColumn) -> Self {
        self.columns.push(column);
        self
    }
    /// Goes to page `index`, as when something was chosen in the one before. Where it is beside the
    /// others already, nothing moves.
    pub fn show(&mut self, index: usize) {
        let index = index.min(self.columns.len().saturating_sub(1));
        if index != self.at {
            self.before.get_or_insert(self.at);
            self.at = index;
        }
    }
    /// The page the person is at.
    #[must_use]
    pub fn shown(&self) -> usize {
        self.at
    }
    /// The pages that were on the screen in the last layout.
    #[must_use]
    pub fn visible(&self) -> Range<usize> {
        self.visible.clone()
    }
    /// The page a person went back to, once.
    pub fn take_change(&mut self) -> Option<usize> {
        self.changed.take()
    }
    /// Changes the name above page `index`.
    pub fn set_title(&mut self, index: usize, title: impl Into<String>) {
        if let Some(column) = self.columns.get_mut(index) {
            column.title = title.into();
        }
    }
    /// Takes a page away while it stands beside others, or brings it back. Alone it is still shown,
    /// because there it is the way to the next one.
    pub fn set_hidden(&mut self, index: usize, hidden: bool) {
        if let Some(column) = self.columns.get_mut(index) {
            column.hidden = hidden;
        }
    }
    /// Whether [`Self::set_hidden`] took page `index` away.
    #[must_use]
    pub fn is_hidden(&self, index: usize) -> bool {
        self.columns.get(index).is_some_and(|c| c.hidden)
    }
    /// How wide page `index` is beside others, to remember it.
    #[must_use]
    pub fn width(&self, index: usize) -> Option<f32> {
        self.columns.get(index).map(|c| c.wide)
    }
    /// Restores a width.
    pub fn set_width(&mut self, index: usize, width: f32) {
        if let Some(c) = self.columns.get_mut(index) {
            c.wide = width.clamp(c.least, c.most);
        }
    }

    /// The pages that fit into `width` together with the current one, the later ones first.
    fn fitting(&self, width: f32) -> Range<usize> {
        let n = self.columns.len();
        if n == 0 {
            return 0..0;
        }
        let at = self.at.min(n - 1);
        let shown = |range: &Range<usize>| self.columns[range.clone()].iter().filter(|c| !c.hidden);
        let room = |range: &Range<usize>| -> f32 { shown(range).map(|c| c.least).sum() };
        // One page beside hidden ones is alone, and nothing hidden stands behind the last line.
        let fits = |range: &Range<usize>| {
            !self.columns[range.end - 1].hidden && shown(range).count() > 1 && room(range) <= width
        };
        for count in (2..=n).rev() {
            for first in (0..=n - count).rev() {
                let range = first..first + count;
                if range.contains(&at) && fits(&range) {
                    return range;
                }
            }
        }
        at..at + 1
    }
    fn single(&self) -> bool {
        self.visible.len() == 1 && self.columns.len() > 1
    }
    fn beside(&self, i: usize) -> bool {
        self.visible.contains(&i) && (self.single() || !self.columns[i].hidden)
    }
    /// The page an arrow leads to from the ones that are shown.
    fn earlier(&self) -> Option<usize> {
        self.visible.start.checked_sub(1)
    }
    fn head_height(ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        ctx.control_height() + if ctx.compact { s.s2 } else { s.s4 }
    }
    fn part(&mut self, part: Part) -> Option<(&mut dyn Widget, Rect)> {
        Some(match part {
            Part::Back => (&mut self.back, self.back_rect),
            Part::Header(i) => {
                let c = self.columns.get_mut(i)?;
                (c.header.as_mut()?.as_mut(), c.title_rect)
            }
            Part::Tools(i) => {
                let c = self.columns.get_mut(i)?;
                (c.tools.as_mut()?.as_mut(), c.tools_rect)
            }
            Part::Body(i) => {
                let c = self.columns.get_mut(i)?;
                (c.body.as_mut(), c.body_rect)
            }
            Part::Divider(_) => return None,
        })
    }
    fn peek(&self, part: Part) -> Option<&dyn Widget> {
        Some(match part {
            Part::Back => &self.back,
            Part::Header(i) => self.columns.get(i)?.header.as_deref()?,
            Part::Tools(i) => self.columns.get(i)?.tools.as_deref()?,
            Part::Body(i) => self.columns.get(i)?.body.as_ref(),
            Part::Divider(_) => return None,
        })
    }
    fn context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        if !ctx.is_focused(self.id) {
            return *ctx;
        }
        UiContext {
            focused: self.focus.and_then(|part| match part {
                Part::Divider(i) => self.columns.get(i).map(|c| c.divider),
                part => self.peek(part).map(Widget::id),
            }),
            ..*ctx
        }
    }
    fn tell(&mut self, part: Part, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let sub = self.context(ctx);
        self.part(part)
            .map_or(EventResponse::IGNORED, |(w, _)| w.handle_event(e, &sub))
    }
    /// Moves the keyboard, and tells the part it leaves.
    fn focus_on(&mut self, next: Option<Part>, ctx: &UiContext<'_>) -> EventResponse {
        let before = std::mem::replace(&mut self.focus, next);
        match before.filter(|_| before != next) {
            Some(old) => {
                let lost = self.tell(old, &Event::FocusLost, ctx);
                EventResponse {
                    needs_repaint: true,
                    request_tick: lost.request_tick,
                    ..EventResponse::IGNORED
                }
            }
            None => EventResponse::IGNORED,
        }
    }
    fn go_back(&mut self, ctx: &UiContext<'_>) -> EventResponse {
        let Some(to) = self.earlier() else {
            return EventResponse::IGNORED;
        };
        self.show(to);
        self.changed = Some(to);
        let gone = self.focus_on(None, ctx);
        EventResponse {
            handled: true,
            needs_repaint: true,
            request_tick: true,
            ..gone
        }
    }
    fn gesture(&mut self, phase: BackPhase, ctx: &UiContext<'_>) -> EventResponse {
        if self.earlier().is_none() {
            return EventResponse::IGNORED;
        }
        match phase {
            BackPhase::Moved(part) if self.single() => {
                self.over = Some(self.at);
                self.out.snap_to(part.clamp(0., 1.));
                EventResponse::HANDLED_REPAINT
            }
            BackPhase::Cancelled if self.over.is_some() => {
                self.out.set_target(0., &ctx.theme.motion);
                EventResponse {
                    request_tick: self.out.active(),
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            BackPhase::Done => self.go_back(ctx),
            _ => EventResponse {
                handled: true,
                ..EventResponse::IGNORED
            },
        }
    }
    fn moving(&self) -> bool {
        self.single() && self.over.is_some()
    }
    /// Starts to slide after another page was asked for.
    fn turn(&mut self, single: bool, ctx: &UiContext<'_>) {
        let Some(from) = self.before.take() else {
            if !single {
                self.over = None;
            }
            return;
        };
        if !single || self.bounds.is_empty() {
            self.over = None;
            return;
        }
        let motion = &ctx.theme.motion;
        if self.at > from {
            self.over = Some(self.at);
            self.out.snap_to(1.);
            self.out.set_target(0., motion);
        } else {
            // A gesture has already moved it a part of the way.
            if self.over != Some(from) {
                self.out.snap_to(0.);
            }
            self.over = Some(from);
            self.out.set_target(1., motion);
        }
        if !self.out.active() {
            self.over = None;
        }
    }
    /// Lays out one page with the line above it.
    fn place(&mut self, i: usize, r: Rect, ctx: &UiContext<'_>, nodes: &mut Vec<LayoutNode>) {
        let sub = self.context(ctx);
        let s = ctx.theme.spacing;
        let lead = i == self.visible.start && self.visible.start > 0 || self.over == Some(i);
        let lead = lead && i > 0;
        let Some(c) = self.columns.get_mut(i) else {
            return;
        };
        let head = if c.bare && !lead {
            0.
        } else {
            Self::head_height(ctx)
        };
        c.head_rect = Rect::new(r.x, r.y, r.width, head);
        c.body_rect = Rect::new(r.x, r.y + head, r.width, (r.height - head).max(0.));
        let mut line = c.head_rect.inset(Insets::symmetric(s.s4, 0.));
        let high = ctx.control_height();
        let y = r.y + (head - high) * 0.5;
        if head > 0. {
            if lead {
                self.back_rect = Rect::new(r.x + s.s1, y, high, high);
                let gap = if ctx.compact { s.touch_gap } else { s.s1 };
                let start = self.back_rect.right() + gap;
                line = Rect::new(start, line.y, (line.right() - start).max(0.), line.height);
                let mut back = self.back.layout(self.back_rect, &sub);
                back.semantics.get_or_insert_default().name = Some("Back".into());
                nodes.push(back);
            }
            let c = &mut self.columns[i];
            c.tools_rect = Rect::ZERO;
            if let Some(tools) = &mut c.tools {
                let room = Constraints::loose(Size::new(line.width, high));
                let size = tools.measure(room, &sub);
                // Its buttons have room of their own, so they end where the words of the page do.
                let right = r.right() - s.s2;
                c.tools_rect = Rect::new(right - size.width, y, size.width, high);
                line.width = (c.tools_rect.x - s.s2 - line.x).max(0.);
            }
            // Between Back and the tools there may be no room left, as with large letters on a
            // phone. What a page has in place of its title then gets a line of its own.
            let full = c.head_rect.inset(Insets::symmetric(s.s4, 0.));
            if c.header.is_some() && line.width < full.width.min(high * 3.) {
                line = Rect::new(full.x, r.y + head, full.width, high);
                let head = head + high + (head - high) * 0.5;
                c.head_rect.height = head;
                c.body_rect = Rect::new(r.x, r.y + head, r.width, (r.height - head).max(0.));
            }
            let p = &ctx.theme.palette;
            match &mut c.header {
                Some(header) => {
                    let room = Constraints::loose(line.size());
                    let size = header.measure(room, &sub);
                    let h = size.height.min(line.height);
                    c.title_rect =
                        Rect::new(line.x, line.y + (line.height - h) * 0.5, line.width, h);
                    let node = header.layout(c.title_rect, &sub);
                    Self::keep(&mut self.nested, &mut self.stops, Part::Header(i), &node);
                    nodes.push(node);
                }
                None => {
                    let h = font::line_height(ctx.theme.type_scale.copy_lg);
                    c.title_rect =
                        Rect::new(line.x, line.y + (line.height - h) * 0.5, line.width, h);
                    let mut node = text_node(c.title_id, &c.title, c.title_rect, p.text, p.bg);
                    node.semantics.get_or_insert_default().role = Some(AccessRole::Heading(1));
                    nodes.push(node);
                }
            }
            if let Some(tools) = &mut c.tools {
                let node = tools.layout(c.tools_rect, &sub);
                Self::note(&mut self.overlay, &mut self.modal, Part::Tools(i), &node);
                Self::keep(&mut self.nested, &mut self.stops, Part::Tools(i), &node);
                nodes.push(node);
            }
        }
        let c = &mut self.columns[i];
        let node = c.body.layout(c.body_rect, &sub);
        Self::note(&mut self.overlay, &mut self.modal, Part::Body(i), &node);
        Self::keep(&mut self.nested, &mut self.stops, Part::Body(i), &node);
        nodes.push(node);
    }
    fn note(over: &mut Option<Part>, modal: &mut Option<Part>, part: Part, node: &LayoutNode) {
        if node.has_overlay(false) {
            *over = Some(part);
        }
        if node.has_overlay(true) {
            *modal = Some(part);
        }
    }
    fn keep(nested: &mut Vec<Part>, stops: &mut Vec<Part>, part: Part, node: &LayoutNode) {
        if super::containers::focusable(node) {
            stops.push(part);
            if !node.interactive {
                nested.push(part);
            }
        }
    }
    fn paint_page(&self, i: usize, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let sub = self.context(ctx);
        let (t, column) = (ctx.theme, &self.columns[i]);
        column.body.paint(c, &sub);
        if column.head_rect.height <= 0. {
            return;
        }
        let lead = i > 0 && (i == self.visible.start || self.over == Some(i));
        if lead {
            self.back.paint(c, &sub);
        }
        match &column.header {
            Some(header) => header.paint(c, &sub),
            None => line_label(
                c,
                column.title_rect,
                &column.title,
                t.type_scale.copy_lg,
                FontWeight::SemiBold,
                t.palette.text,
                false,
            ),
        }
        if let Some(tools) = &column.tools {
            tools.paint(c, &sub);
        }
        let head = column.head_rect;
        let y = head.bottom() - t.border_width();
        c.fill_rect(
            Rect::new(head.x, y, head.width, t.border_width()),
            t.palette.border_subtle,
        );
    }
    /// Where the line at the end of column `i` is, if it can be moved.
    fn divider(&self, i: usize) -> Option<Rect> {
        let last = self.visible.end.checked_sub(1)?;
        let c = self.columns.get(i)?;
        (self.beside(i) && i < last && !self.single()).then(|| {
            let x = c.body_rect.right();
            Rect::new(x - REACH, self.bounds.y, REACH * 2., self.bounds.height)
        })
    }
    fn hit(&self, p: Point) -> Option<Part> {
        if let Some(i) = self
            .visible
            .clone()
            .find(|&i| self.divider(i).is_some_and(|d| d.contains_half_open(p)))
        {
            return Some(Part::Divider(i));
        }
        self.visible
            .clone()
            .filter(|&i| self.beside(i))
            .find_map(|i| {
                let c = &self.columns[i];
                if self.visible.start > 0
                    && i == self.visible.start
                    && self.back_rect.contains_half_open(p)
                {
                    return Some(Part::Back);
                }
                [
                    (c.tools_rect, Part::Tools(i)),
                    (c.title_rect, Part::Header(i)),
                    (c.body_rect, Part::Body(i)),
                ]
                .into_iter()
                .find_map(|(r, part)| r.contains_half_open(p).then_some(part))
            })
    }
    fn resize(&mut self, i: usize, width: f32) {
        // The last one keeps its least width too.
        let last = self.visible.end.saturating_sub(1);
        let others: f32 = self
            .visible
            .clone()
            .filter(|&k| k != i && self.beside(k))
            .map(|k| {
                let c = &self.columns[k];
                if k == last {
                    c.least
                } else {
                    c.body_rect.width
                }
            })
            .sum();
        let room = (self.bounds.width - others).max(0.);
        if let Some(c) = self.columns.get_mut(i) {
            c.wide = width.min(room).clamp(c.least, c.most);
        }
    }
    fn tab(&mut self, e: &Event, back: bool, ctx: &UiContext<'_>) -> EventResponse {
        let mut inner = EventResponse::IGNORED;
        if let Some(part) = self.focus {
            inner = self.tell(part, e, ctx);
            if inner.handled {
                return inner;
            }
        }
        let mut stops = vec![];
        if self.visible.start > 0 {
            stops.push(Part::Back);
        }
        stops.extend(self.stops.iter().copied());
        let dividers = self.visible.clone().filter(|&i| self.divider(i).is_some());
        stops.extend(dividers.map(Part::Divider));
        let from = self
            .focus
            .and_then(|f| stops.iter().position(|&part| part == f));
        let next = ring::next(stops.len(), from, back, |i| {
            let part = stops[i];
            if !self.nested.contains(&part) {
                return true;
            }
            self.part(part)
                .is_none_or(|(w, at)| ring::enter(w, at, back, ctx))
        });
        let next = next.map(|i| stops[i]);
        let moved = self.focus_on(next, ctx);
        if next.is_none() {
            return inner.merge(moved);
        }
        inner.release_focus = false;
        inner.merge(moved).merge(EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        })
    }
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let (Some((i, grab)), Event::PointerMove(pos) | Event::PointerUp { pos, .. }) =
            (self.drag, e)
        {
            let start = self.columns.get(i).map_or(0., |c| c.body_rect.x);
            self.resize(i, pos.x - grab - start);
            if matches!(e, Event::PointerUp { .. }) {
                self.drag = None;
            }
            return EventResponse {
                cursor: Some(CursorIcon::ResizeEW),
                ..EventResponse::HANDLED_REPAINT
            };
        }
        let at = e.pointer_position();
        let hit = at.and_then(|p| self.hit(p));
        let target = self.modal.or(self.capture).or(match at {
            // What lies over its neighbours, such as an open menu, is asked first.
            Some(_) => hit,
            None => self.focus,
        });
        let mut response = EventResponse::IGNORED;
        if matches!(e, Event::PointerMove(_)) && self.hover != target {
            if let Some(old) = self.hover {
                response = self.tell(old, e, ctx);
                response.needs_repaint |= matches!(old, Part::Divider(_));
            }
            self.hover = target;
        }
        if matches!(e, Event::PointerUp { .. }) {
            self.capture = None;
        }
        let Some(part) = target else {
            return response;
        };
        if let Part::Divider(i) = part {
            return response.merge(self.on_divider(i, e, ctx));
        }
        let own = self.tell(part, e, ctx);
        if matches!(e, Event::PointerDown { .. }) && own.handled {
            self.capture = Some(part);
        }
        if own.request_focus {
            response = response.merge(self.focus_on(Some(part), ctx));
        } else if own.release_focus && self.focus == Some(part) {
            self.focus = None;
        }
        response = response.merge(own);
        if self.back.was_clicked() {
            return response.merge(self.go_back(ctx));
        }
        response
    }
    fn on_divider(&mut self, i: usize, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let Some(rect) = self.divider(i) else {
            return EventResponse::IGNORED;
        };
        let hand = EventResponse {
            cursor: Some(CursorIcon::ResizeEW),
            handled: true,
            ..EventResponse::IGNORED
        };
        match *e {
            Event::PointerMove(_) => EventResponse {
                needs_repaint: true,
                ..hand
            },
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.drag = Some((i, pos.x - rect.center().x));
                EventResponse {
                    needs_repaint: true,
                    ..hand
                }
            }
            Event::KeyDown { key, .. } if self.focus == Some(Part::Divider(i)) => {
                let step = ctx.theme.spacing.s4;
                let (least, wide, most) = {
                    let c = &self.columns[i];
                    (c.least, c.body_rect.width, c.most)
                };
                let to = match key {
                    Key::ArrowLeft => wide - step,
                    Key::ArrowRight => wide + step,
                    Key::Home => least,
                    Key::End => most,
                    _ => return EventResponse::IGNORED,
                };
                self.resize(i, to);
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        }
    }
}

impl Widget for PageColumns {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.moving() && self.out.active()
            || self.visible.clone().any(|i| {
                [Part::Header(i), Part::Tools(i), Part::Body(i)]
                    .into_iter()
                    .any(|part| self.peek(part).is_some_and(Widget::wants_tick))
            })
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let safe = safe_area();
        let clear = Insets {
            top: (safe.top - r.y).max(0.),
            left: (safe.left - r.x).max(0.),
            right: 0.,
            bottom: 0.,
        };
        let inner = r.inset(clear);
        let visible = self.fitting(inner.width);
        let single = visible.len() == 1 && self.columns.len() > 1;
        self.turn(single, ctx);
        self.visible = visible;
        self.bounds = inner;
        self.overlay = None;
        self.modal = None;
        self.nested.clear();
        self.stops.clear();
        self.back_rect = Rect::ZERO;
        let mut nodes = vec![];
        if self.single() {
            let out = self.out.value();
            match self.over.filter(|_| self.columns.len() > 1) {
                Some(over) => {
                    // The page below only shows behind the one that moves.
                    let under = if over == self.at {
                        over.saturating_sub(1)
                    } else {
                        self.at
                    };
                    let mut unseen = vec![];
                    let x = inner.x - inner.width * 0.3 * (1. - out);
                    self.place(under, Rect { x, ..inner }, ctx, &mut unseen);
                    self.stops.clear();
                    self.nested.clear();
                    let x = inner.x + (inner.width * out).round();
                    self.place(over, Rect { x, ..inner }, ctx, &mut nodes);
                }
                None => self.place(self.at, inner, ctx, &mut nodes),
            }
        } else {
            let shown: Vec<_> = self
                .visible
                .clone()
                .filter(|&i| !self.columns[i].hidden)
                .collect();
            let last = shown.last().copied();
            let mut spare = inner.width - shown.iter().map(|&i| self.columns[i].least).sum::<f32>();
            let mut x = inner.x;
            for &i in &shown {
                let c = &self.columns[i];
                let more = if Some(i) == last {
                    spare.max(0.)
                } else {
                    (c.wide - c.least).clamp(0., spare.max(0.))
                };
                spare -= more;
                let width = c.least + more;
                self.place(
                    i,
                    Rect::new(x, inner.y, width, inner.height),
                    ctx,
                    &mut nodes,
                );
                x += width;
            }
            for i in shown {
                if let Some(at) = self.divider(i) {
                    // It lies over the edges of its neighbours and is dragged, not pressed.
                    let c = &self.columns[i];
                    nodes.push(
                        LayoutNode::new(c.divider, "Resize", WidgetRole::Container, at)
                            .with_semantics(
                                Semantics::new(AccessRole::Button)
                                    .named(format!("Resize {}", c.title))
                                    .with_actions(&[]),
                            ),
                    );
                }
            }
        }
        // The keyboard cannot stay on a page that is gone.
        let kept = self.focus.is_none_or(|f| match f {
            Part::Back => self.visible.start > 0,
            Part::Header(i) | Part::Tools(i) | Part::Body(i) => self.beside(i),
            Part::Divider(i) => self.divider(i).is_some(),
        });
        if !kept {
            self.focus_on(None, ctx);
        }
        let mut node = LayoutNode::new(self.id, "PageColumns", WidgetRole::Container, r)
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_children(nodes);
        if self.moving() {
            node = node.with_clip_policy(crate::ClipPolicy::ScrollViewport);
        }
        if self.visible.start > 0 {
            let name = self.columns.get(self.at).map_or("", |c| &c.title);
            node = node.with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(name)
                    .with_actions(&[AccessActionKind::Back]),
            );
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, r) = (ctx.theme, self.bounds);
        let line = t.border_width();
        if let Some(over) = self.over.filter(|_| self.moving()) {
            let under = if over == self.at {
                over.saturating_sub(1)
            } else {
                self.at
            };
            c.push_clip(r);
            self.paint_page(under, c, ctx);
            let x = self.columns[over].body_rect.x;
            let shade = (1. - self.out.value()) * 0.5;
            let scrim = t.palette.scrim;
            c.fill_rect(r, scrim.with_alpha(0.).mix(scrim, shade));
            c.fill_rect(Rect::new(x, r.y, r.width, r.height), t.palette.bg);
            c.fill_rect(Rect::new(x - line, r.y, line, r.height), t.palette.border);
            self.paint_page(over, c, ctx);
            c.pop_clip();
            return;
        }
        let of = |part: Part| match part {
            Part::Tools(i) | Part::Body(i) | Part::Header(i) => Some(i),
            _ => None,
        };
        let above = self.modal.or(self.overlay).and_then(of);
        for i in self.visible.clone().filter(|&i| self.beside(i)) {
            if above != Some(i) {
                self.paint_page(i, c, ctx);
            }
        }
        for i in self.visible.clone() {
            let Some(at) = self.divider(i) else { continue };
            let held = self.drag.is_some_and(|d| d.0 == i) || self.hover == Some(Part::Divider(i));
            let wide = if held { t.focus_width } else { line };
            let ink = if held {
                t.palette.muted
            } else {
                t.palette.border
            };
            let x = at.center().x - wide * if held { 0.5 } else { 1. };
            let rule = Rect::new(x, at.y, wide, at.height);
            c.fill_rect(rule, ink);
            if self.focus == Some(Part::Divider(i)) && ctx.is_focus_visible(self.id) {
                let grip = Rect::new(at.center().x - 1., at.center().y - 24., 2., 48.);
                let radii = CornerRadii::all(t.radii.xs);
                c.draw_focus_ring(grip, radii, t.focus_width, t.focus_offset, t.palette.focus);
                ring::note(at);
            }
        }
        if let Some(i) = above.filter(|&i| self.beside(i)) {
            self.paint_page(i, c, ctx);
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.peek(self.focus?)?.ime_cursor_rect(&self.context(ctx))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let (AccessAction::Back(phase), true) = (action, target == self.id) {
            return self.gesture(*phase, ctx);
        }
        let mut parts = vec![Part::Back];
        for i in self.visible.clone().filter(|&i| self.beside(i)) {
            parts.extend([Part::Header(i), Part::Tools(i), Part::Body(i)]);
        }
        for part in parts {
            let sub = self.context(ctx);
            let Some((w, _)) = self.part(part) else {
                continue;
            };
            let mut response = w.handle_accessibility_action(target, action, &sub);
            if self.back.was_clicked() {
                return self.go_back(ctx);
            }
            if claimed(&response) {
                if response.request_focus {
                    response = response.merge(self.focus_on(Some(part), ctx));
                }
                return response;
            }
        }
        EventResponse::IGNORED
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match e {
            Event::Tick { dt_ms } => {
                let mut response = EventResponse::IGNORED;
                if self.moving() {
                    let more = self.out.advance(*dt_ms, &ctx.theme.motion);
                    if !more {
                        self.over = None;
                    }
                    response.needs_repaint = true;
                    response.request_tick = more;
                }
                for i in self.visible.clone() {
                    for part in [Part::Header(i), Part::Tools(i), Part::Body(i)] {
                        response = response.merge(self.tell(part, e, ctx));
                    }
                }
                return response;
            }
            Event::FocusLost
            | Event::FocusGained
            | Event::Resize(_)
            | Event::Wake
            | Event::User(_) => {
                if matches!(e, Event::FocusLost) {
                    self.drag = None;
                    self.capture = None;
                    self.hover = None;
                }
                let mut response = EventResponse::IGNORED;
                for i in 0..self.columns.len() {
                    for part in [Part::Header(i), Part::Tools(i), Part::Body(i)] {
                        response = response.merge(self.tell(part, e, ctx));
                    }
                }
                let gone = ctx.focused.is_some_and(|id| id != self.id);
                if gone && matches!(e, Event::FocusLost) {
                    self.focus = None;
                }
                return response;
            }
            _ => {}
        }
        // Nothing is pressed while the pages move.
        if self.moving() && self.out.active() && e.pointer_position().is_some() {
            return EventResponse {
                handled: true,
                ..EventResponse::IGNORED
            };
        }
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            return self.tab(e, modifiers.shift, ctx);
        }
        let response = self.input(e, ctx);
        let Event::KeyDown { key, modifiers, .. } = e else {
            return response;
        };
        let back = match key {
            Key::Escape => true,
            Key::ArrowLeft => modifiers.alt,
            Key::Character('[') => modifiers.meta,
            _ => false,
        };
        if back && !response.handled {
            return response.merge(self.go_back(ctx));
        }
        response
    }
}
