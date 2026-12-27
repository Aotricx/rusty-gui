//! `FormRow`: a settings-style row whose visible label names the control beside it.
use super::copy_size;
use crate::{
    AccessAction, AccessRole, Canvas, Color, Constraints, Event, EventResponse, FontWeight,
    LayoutNode, LivePoliteness, MouseButton, Point, Rect, Semantics, Size, UiContext, Widget,
    WidgetId, WidgetRole, font, text::TextLayout, untrusted::display_text,
};

/// A label with an optional description, and the control they belong to.
///
/// The control sits at the trailing edge, or fills the line below in a narrow row. The label and
/// the description are elements of their own for probes and assistive technology, and the label
/// names the control, so the control needs no label of its own. The row passes input straight to
/// the control and shares its id. A click on the label counts as one on its text field, checkbox or
/// switch.
pub struct FormRow<W> {
    /// The control the label names.
    pub control: W,
    id: WidgetId,
    label: Copy,
    description: Option<Copy>,
    error: Option<Copy>,
    above: bool,
    /// The label, and the middle of the control a click on it means.
    link: Option<(Rect, Point)>,
}

/// A piece of wrapped text and where the last layout put it.
struct Copy {
    id: WidgetId,
    text: String,
    lines: Option<TextLayout>,
    at: Point,
}

impl Copy {
    fn new(text: &str) -> Self {
        Self {
            id: WidgetId::next(),
            text: display_text(text).into_owned(),
            lines: None,
            at: Point::ZERO,
        }
    }
    fn wrap(&self, style: (f32, FontWeight), width: f32) -> TextLayout {
        TextLayout::wrapped(&self.text, style.0, style.1, width.max(1.))
    }
    fn height(lines: &TextLayout) -> f32 {
        lines.lines.len() as f32 * font::line_height(lines.font_size)
    }
    /// Places the text at `at` and returns its element.
    fn place(
        &mut self,
        style: (f32, FontWeight),
        at: Point,
        width: f32,
        ink: Color,
        ctx: &UiContext<'_>,
    ) -> LayoutNode {
        let mut lines = self.wrap(style, width);
        let size = Size::new(lines.size.width.ceil().min(width), Self::height(&lines));
        // The row does not change sides, so its words stay where the row begins.
        lines.align_to(size.width);
        self.lines = Some(lines);
        self.at = at;
        let bounds = Rect::from_origin_size(at, size);
        LayoutNode::new(self.id, self.text.clone(), WidgetRole::Text, bounds).with_contrast(
            ink,
            ctx.theme.palette.bg,
            false,
        )
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ink: Color) {
        let Some(lines) = &self.lines else { return };
        let step = font::line_height(lines.font_size);
        for i in 0..lines.lines.len() {
            let at = Point::new(self.at.x, self.at.y + i as f32 * step);
            canvas.draw_text_line(lines, i, at, ink);
        }
    }
}

/// Where the parts of a row go, from its top left corner.
struct Plan {
    text_width: f32,
    text_height: f32,
    control: Rect,
    /// With what is wrong, which takes `error` at the end.
    height: f32,
    error: f32,
}

impl<W: Widget> FormRow<W> {
    /// Labels `control` with `label`.
    pub fn new(label: impl AsRef<str>, control: W) -> Self {
        Self {
            control,
            id: WidgetId::next(),
            label: Copy::new(label.as_ref()),
            description: None,
            error: None,
            above: false,
            link: None,
        }
    }

    /// `e` as the control gets it: what happens on the label happens on the control.
    fn linked(&self, e: &Event) -> Option<Event> {
        let (label, middle) = self.link?;
        let mut e = e.clone();
        match &mut e {
            Event::PointerMove(pos)
            | Event::PointerUp { pos, .. }
            | Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if label.contains_half_open(*pos) => *pos = middle,
            _ => return None,
        }
        Some(e)
    }

    /// Keeps the label above the control, which gets the whole width, as in a form that is filled
    /// in. Without it a control stands beside its label as long as there is room.
    #[must_use]
    pub fn with_label_above(mut self) -> Self {
        self.above = true;
        self
    }

    /// Explains the setting under its label.
    #[must_use]
    pub fn with_description(mut self, text: impl AsRef<str>) -> Self {
        let text = Some(text.as_ref()).filter(|t| !t.trim().is_empty());
        self.description = text.map(Copy::new);
        self
    }

    /// Says below the control what is wrong with it, or takes that away with an empty text. It is
    /// read aloud when it appears, and with the control from then on.
    ///
    /// The control keeps its look. A text field gets a red edge with
    /// [`TextBox::set_error`](crate::TextBox::set_error).
    pub fn set_error(&mut self, text: impl AsRef<str>) {
        let text = text.as_ref().trim();
        if self.error.as_ref().map_or("", |e| &e.text) != text {
            self.error = Some(text).filter(|t| !t.is_empty()).map(Copy::new);
        }
    }

    fn label_style(ctx: &UiContext<'_>) -> (f32, FontWeight) {
        (copy_size(ctx), FontWeight::Medium)
    }

    fn description_style(ctx: &UiContext<'_>) -> (f32, FontWeight) {
        let scale = &ctx.theme.type_scale;
        let size = if ctx.compact { scale.copy } else { scale.label };
        (size, FontWeight::Regular)
    }

