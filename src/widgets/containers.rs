//! Reusable layout container widgets (`Row`, `Column`, `Container`, `Stack`, `Grid`, `Responsive`).
use crate::{
    AccessAction, Canvas, ClipPolicy, Constraints, CornerRadii, Event, EventResponse, Insets, Key,
    LayoutNode, OverlapPolicy, Point, Rect, Size, UiContext, Widget, WidgetId, WidgetRole,
    input::ring, layout_engine::*,
};

struct Item {
    child: Box<dyn Widget>,
    sizing: Sizing,
    rect: Rect,
    /// Painted above its siblings.
    overlay: bool,
    /// Takes all input while shown.
    modal: bool,
    focusable: bool,
    /// Holds controls and is none itself.
    nested: bool,
}
impl Item {
    fn new(child: impl Widget + 'static, sizing: Sizing) -> Self {
        Self {
            child: Box::new(child),
            sizing,
            rect: Rect::ZERO,
            overlay: false,
            modal: false,
            focusable: false,
            nested: false,
        }
    }
}
enum Flow {
    Flex(Axis),
    Grid(usize),
    /// As many columns as fit when none is narrower than this.
    Fit(f32),
    Wrap(Option<f32>),
    Stack,
}
struct Group {
    id: WidgetId,
    flow: Flow,
    items: Vec<Item>,
    gap: Option<f32>,
    align: Alignment,
    focus: Option<usize>,
    hover: Option<usize>,
    capture: Option<usize>,
    /// Tab ran off the end of a child that gave focus up, so the next Tab starts over.
    left: bool,
}
/// Whether Tab stops somewhere in `n`: at a control, or at an area whose words can only be read by
/// scrolling it.
pub(super) fn focusable(n: &LayoutNode) -> bool {
    let scrolls = || {
        n.clip_policy == ClipPolicy::ScrollViewport
            && n.children.iter().any(|content| {
                content.bounds.width > n.bounds.width + 0.5
                    || content.bounds.height > n.bounds.height + 0.5
            })
    };
    n.interactive && n.focus.tab_index >= 0 || n.children.iter().any(focusable) || scrolls()
}
impl Group {
    fn new(flow: Flow) -> Self {
        Self {
            id: WidgetId::next(),
            flow,
            items: vec![],
            gap: None,
            align: Alignment::Start,
            focus: None,
            hover: None,
            capture: None,
            left: false,
        }
    }
    fn remove(&mut self, index: usize) -> bool {
        if index >= self.items.len() {
            return false;
        }
        self.items.remove(index);
        for at in [&mut self.focus, &mut self.hover, &mut self.capture] {
            *at = match *at {
                Some(i) if i == index => None,
                Some(i) if i > index => Some(i - 1),
                same => same,
            };
        }
        true
    }
    fn gap(&self, c: &UiContext<'_>) -> f32 {
        // A page and the bar below it touch, also on a phone.
        if self.gap == Some(0.) && matches!(self.flow, Flow::Flex(_)) {
            return 0.;
        }
        let s = c.theme.spacing;
        // Blocks of a page beside each other need more room than controls of a kind.
        let usual = if matches!(self.flow, Flow::Fit(_)) {
            s.s4
        } else {
            s.s2
        };
        self.gap.unwrap_or(usual).max(super::row_gap(c))
    }
    fn wrap(
        &self,
        l: Constraints,
        c: &UiContext<'_>,
        line_gap: Option<f32>,
        mut place: impl FnMut(Rect),
    ) -> Size {
        let gap = self.gap(c);
        let lines = line_gap.unwrap_or(gap).max(super::row_gap(c));
        let mut size = Size::ZERO;
        let (mut x, mut y, mut height) = (0., 0., 0_f32);
        for (index, item) in self.items.iter().enumerate() {
            let child = l.constrain(item.child.measure(l, c));
            if index > 0 && x + child.width > l.max_width {
                x = 0.;
                y += height + lines;
                height = 0.;
            }
            place(Rect::new(x, y, child.width, child.height));
            height = height.max(child.height);
            size.width = size.width.max(x + child.width);
            x += child.width + gap;
        }
        size.height = y + height;
        size
    }
    fn flex(&self, a: Axis, l: Constraints, c: &UiContext<'_>) -> (FlexSpec, Vec<FlexItem>) {
        let spec = FlexSpec {
            axis: a,
            align_items: self.align,
            ..FlexSpec::row().with_spacing(self.gap(c))
        };
        let mut items: Vec<_> = self
            .items
            .iter()
            .map(|i| {
                // A row in a column whose child fills the width needs the width to fill.
                let wide = a == Axis::Vertical
                    && i.sizing.width == Length::Shrink
                    && i.child.fills_width();
                let sizing = if wide {
                    i.sizing.with_width(Length::Fill)
                } else {
                    i.sizing
                };
                FlexItem::new(i.child.id(), "", WidgetRole::Container)
                    .with_intrinsic(i.child.measure(l, c))
                    .with_sizing(sizing)
            })
            .collect();
        if a == Axis::Horizontal {
            // Text that gets less than the whole width beside its neighbours has more lines.
            let room = Rect::new(0., 0., l.max_width, 0.);
            let places = solve_flex(self.id, "", &spec, room, &items);
            for ((item, place), i) in items
                .iter_mut()
                .zip(places.map(|p| p.item_rects).unwrap_or_default())
                .zip(&self.items)
            {
                if i.sizing.main(a) != Length::Shrink && place.width < item.intrinsic.width {
                    let less = Constraints::loose(Size::new(place.width, l.max_height));
                    item.intrinsic.height = i.child.measure(less, c).height;
                }
            }
        }
        (spec, items)
    }
    fn grid(&self, room: f32, l: Constraints, c: &UiContext<'_>) -> (GridSpec, Vec<GridItem>) {
        let gap = self.gap(c);
        let n = match self.flow {
            Flow::Grid(n) => n,
            Flow::Fit(least) => {
                let fit = ((room + gap) / (least + gap).max(1.)).floor() as usize;
                fit.clamp(1, self.items.len().max(1))
            }
            _ => 1,
        };
        let spec = GridSpec::fixed(n).with_gap(gap);
        let width = ((l.max_width - gap * (n - 1) as f32) / n as f32).max(0.);
        let items = self
            .items
            .iter()
            .map(|i| {
                GridItem::new(i.child.id(), "", WidgetRole::Container).with_intrinsic(
                    i.child
                        .measure(Constraints::loose(Size::new(width, l.max_height)), c),
                )
            })
            .collect();
        (spec, items)
    }
    /// Tells the child focus moved away from, so it drops composition, press and hover.
    fn blur(&mut self, previous: Option<usize>, c: &UiContext<'_>, result: &mut EventResponse) {
        let Some(old) = previous.filter(|&old| self.focus != Some(old)) else {
            return;
        };
        let ctx = UiContext {
            focused: self.focus.map(|i| self.items[i].child.id()),
            ..*c
        };
        let response = self.items[old].child.handle_event(&Event::FocusLost, &ctx);
        result.needs_repaint |= response.needs_repaint;
        result.request_tick |= response.request_tick;
    }
    /// The child after `from`, or before it, that shows the keyboard when Tab gives it to it.
    fn next(&mut self, from: Option<usize>, back: bool, c: &UiContext<'_>) -> Option<usize> {
        ring::next(self.items.len(), from, back, |i| {
            let item = &mut self.items[i];
            item.focusable && (!item.nested || ring::enter(item.child.as_mut(), item.rect, back, c))
        })
    }
    fn context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        if c.is_focused(self.id) {
            UiContext {
                focused: self.focus.map(|i| self.items[i].child.id()),
                ..*c
            }
        } else {
            *c
        }
    }
}
impl Widget for Group {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn wants_tick(&self) -> bool {
        self.items.iter().any(|i| i.child.wants_tick())
    }
    fn fills_width(&self) -> bool {
        self.items.iter().any(|i| {
            let fill = matches!(i.sizing.width, Length::Fill | Length::FillPortion(_));
            fill || i.sizing.width == Length::Shrink && i.child.fills_width()
        })
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        let max = Size::new(l.max_width, l.max_height);
        let loose = Constraints::loose(max);
        let size = match self.flow {
            Flow::Flex(a) => {
                let (spec, items) = self.flex(a, loose, c);
                measure_flex(&spec, Limits::loose(max), &items).unwrap_or_default()
            }
            Flow::Grid(_) | Flow::Fit(_) => {
                let (spec, items) = self.grid(l.max_width, loose, c);
                measure_grid(&spec, l.max_width, &items).unwrap_or_default()
            }
            Flow::Wrap(gap) => self.wrap(loose, c, gap, |_| {}),
            Flow::Stack => self.items.iter().fold(Size::ZERO, |s, i| {
                let child = i.child.measure(loose, c);
                Size::new(s.width.max(child.width), s.height.max(child.height))
            }),
        };
        l.constrain(size)
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        let l = Constraints::loose(r.size());
        let ctx = self.context(c);
        let mut root = LayoutNode::new(self.id, "Group", WidgetRole::Container, r);
        let rects = match self.flow {
            Flow::Flex(a) => {
                let (spec, items) = self.flex(a, l, &ctx);
                solve_flex(self.id, "Flex", &spec, r, &items).map(|o| o.item_rects)
            }
            Flow::Grid(_) | Flow::Fit(_) => {
                let (spec, items) = self.grid(r.width, l, &ctx);
                solve_grid(self.id, "Grid", &spec, r, &items).map(|o| o.item_rects)
            }
            Flow::Wrap(gap) => {
                let mut rects = Vec::with_capacity(self.items.len());
                self.wrap(l, &ctx, gap, |mut b| {
                    b.x += r.x;
                    b.y += r.y;
                    rects.push(b);
                });
                Ok(rects)
            }
            Flow::Stack => {
                root.overlap_policy = OverlapPolicy::AllowIntentional;
                let items: Vec<_> = self
                    .items
                    .iter()
                    .map(|i| {
                        StackLayer::new(i.child.id(), "", WidgetRole::Container)
                            .with_intrinsic(i.child.measure(l, &ctx))
                            .with_sizing(i.sizing)
                    })
                    .collect();
                solve_stack(self.id, "Stack", &StackSpec::new(), r, &items).map(|o| o.layer_rects)
            }
        }
        .unwrap_or_default();
        for (i, item) in self.items.iter_mut().enumerate() {
            item.rect = rects.get(i).copied().unwrap_or_default();
            let node = item.child.layout(item.rect, &ctx);
            item.overlay = node.has_overlay(false);
            item.modal = node.has_overlay(true);
            item.focusable = focusable(&node);
            item.nested = !node.interactive;
            root.children.push(node);
        }
        root
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let ctx = self.context(c);
        for overlays in [false, true] {
            for item in self.items.iter().filter(|i| i.overlay == overlays) {
                item.child.paint(canvas, &ctx);
            }
        }
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.items
            .get(self.focus?)?
            .child
            .ime_cursor_rect(&self.context(c))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        let ctx = self.context(c);
        for i in (0..self.items.len()).rev() {
            let mut response = self.items[i]
                .child
                .handle_accessibility_action(target, action, &ctx);
            if super::claimed(&response) {
                if response.request_focus {
                    let previous = self.focus.replace(i);
                    self.blur(previous, c, &mut response);
                }
                return response;
            }
        }
        EventResponse::IGNORED
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let ctx = self.context(c);
        let mut result = EventResponse::IGNORED;
        if matches!(
            e,
            Event::FocusLost | Event::FocusGained | Event::Tick { .. } | Event::Resize(_)
        ) {
            if matches!(e, Event::FocusLost) {
                self.capture = None;
                self.hover = None;
            }
            for i in 0..self.items.len() {
                let mut response = self.items[i].child.handle_event(e, &ctx);
                // A form that was sent asks for the keyboard where something is missing.
                if response.request_focus && matches!(e, Event::Tick { .. }) {
                    let previous = self.focus.replace(i);
                    self.blur(previous, c, &mut response);
                }
                result = result.merge(response);
            }
            // The keyboard went to a neighbour. Tab comes back to the first control.
            let gone = c.focused.is_some_and(|id| id != self.id);
            if gone && matches!(e, Event::FocusLost) {
                self.focus = None;
            }
            return result;
        }
        let pos = e.pointer_position();
        let overlay = self.items.iter().rposition(|i| i.modal);
        let bubble = matches!(self.flow, Flow::Stack)
            && overlay.is_none()
            && self.capture.is_none()
            && pos.is_some();
        let mut target = overlay.or(self.capture).or_else(|| match pos {
            Some(p) => self
                .items
                .iter()
                .rposition(|i| i.rect.contains_half_open(p)),
            None => self.focus,
        });
        if matches!(e, Event::PointerMove(_)) && self.hover != target {
            if let Some(old) = self.hover {
                result = result.merge(self.items[old].child.handle_event(e, &ctx));
            }
            self.hover = target;
        }
        if matches!(e, Event::PointerUp { .. }) {
            self.capture = None;
        }
        let previous = self.focus;
        while let Some(i) = target {
            let response = self.items[i].child.handle_event(e, &ctx);
            if e.begins_hold() && response.handled {
                self.capture = Some(i);
            }
            if response.request_focus {
                self.focus = Some(i);
            }
            if response.release_focus && !response.request_focus {
                self.focus = None;
            }
            result = result.merge(response);
            if !bubble || response.handled {
                break;
            }
            target = pos.and_then(|p| {
                self.items[..i]
                    .iter()
                    .rposition(|item| item.rect.contains_half_open(p))
            });
        }
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            let here = c.is_focused(self.id) || (self.left && c.focused.is_none());
            if !result.handled && here {
                // A child that gave focus up has already cleared `self.focus`.
                self.focus = self.next(previous, modifiers.shift, c);
                result.needs_repaint = true;
                result.handled = self.focus.is_some();
                result.request_focus = result.handled;
                result.release_focus &= !result.handled;
                self.left = !result.handled && result.release_focus;
            }
        }
        if e.is_leave() {
            self.capture = None;
        }
        self.blur(previous, c, &mut result);
        result
    }
}
macro_rules! group {
    ($name:ident,$doc:literal) => {
        #[doc=$doc]
        pub struct $name(Group);
        impl $name {
            /// Appends a child at its intrinsic size.
            #[must_use]
            pub fn push(self, child: impl Widget + 'static) -> Self {
                self.push_sized(child, Sizing::shrink())
            }
            /// Appends a child with explicit flex or stack size rules. Grid cells use equal columns.
            #[must_use]
            pub fn push_sized(mut self, child: impl Widget + 'static, sizing: Sizing) -> Self {
                self.0.items.push(Item::new(child, sizing));
                self
            }
            /// Appends a child to a layout that is shown already, as a row to a list that grows. Keep
            /// the layout with [`shared`](crate::shared) for it.
            ///
            /// ```
            /// use rusty_gui::prelude::*;
            ///
            /// let list = shared(Column::new());
            /// list.borrow_mut().add(Checkbox::new("Bread"));
            /// list.borrow_mut().add(Checkbox::new("Milk"));
            /// list.borrow_mut().remove(0);
            /// assert_eq!(list.borrow().len(), 1);
            /// ```
            pub fn add(&mut self, child: impl Widget + 'static) {
                self.add_sized(child, Sizing::shrink());
            }
            /// [`Self::add`] with the size rules of [`Self::push_sized`].
            pub fn add_sized(&mut self, child: impl Widget + 'static, sizing: Sizing) {
                self.0.items.push(Item::new(child, sizing));
            }
            /// Takes the child at `index` out. The keyboard stays with the control that has it, if
            /// that is another one. Returns `false` if there is no such child.
            pub fn remove(&mut self, index: usize) -> bool {
                self.0.remove(index)
            }
            /// Takes all children out.
            pub fn clear(&mut self) {
                while self.remove(0) {}
            }
            /// How many children there are.
            #[must_use]
            pub fn len(&self) -> usize {
                self.0.items.len()
            }
            /// Whether there are no children.
            #[must_use]
            pub fn is_empty(&self) -> bool {
                self.0.items.is_empty()
            }
            /// Sets the gap in rows, columns and grids. Compact spacing retains its minimum, but
            /// zero in a row or a column joins the parts, as a page and the bar below it.
            #[must_use]
            pub fn with_gap(mut self, gap: f32) -> Self {
                self.0.gap = Some(gap.max(0.));
                self
            }
        }
        impl Widget for $name {
            fn id(&self) -> WidgetId {
                self.0.id()
            }

            fn wants_tick(&self) -> bool {
                self.0.wants_tick()
            }
            fn fills_width(&self) -> bool {
                self.0.fills_width()
            }
            fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
                self.0.measure(l, c)
            }
            fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
                self.0.layout(r, c)
            }
            fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
                self.0.paint(canvas, c)
            }
            fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
                self.0.handle_event(e, c)
            }
            fn handle_accessibility_action(
                &mut self,
                t: WidgetId,
                a: &AccessAction,
                c: &UiContext<'_>,
            ) -> EventResponse {
                self.0.handle_accessibility_action(t, a, c)
            }
            fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
                self.0.ime_cursor_rect(c)
            }
        }
    };
    ($name:ident,$doc:literal,$flow:expr) => {
        group!($name, $doc);
        impl $name {
            /// Creates an empty layout.
            pub fn new() -> Self {
                Self(Group::new($flow))
            }
        }
        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
    };
}
group!(
    WrapRow,
    "Rows of intrinsic-size children, breaking before an item that won't fit. Measure with the page width and room for all lines. Flex sizing is ignored.",
    Flow::Wrap(None)
);
impl WrapRow {
    /// Sets vertical spacing independently. Defaults to the horizontal gap.
    #[must_use]
    pub fn with_line_gap(mut self, gap: f32) -> Self {
        self.0.flow = Flow::Wrap(Some(gap.max(0.)));
        self
    }
}
group!(Row, "Horizontal flex layout.", Flow::Flex(Axis::Horizontal));
group!(Column, "Vertical flex layout.", Flow::Flex(Axis::Vertical));
impl Row {
    /// Where children lower than the row stand. They begin at its top unless told otherwise.
    /// `Alignment::Center` puts a name in the middle of the button beside it.
    #[must_use]
    pub fn with_align(mut self, align: Alignment) -> Self {
        self.0.align = align;
        self
    }
}
impl Column {
    /// Where children narrower than the column stand. They begin at its left edge unless told
    /// otherwise.
    #[must_use]
    pub fn with_align(mut self, align: Alignment) -> Self {
        self.0.align = align;
        self
    }
}
group!(Stack, "Overlapping layers, back to front.", Flow::Stack);
group!(
    Grid,
    "Grid of equal-width columns with intrinsic row heights."
);
impl Grid {
    /// Creates a grid with at least one column.
    pub fn new(columns: usize) -> Self {
        Self(Group::new(Flow::Grid(columns.max(1))))
    }
    /// Creates a grid with as many columns as fit when none is narrower than `least`. A phone gets
    /// more of them when it is turned on its side, and a tablet more than a phone. Meant for the
    /// blocks of a page, so 16 pixels stand between them unless `with_gap` says otherwise.
    pub fn fitting(least: f32) -> Self {
        Self(Group::new(Flow::Fit(least.max(1.))))
    }
}

