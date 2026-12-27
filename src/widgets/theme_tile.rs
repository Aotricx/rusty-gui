//! An individually keyed appearance choice with an independent favorite button.
use super::{Control, IconName, Tooltip, draw_icon, label};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Insets, Key, LayoutNode, Palette, Point, Rect, Semantics, Size,
    UiContext, Widget, WidgetId, WidgetRole, font, untrusted::display_text,
};

/// Host-owned changes requested by a [ThemeTile].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeTileAction {
    /// Select the given key.
    Select(String),
    /// Set the given key's favorite state.
    Favorite(String, bool),
}

/// Preview one appearance, or a light and dark pair. The surrounding
/// controls always use the application's current theme.
pub struct ThemeTile {
    id: WidgetId,
    key: String,
    name: String,
    preview: Palette,
    alternate: Option<Palette>,
    selected: bool,
    favorite: bool,
    controls: [Control; 2],
    focus: Option<usize>,
    hint: Tooltip,
    clipped: bool,
    pending: Option<ThemeTileAction>,
}
impl ThemeTile {
    /// A named preview. The key is returned verbatim.
    pub fn new(key: impl Into<String>, label: impl AsRef<str>, preview: Palette) -> Self {
        let label = display_text(label.as_ref()).into_owned();
        let name = if label.trim().is_empty() {
            "Untitled appearance".to_string()
        } else {
            label
        };
        let main = Control::new();
        let hint = Tooltip::new(&name).with_target(main.id);
        Self {
            id: WidgetId::next(),
            key: key.into(),
            name,
            preview,
            alternate: None,
            selected: false,
            favorite: false,
            controls: [main, Control::new()],
            focus: None,
            hint,
            clipped: false,
            pending: None,
        }
    }
    /// Adds a second palette to the same choice.
    #[must_use]
    pub fn with_alternate(mut self, palette: Palette) -> Self {
        self.alternate = Some(palette);
        self
    }
    /// Reflects the current application state without generating an action.
    pub fn set_flags(&mut self, selected: bool, favorite: bool) {
        self.selected = selected;
        self.favorite = favorite;
    }
    /// Takes the most recent request once. Apply it and call [Self::set_flags].
    pub fn take_action(&mut self) -> Option<ThemeTileAction> {
        self.pending.take()
    }
    fn activate(&mut self, i: usize) {
        self.pending = Some(if i == 0 {
            ThemeTileAction::Select(self.key.clone())
        } else {
            ThemeTileAction::Favorite(self.key.clone(), !self.favorite)
        });
    }
    fn local<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: self
                .focus
                .filter(|_| c.is_focused(self.id))
                .map(|i| self.controls[i].id),
            ..*c
        }
    }
    fn caption(&self, c: &UiContext<'_>) -> Rect {
        let s = c.theme.spacing;
        let r = self.controls[0].bounds;
        let h = c.control_height();
        Rect::new(
            r.x + s.s3,
            r.bottom() - h,
            (r.width - s.s6 - if self.selected { s.s6 } else { 0. }).max(0.),
            h,
        )
    }
    fn sample(
        canvas: &mut Canvas<'_>,
        r: Rect,
        radii: CornerRadii,
        p: &Palette,
        c: &UiContext<'_>,
    ) {
        if r.is_empty() {
            return;
        }
        let t = c.theme;
        let s = t.spacing;
        canvas.fill_rounded_rect(r, radii, p.surface_sunken);
        let dot = r.height.min(r.width) * 0.2;
        let center = Point::new(r.x + r.width * 0.28, r.center().y);
        canvas.fill_circle(center, dot, p.accent);
        let text = Rect::new(r.center().x - s.s1, r.y, r.width * 0.5, r.height);
        label(canvas, text, "Aa", t.type_scale.copy_lg, p.text, true);
    }
}
impl Widget for ThemeTile {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        let s = c.theme.spacing;
        l.constrain(Size::new(s.s8 * 8., c.control_height() * 2. + s.s5))
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        let t = c.theme;
        let s = t.spacing;
        let side = c.control_height();
        self.controls[1].bounds =
            Rect::new(r.right() - side, r.center().y - side * 0.5, side, side);
        self.controls[0].bounds =
            Rect::new(r.x, r.y, (r.width - side - s.touch_gap).max(0.), r.height);
        let mut node = LayoutNode::new(self.id, "Appearance", WidgetRole::Container, r);
        let favorite = format!("Favorite {}", self.name);
        for (i, (name, state)) in [(&self.name, self.selected), (&favorite, self.favorite)]
            .into_iter()
            .enumerate()
        {
            let button = &self.controls[i];
            node.children.push(
                LayoutNode::new(button.id, name, WidgetRole::Control, button.bounds)
                    .with_interactive(true)
                    .with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(name)
                            .pressed(state)
                            .with_actions(&[AccessActionKind::Focus, AccessActionKind::Press]),
                    )
                    .with_contrast(t.palette.text, t.palette.surface, false),
            );
        }
        let caption = self.caption(c);
        self.clipped = font::measure_text(&self.name, t.type_scale.copy, FontWeight::Medium).width
            > caption.width;
        if self.clipped {
            let ctx = self.local(c);
            let hint = self.hint.layout(self.controls[0].bounds, &ctx);
            if self.hint.is_visible() {
                node.children.push(hint);
            }
        }
        node
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let ctx = self.local(c);
        let t = c.theme;
        let s = t.spacing;
        let p = &t.palette;
        let main = &self.controls[0];
        let star = &self.controls[1];
        let r = main.bounds;
        let radii = CornerRadii::all(t.radii.lg);
        let fill = |control: &Control| {
            if control.pressed && control.hovered {
                p.press
            } else if control.hovered {
                p.hover
            } else {
                p.surface
            }
        };
        main.focus_shape(canvas, &ctx, radii);
        canvas.fill_rounded_rect(r, radii, fill(main));
        canvas.stroke_rounded_rect(
            r,
            radii,
            if self.selected {
                t.focus_width
            } else {
                t.border_width()
            },
            if self.selected {
                p.accent_ink
            } else {
                p.control_border(main.hovered)
            },
        );
        let caption = self.caption(c);
        label(
            canvas,
            caption,
            &self.name,
            t.type_scale.copy,
            p.text,
            false,
        );
        if self.selected {
            draw_icon(
                canvas,
                Rect::new(
                    r.right() - s.s3 - s.s5,
                    caption.center().y - s.s5 * 0.5,
                    s.s5,
                    s.s5,
                ),
                IconName::Check,
                t.focus_width,
                p.accent_ink,
            );
        }
        let mut sample =
            Rect::new(r.x, r.y, r.width, (caption.y - r.y).max(0.)).inset(Insets::all(s.s2));
        let inner = radii.inner(s.s2);
        if let Some(other) = &self.alternate {
            sample.width = ((sample.width - s.s1) * 0.5).max(0.);
            let right = Rect::new(sample.right() + s.s1, sample.y, sample.width, sample.height);
            Self::sample(canvas, right, inner, other, c);
        }
        Self::sample(canvas, sample, inner, &self.preview, c);
        star.focus(canvas, &ctx);
        let round = CornerRadii::all(t.radii.control());
        canvas.fill_rounded_rect(
            star.bounds,
            round,
            if self.favorite && !star.hovered {
                p.selected
            } else {
                fill(star)
            },
        );
        if self.favorite {
            canvas.stroke_rounded_rect(star.bounds, round, t.input_border_width(), p.text);
        }
        draw_icon(
            canvas,
            star.bounds
                .inset(Insets::all((star.bounds.width - s.s5) * 0.5)),
            IconName::Star,
            if self.favorite {
                t.focus_width
            } else {
                t.input_border_width()
            },
            p.text,
        );
        if self.clipped {
            self.hint.paint(canvas, &ctx);
        }
    }
    fn wants_tick(&self) -> bool {
        self.clipped && self.hint.wants_tick()
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if c.is_focused(self.id) {
                self.focus = crate::input::ring::next(2, self.focus, modifiers.shift, |_| true);
                return EventResponse {
                    handled: self.focus.is_some(),
                    request_focus: self.focus.is_some(),
                    release_focus: self.focus.is_none(),
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
        }
        let ctx = self.local(c);
        let mut result = if self.clipped {
            self.hint.handle_event(e, &ctx)
        } else {
            EventResponse::IGNORED
        };
        if matches!(e, Event::FocusLost) {
            self.focus = None;
        }
        for i in 0..2 {
            let (mut response, clicked) = self.controls[i].handle(e, &ctx);
            if response.request_focus {
                self.focus = Some(i);
            }
            response.release_focus = false;
            result = result.merge(response);
            if clicked {
                self.activate(i);
            }
        }
        result
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        a: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        let Some(i) = self.controls.iter().position(|button| button.id == target) else {
            return EventResponse::IGNORED;
        };
        match a {
            AccessAction::Press => self.activate(i),
            AccessAction::Focus => {}
            _ => return EventResponse::IGNORED,
        }
        self.focus = Some(i);
        EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
}