    fn text_height(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        let label = Copy::height(&self.label.wrap(Self::label_style(ctx), width));
        self.description.as_ref().map_or(label, |text| {
            let lines = text.wrap(Self::description_style(ctx), width);
            label + ctx.theme.spacing.s0_5 + Copy::height(&lines)
        })
    }

    fn plan(&self, width: f32, ctx: &UiContext<'_>) -> Plan {
        let s = ctx.theme.spacing;
        let loose = Constraints::loose(Size::new(width, f32::INFINITY));
        let control = self.control.measure(loose, ctx);
        let (size, weight) = Self::label_style(ctx);
        let label = font::measure_text(&self.label.text, size, weight).width;
        let error = self.error.as_ref().map_or(0., |text| {
            s.s1 + Copy::height(&text.wrap(Self::description_style(ctx), width))
        });
        let beside = (width - control.width - s.s4).floor();
        // A label squeezed into a sliver reads worse than one above its control.
        if !self.above && beside >= label.min(s.s8 * 5.) {
            let text_height = self.text_height(beside, ctx);
            let height = text_height.max(control.height);
            let at = Point::new(width - control.width, (height - control.height) * 0.5);
            Plan {
                text_width: beside,
                text_height,
                control: Rect::from_origin_size(at, control),
                height: height + error,
                error,
            }
        } else {
            let text_height = self.text_height(width, ctx);
            let top = text_height + s.s1_5;
            let fill = Constraints {
                min_width: width,
                ..loose
            };
            let control = self.control.measure(fill, ctx);
            Plan {
                text_width: width,
                text_height,
                control: Rect::new(0., top, width, control.height),
                height: top + control.height + error,
                error,
            }
        }
    }
}

impl<W: Widget> Widget for FormRow<W> {
    fn id(&self) -> WidgetId {
        self.control.id()
    }

    fn wants_tick(&self) -> bool {
        self.control.wants_tick()
    }

    fn tick_interval_ms(&self) -> Option<f32> {
        self.control.tick_interval_ms()
    }

    fn measure(&self, l: Constraints, ctx: &UiContext<'_>) -> Size {
        let width = if l.max_width.is_finite() {
            l.max_width
        } else {
            let (size, weight) = Self::label_style(ctx);
            font::measure_text(&self.label.text, size, weight)
                .width
                .ceil()
                + ctx.theme.spacing.s4
                + self.control.measure(l, ctx).width
        };
        l.constrain(Size::new(width, self.plan(width, ctx).height))
    }

    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let plan = self.plan(r.width, ctx);
        let p = &ctx.theme.palette;
        let top = r.y + (r.height - plan.height).max(0.) * 0.5;
        let beside = plan.control.y < plan.text_height;
        let inset = if beside {
            (plan.height - plan.error - plan.text_height) * 0.5
        } else {
            0.
        };
        let at = Point::new(r.x, top + inset);
        let label = self
            .label
            .place(Self::label_style(ctx), at, plan.text_width, p.text, ctx);
        let below = label.bounds.bottom() + ctx.theme.spacing.s0_5;
        let area = label.bounds;
        let mut children = vec![label];
        if let Some(text) = &mut self.description {
            let style = Self::description_style(ctx);
            let at = Point::new(r.x, below);
            children.push(text.place(style, at, plan.text_width, p.muted, ctx));
        }
        if let Some(text) = &mut self.error {
            let at = Point::new(r.x, top + plan.height - plan.error + ctx.theme.spacing.s1);
            let style = Self::description_style(ctx);
            let node = text.place(style, at, r.width, p.danger, ctx);
            let alert = Semantics::new(AccessRole::Alert)
                .named(&text.text)
                .live(LivePoliteness::Assertive);
            children.push(node.with_semantics(alert));
        }
        let bounds = plan.control;
        let bounds = Rect::new(r.x + bounds.x, top + bounds.y, bounds.width, bounds.height);
        let mut control = self.control.layout(bounds, ctx).labelled_by(&children[0]);
        let said = [&self.error, &self.description].into_iter().flatten();
        let said: Vec<_> = said.map(|text| text.text.as_str()).collect();
        if !said.is_empty() {
            let said = said.join(" ");
            let node = match control.labelled_part() {
                Some(node) => node,
                None => &mut control,
            };
            let own = &mut node.semantics.get_or_insert_default().description;
            // A button is already described by the label.
            *own = Some(match own.take() {
                Some(own) if own == self.label.text => format!("{own}. {said}"),
                Some(own) => own,
                None => said,
            });
        }
        self.link = control.labelled_part().and_then(|node| {
            let role = node.semantics.as_ref()?.role?;
            let one_place = matches!(
                role,
                AccessRole::Checkbox | AccessRole::Switch | AccessRole::TextBox
            );
            one_place.then(|| (area, node.bounds.center()))
        });
        children.push(control);
        LayoutNode::new(self.id, "Form row", WidgetRole::Container, r).with_children(children)
    }

    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.label.paint(canvas, ctx.theme.palette.text);
        if let Some(text) = &self.description {
            text.paint(canvas, ctx.theme.palette.muted);
        }
        if let Some(text) = &self.error {
            text.paint(canvas, ctx.theme.palette.danger);
        }
        self.control.paint(canvas, ctx);
    }

    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match self.linked(e) {
            Some(linked) => EventResponse {
                cursor: None,
                ..self.control.handle_event(&linked, ctx)
            },
            None => self.control.handle_event(e, ctx),
        }
    }

    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.control
            .handle_accessibility_action(target, action, ctx)
    }

    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.control.ime_cursor_rect(ctx)
    }
}