/// Padded single-child layout.
pub struct Container<W> {
    /// Retained content.
    pub child: W,
    /// Padding, alignment and size limits.
    pub spec: ContainerSpec,
    fill: bool,
    surface: bool,
    bounds: Rect,
}
impl<W: Widget> Container<W> {
    /// Creates an unpadded container.
    pub fn new(child: W) -> Self {
        Self {
            child,
            spec: ContainerSpec::new(),
            fill: false,
            surface: false,
            bounds: Rect::ZERO,
        }
    }
    /// Draws the surface of a [`Card`](crate::Card) behind the content, to set apart what belongs
    /// together. Give it padding as well.
    #[must_use]
    pub fn with_surface(mut self) -> Self {
        self.surface = true;
        self
    }
    /// Gives the content all the room inside the padding, as a page or a field needs. Without it
    /// the content is as large as it wants to be. What the container asks for stays the same.
    #[must_use]
    pub fn with_fill(mut self) -> Self {
        self.fill = true;
        self
    }
    /// Sets content insets.
    #[must_use]
    pub fn with_padding(mut self, padding: Insets) -> Self {
        self.spec.padding = padding;
        self
    }
    /// Keeps the content no wider than this, in the middle of a wider window, so lines stay short
    /// enough to read.
    #[must_use]
    pub fn with_max_width(mut self, width: f32) -> Self {
        self.spec.max_width = Some(width.max(0.));
        self.spec.align_x = Alignment::Center;
        self
    }
    fn item(&self, size: Size, sizing: Sizing, c: &UiContext<'_>) -> ContainerChild {
        let mut inner = Limits::loose(size).pad(self.spec.padding);
        if let Some(width) = self.spec.max_width {
            inner = inner.max_width(width);
        }
        ContainerChild::new(self.child.id(), "", WidgetRole::Container)
            .with_sizing(sizing)
            .with_intrinsic(self.child.measure(Constraints::loose(inner.max), c))
    }
}
impl<W: Widget> Widget for Container<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }

    fn wants_tick(&self) -> bool {
        self.child.wants_tick()
    }
    fn fills_width(&self) -> bool {
        self.child.fills_width()
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        let size = Size::new(l.max_width, l.max_height);
        let item = self.item(size, Sizing::shrink(), c);
        l.constrain(
            measure_container(&self.spec, Limits::loose(size), Some(&item)).unwrap_or_default(),
        )
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let sizing = if self.fill {
            Sizing::fill()
        } else if self.child.fills_width() {
            Sizing::shrink().with_width(Length::Fill)
        } else {
            Sizing::shrink()
        };
        let child_rect = solve_container(
            self.id(),
            "Container",
            WidgetRole::Container,
            &self.spec,
            r,
            Some(&self.item(r.size(), sizing, c)),
        )
        .map_or(r, |o| o.child_rect);
        LayoutNode::new(self.id(), "Container", WidgetRole::Container, r)
            .with_children(vec![self.child.layout(child_rect, c)])
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        if self.surface {
            let t = c.theme;
            let radii = CornerRadii::all(t.radii.xl);
            canvas.fill_rounded_rect(self.bounds, radii, t.palette.surface);
            canvas.stroke_rounded_rect(self.bounds, radii, t.border_width(), t.palette.border);
        }
        self.child.paint(canvas, c)
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        self.child.handle_event(e, c)
    }
    fn handle_accessibility_action(
        &mut self,
        t: WidgetId,
        a: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        self.child.handle_accessibility_action(t, a, c)
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(c)
    }
}
/// Several pages of which one is shown, as under a row of tabs or beside a list of places.
///
/// A page that is not shown keeps its state and takes no part in layout, input or the tree for
/// screen readers. The shown one gets all the room, so put controls into a `Column` to keep them at
/// the top. Swiping from page to page is [`Pager`](crate::Pager), a page that opens over
/// another one is [`PageStack`](crate::PageStack).
///
/// ```
/// use rusty_gui::prelude::*;
///
/// let tabs = shared(Tabs::new(vec![
///     TabItem::new("books", "Books"),
///     TabItem::new("settings", "Settings"),
/// ]));
/// let pages = shared(
///     Pages::new()
///         .push("books", Text::new("Every book"))
///         .push("settings", Column::new().push(FormRow::new("Dark", Switch::new("")))),
/// );
/// let window = Column::new()
///     .push(tabs.clone())
///     .push_sized(pages.clone(), Sizing::fill());
/// let _screen = WindowRoot::new(window).on_event(move |_, _| {
///     if tabs.borrow_mut().take_changed() {
///         pages.borrow_mut().show(tabs.borrow().selected().unwrap_or_default());
///     }
/// });
/// ```
pub struct Pages {
    id: WidgetId,
    pages: Vec<(String, Box<dyn Widget>)>,
    shown: usize,
    /// The page that was shown last has to hear that the keyboard and the pointer left it.
    left: Option<usize>,
}
impl Default for Pages {
    fn default() -> Self {
        Self::new()
    }
}
impl Pages {
    /// Creates a place for pages. The first one is shown.
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            pages: vec![],
            shown: 0,
            left: None,
        }
    }
    /// Adds a page under the name that [`Self::show`] takes.
    #[must_use]
    pub fn push(mut self, id: impl Into<String>, page: impl Widget + 'static) -> Self {
        self.pages.push((id.into(), Box::new(page)));
        self
    }
    /// Shows the page `id`. Returns `false` if there is none, and what was shown stays.
    pub fn show(&mut self, id: &str) -> bool {
        let Some(place) = self.pages.iter().position(|(of, _)| of == id) else {
            return false;
        };
        if place != self.shown {
            self.left.get_or_insert(self.shown);
            self.shown = place;
        }
        true
    }
    /// The name of the page that is shown, or `None` without pages.
    pub fn shown(&self) -> Option<&str> {
        self.pages.get(self.shown).map(|(id, _)| id.as_str())
    }
    fn page(&self) -> Option<&dyn Widget> {
        self.pages.get(self.shown).map(|(_, page)| &**page)
    }
    fn page_mut(&mut self) -> Option<&mut Box<dyn Widget>> {
        self.pages.get_mut(self.shown).map(|(_, page)| page)
    }
    fn context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        let page = self.page().filter(|_| c.is_focused(self.id));
        UiContext {
            focused: page.map_or(c.focused, |page| Some(page.id())),
            ..*c
        }
    }
    fn leave(&mut self, c: &UiContext<'_>) {
        let left = self.left.take().and_then(|at| self.pages.get_mut(at));
        if let Some((_, page)) = left {
            let away = Point::new(-1., -1.);
            page.handle_event(&Event::FocusLost, c);
            page.handle_event(&Event::PointerMove(away), c);
        }
    }
}
impl Widget for Pages {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.page().is_some_and(Widget::wants_tick)
    }
    fn fills_width(&self) -> bool {
        self.page().is_some_and(Widget::fills_width)
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.page().and_then(Widget::tick_interval_ms)
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        self.page()
            .map_or(Size::ZERO, |page| page.measure(l, &self.context(c)))
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.leave(c);
        let ctx = self.context(c);
        let page = self.page_mut().map(|page| page.layout(r, &ctx));
        LayoutNode::new(self.id, "Pages", WidgetRole::Container, r)
            .with_children(page.into_iter().collect())
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        if let Some(page) = self.page() {
            page.paint(canvas, &self.context(c));
        }
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        self.leave(c);
        let ctx = self.context(c);
        self.page_mut()
            .map_or(EventResponse::IGNORED, |page| page.handle_event(e, &ctx))
    }
    fn handle_accessibility_action(
        &mut self,
        t: WidgetId,
        a: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        let ctx = self.context(c);
        self.page_mut().map_or(EventResponse::IGNORED, |page| {
            page.handle_accessibility_action(t, a, &ctx)
        })
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.page()?.ime_cursor_rect(&self.context(c))
    }
}
/// Switches between retained compact and wide subtrees at the layout breakpoint.
pub struct Responsive {
    id: WidgetId,
    views: [Box<dyn Widget>; 2],
    active: usize,
}
impl Responsive {
    /// Takes separate compact and wide views.
    pub fn new(compact: impl Widget + 'static, wide: impl Widget + 'static) -> Self {
        Self {
            id: WidgetId::next(),
            views: [Box::new(compact), Box::new(wide)],
            active: 0,
        }
    }
    fn index(width: f32) -> usize {
        usize::from(!Breakpoint::from_width(width).is_compact())
    }
    fn context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        if c.is_focused(self.id) {
            UiContext {
                focused: Some(self.views[self.active].id()),
                ..*c
            }
        } else {
            *c
        }
    }
}
impl Widget for Responsive {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn wants_tick(&self) -> bool {
        self.views[self.active].wants_tick()
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        self.views[Self::index(l.max_width)].measure(l, c)
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        let next = Self::index(r.width);
        if next != self.active {
            let ctx = self.context(c);
            self.views[self.active].handle_event(&Event::FocusLost, &ctx);
            self.active = next;
        }
        let ctx = self.context(c);
        LayoutNode::new(self.id, "Responsive", WidgetRole::Container, r)
            .with_children(vec![self.views[self.active].layout(r, &ctx)])
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        self.views[self.active].paint(canvas, &self.context(c))
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let ctx = self.context(c);
        self.views[self.active].handle_event(e, &ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        t: WidgetId,
        a: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        let ctx = self.context(c);
        self.views[self.active].handle_accessibility_action(t, a, &ctx)
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.views[self.active].ime_cursor_rect(&self.context(c))
    }
}
