//! The small field over the drawing: it finds text, takes a link and names a frame.

use super::super::editor::{Ask, Tool};
use super::DiagramEditor;
use crate::widgets::draw_icon;
use crate::{
    Canvas, CornerRadii, Event, EventResponse, FontWeight, IconButton, IconName, Key, LayoutNode,
    Point, Rect, TextBox, UiContext, Widget, WidgetId, WidgetRole,
};

/// The open field.
pub(super) struct Asking {
    what: Ask,
    field: TextBox,
    /// What was found, and which of it shows.
    found: Vec<String>,
    at: Option<usize>,
    buttons: Vec<(Press, IconButton)>,
    /// Where the pointer went down: on the field or on a button.
    held: Option<WidgetId>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    Previous,
    Next,
    Open,
    Close,
}

struct Places {
    panel: Rect,
    field: Rect,
    note: Rect,
    buttons: Vec<Rect>,
}

impl Asking {
    /// How far the search is, or what is wrong with the link.
    fn note(&self) -> String {
        match self.what {
            Ask::Find if self.field.value().trim().is_empty() => String::new(),
            Ask::Find if self.found.is_empty() => "Nothing found".into(),
            Ask::Find => format!("{} of {}", self.at.map_or(1, |i| i + 1), self.found.len()),
            Ask::Link if self.field.is_error() => "Not an address".into(),
            _ => String::new(),
        }
    }
}

fn moved(r: Rect, by: Rect) -> Rect {
    Rect::new(r.x + by.x, r.y + by.y, r.width, r.height)
}

/// Draws the mark of a shape with a link, for a drawing outside of the editor.
pub fn paint_link_mark(canvas: &mut Canvas<'_>, mark: Rect, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    canvas.fill_rounded_rect(
        mark,
        CornerRadii::all(t.radii.sm),
        t.palette.surface_overlay,
    );
    let icon = IconName::ExternalLink;
    draw_icon(canvas, mark.inflate(-2.), icon, 1.8, t.palette.accent);
}

/// Says beside the mark under the pointer where it leads, inside of `within`. What lies in a
/// drawing may come from anybody.
pub fn paint_link_address(
    canvas: &mut Canvas<'_>,
    within: Rect,
    mark: Rect,
    to: &str,
    ctx: &UiContext<'_>,
) {
    let t = ctx.theme;
    let b = within;
    let size = t.type_scale.label;
    let room = (b.width - 4. * t.spacing.s2).clamp(0., 420.);
    let shown = crate::untrusted::display_text(to);
    let mut line = crate::Text::new(shown).with_font_size(size).ellipsis(true);
    let wide = line
        .measure(crate::Constraints::loose(crate::Size::new(room, 100.)), ctx)
        .width
        .min(room);
    let (w, h) = (
        wide + 2. * t.spacing.s2,
        crate::font::line_height(size) + 2. * t.spacing.s1,
    );
    let x = (mark.right() - w / 2.).min(b.right() - t.spacing.s2 - w);
    let x = x.max(b.x + t.spacing.s2);
    let y = mark.y - t.spacing.s1 - h;
    let y = if y < b.y {
        mark.bottom() + t.spacing.s1
    } else {
        y
    };
    let r = Rect::new(x, y, w, h);
    let radius = CornerRadii::all(t.radii.sm);
    canvas.draw_elevation_shadow(r, radius, 2, t.mode);
    canvas.fill_rounded_rect(r, radius, t.palette.surface_overlay);
    canvas.stroke_rounded_rect(r, radius, 1., t.palette.border);
    let inner = Rect::new(
        r.x + t.spacing.s2,
        r.y + t.spacing.s1,
        wide,
        h - 2. * t.spacing.s1,
    );
    line.layout(inner, ctx);
    line.paint(canvas, ctx);
}

impl DiagramEditor {
    /// Opens the field to search the drawing, as Cmd or Ctrl and F do.
    pub fn open_search(&mut self) {
        self.ask(Ask::Find);
    }
    /// Opens the field for the link of the selected shape, as Cmd or Ctrl and K do.
    pub fn open_link_field(&mut self) {
        self.ask(Ask::Link);
    }
    /// Whether the field for searching, a link or a name is open.
    pub fn is_asking(&self) -> bool {
        self.over.asking.is_some()
    }
    /// Whether what is typed belongs to an open field or the color picker, not to a shortcut.
    pub fn takes_typing(&self) -> bool {
        self.is_asking() || self.over.picking.is_some()
    }
    /// Whether Escape still ends something in here. A dialog around the editor closes on
    /// Escape only when this is false.
    pub fn takes_escape(&self) -> bool {
        let state = self.state();
        self.takes_typing()
            || self.over.menu.is_some()
            || self.focus.is_some()
            || state.cropping().is_some()
            || state.editing_text().is_some()
            || state.tool() != Tool::Select
            || !state.selection().is_empty()
    }
    /// Takes the keyboard from the buttons back to the drawing.
    pub fn leave_buttons(&mut self) {
        self.focus = None;
    }
    pub(super) fn ask(&mut self, what: Ask) {
        let st = self.state();
        let (label, hint, value) = match &what {
            Ask::Find => ("Find in the drawing", "Find text", String::new()),
            Ask::Link => {
                if st.selection().is_empty() {
                    return;
                }
                let now = st.link().unwrap_or_default().to_owned();
                ("Link of the shape", "example.com/page", now)
            }
            Ask::Name(id) => {
                let Some(name) = st.frame_name(id) else {
                    return;
                };
                ("Name of the frame", "Frame", name.to_owned())
            }
        };
        let button = |press, icon, label: &str| (press, IconButton::new(icon, label));
        let mut buttons = Vec::new();
        match what {
            Ask::Find => {
                buttons.push(button(
                    Press::Previous,
                    IconName::ChevronUp,
                    "Previous match",
                ));
                buttons.push(button(Press::Next, IconName::ChevronDown, "Next match"));
            }
            Ask::Link if !value.is_empty() => {
                buttons.push(button(Press::Open, IconName::ExternalLink, "Open the link"));
            }
            _ => {}
        }
        buttons.push(button(Press::Close, IconName::Close, "Close"));
        let mut field = TextBox::new()
            .with_label(label)
            .with_placeholder(hint)
            .with_value(value);
        field.select_all();
        self.focus = None;
        self.over.asking = Some(Asking {
            what,
            field,
            found: Vec::new(),
            at: None,
            buttons,
            held: None,
        });
    }
    /// Opens the field when the drawing asked for it.
    pub(super) fn ask_next(&mut self) {
        if let Some(what) = self.state_mut().take_ask() {
            self.ask(what);
        }
    }
    fn ask_places(&self, ctx: &UiContext<'_>) -> Option<Places> {
        let a = self.over.asking.as_ref()?;
        let t = ctx.theme;
        let (pad, gap, margin) = (t.spacing.s2, t.spacing.s1, t.spacing.s2);
        let b = self.bounds;
        let tools = self.chrome(ctx).into_iter().find(|p| p.name == "Tools");
        let top = tools.map_or(b.y, |p| p.rect.bottom()) + margin;
        let h = ctx.control_height();
        let count = a.buttons.len() as f32;
        // The count keeps its room, so the buttons stay under the pointer while it changes.
        let note = match a.what {
            Ask::Find => "Nothing found".into(),
            _ => a.note(),
        };
        let note = if note.is_empty() {
            0.
        } else {
            let size = t.type_scale.label;
            crate::font::measure_text(&note, size, FontWeight::Regular).width + 2. * gap
        };
        let rest = note + count * (h + gap) + 2. * pad;
        let width = (rest + 240.).min(b.width - 2. * margin);
        let panel = Rect::new(b.x + (b.width - width) / 2., top, width, h + 2. * pad);
        let y = panel.y + pad;
        let field = Rect::new(panel.x + pad, y, (width - rest).max(0.), h);
        let note = Rect::new(field.right() + gap, y, (note - 2. * gap).max(0.), h);
        let mut x = panel.right() - pad - count * (h + gap) + gap;
        let mut buttons = Vec::new();
        for _ in &a.buttons {
            buttons.push(Rect::new(x, y, h, h));
            x += h + gap;
        }
        Some(Places {
            panel,
            field,
            note,
            buttons,
        })
    }
    pub(super) fn layout_ask(&mut self, ctx: &UiContext<'_>) -> Option<LayoutNode> {
        let p = self.ask_places(ctx)?;
        let id = self.id;
        let focused = ctx.is_focused(id);
        let a = self.over.asking.as_mut()?;
        let label = match a.what {
            Ask::Find => "Search",
            Ask::Link => "Link",
            Ask::Name(_) => "Name",
        };
        let mut node = LayoutNode::new(id, label, WidgetRole::Overlay, p.panel);
        let c = UiContext {
            focused: focused.then_some(a.field.id()),
            ..*ctx
        };
        node.children.push(a.field.layout(p.field, &c));
        let note = a.note();
        if !note.is_empty() {
            node.children
                .push(LayoutNode::new(id, note, WidgetRole::Text, p.note).with_interactive(false));
        }
        for ((_, button), place) in a.buttons.iter_mut().zip(&p.buttons) {
            node.children.push(button.layout(*place, &c));
        }
        Some(node)
    }
    pub(super) fn paint_ask(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (Some(a), Some(p)) = (&self.over.asking, self.ask_places(ctx)) else {
            return;
        };
        let t = ctx.theme;
        let radius = CornerRadii::all(t.radii.lg);
        canvas.draw_elevation_shadow(p.panel, radius, 2, t.mode);
        canvas.fill_rounded_rect(p.panel, radius, t.palette.surface_overlay);
        canvas.stroke_rounded_rect(p.panel, radius, 1., t.palette.border);
        let c = self.focused_on(&a.field, ctx);
        a.field.paint(canvas, &c);
        let ink = if a.field.is_error() {
            t.palette.danger
        } else {
            t.palette.muted
        };
        let size = t.type_scale.label;
        let line = crate::font::line_height(size);
        canvas.draw_text(
            &a.note(),
            Point::new(p.note.x, p.note.y + (p.note.height - line) / 2.),
            size,
            FontWeight::Regular,
            ink,
        );
        for (_, button) in &a.buttons {
            button.paint(canvas, &c);
        }
    }
    /// The marks of the shapes with a link.
    pub(super) fn paint_links(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        for (r, _) in self.state().links() {
            paint_link_mark(canvas, moved(r, self.bounds), ctx);
        }
    }
    /// Remembers the mark under the pointer. What lies in a drawing may come from anybody, so
    /// it says where it leads before it is pressed.
    pub(super) fn rest_on_link(&mut self, pos: Point, ctx: &UiContext<'_>) {
        let b = self.bounds;
        let found = if ctx.compact || Self::over_chrome(&self.chrome(ctx), pos) {
            None
        } else {
            let at = Point::new(pos.x - b.x, pos.y - b.y);
            let mut marks = self.state().links().into_iter().rev();
            marks.find(|(r, _)| r.contains_half_open(at))
        };
        if found != self.over.link {
            self.over.link = found;
            self.over.link_moved = true;
        }
    }
    pub(super) fn paint_address(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let Some((mark, to)) = &self.over.link else {
            return;
        };
        let mark = moved(*mark, self.bounds);
        paint_link_address(canvas, self.bounds, mark, to, ctx);
    }
    pub(super) fn ask_caret(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let a = self.over.asking.as_ref()?;
        a.field.ime_cursor_rect(&self.focused_on(&a.field, ctx))
    }

    /// Takes what was typed. `false` when it cannot be used.
    fn ask_done(&mut self) -> bool {
        let Some(a) = &mut self.over.asking else {
            return true;
        };
        let value = a.field.value().to_owned();
        let what = a.what.clone();
        let done = match what {
            Ask::Find => true,
            Ask::Link => self.canvas.state_mut().set_link(&value),
            Ask::Name(id) => {
                self.canvas.state_mut().name_frame(&id, &value);
                true
            }
        };
        if let Some(a) = self.over.asking.as_mut().filter(|_| !done) {
            a.field.set_error(true);
        }
        if done {
            self.over.asking = None;
        }
        self.gather();
        done
    }
    /// Searches anew, or goes to the next or the previous match.
    fn search(&mut self, step: Option<bool>) {
        let Some(a) = &mut self.over.asking else {
            return;
        };
        if step.is_none() {
            a.found = self.canvas.state().find(a.field.value());
            a.at = None;
        }
        let n = a.found.len();
        a.at = match (n, a.at, step) {
            (0, ..) => None,
            (_, None, Some(false)) => Some(n - 1),
            (_, None, _) => Some(0),
            (_, Some(i), Some(false)) => Some((i + n - 1) % n),
            (_, Some(i), _) => Some((i + 1) % n),
        };
        if let Some(id) = a.at.and_then(|i| a.found.get(i)).cloned() {
            self.canvas.state_mut().show(&id);
        }
        self.gather();
    }
    fn press_ask(&mut self, press: Press) {
        match press {
            Press::Previous => self.search(Some(false)),
            Press::Next => self.search(Some(true)),
            Press::Open => {
                self.canvas.state_mut().open_link();
                self.over.asking = None;
                self.gather();
            }
            Press::Close => self.over.asking = None,
        }
    }
    /// Lets the open field take the event. `None` leaves it to the drawing.
    pub(super) fn ask_event(
        &mut self,
        event: &Event,
        ctx: &UiContext<'_>,
    ) -> Option<EventResponse> {
        let places = self.ask_places(ctx)?;
        match event {
            Event::PointerDown { pos, .. } if !places.panel.contains_half_open(*pos) => {
                // A name and a link are kept. Pressing beside the search goes on drawing.
                self.ask_done();
                self.over.asking = None;
                return None;
            }
            Event::KeyDown {
                key: Key::Escape, ..
            } => {
                self.over.asking = None;
                return Some(EventResponse::HANDLED_REPAINT);
            }
            Event::KeyDown {
                key: Key::Enter,
                modifiers,
                ..
            } => {
                let find = self
                    .over
                    .asking
                    .as_ref()
                    .is_some_and(|a| a.what == Ask::Find);
                if find {
                    self.search(Some(!modifiers.shift));
                } else {
                    self.ask_done();
                }
                return Some(EventResponse::HANDLED_REPAINT);
            }
            // Tab goes nowhere else while the field is open.
            Event::KeyDown { key: Key::Tab, .. } => return Some(EventResponse::HANDLED_REPAINT),
            _ => {}
        }
        let a = self.over.asking.as_mut()?;
        let c = UiContext {
            focused: ctx.is_focused(self.id).then_some(a.field.id()),
            ..*ctx
        };
        let before = a.field.value().to_owned();
        let mut out = EventResponse::IGNORED;
        let mut pressed = None;
        let pos = match event {
            Event::PointerDown { pos, .. }
            | Event::PointerMove(pos)
            | Event::PointerUp { pos, .. }
            | Event::MultiClick { pos, .. }
            | Event::Scroll { pos, .. }
            | Event::ContextMenu { pos } => Some(*pos),
            _ => None,
        };
        if let Event::PointerDown { pos, .. } = event {
            let on = |r: &Rect| r.contains_half_open(*pos);
            let button = places.buttons.iter().position(on);
            a.held = match button {
                Some(i) => a.buttons.get(i).map(|(_, b)| b.id()),
                None => on(&places.field).then_some(a.field.id()),
            };
        }
        match pos {
            Some(p) => {
                let mine = a.held.is_some() || places.panel.contains_half_open(p);
                if !mine {
                    return None;
                }
                for (press, button) in &mut a.buttons {
                    let r = button.handle_event(event, &c);
                    out.needs_repaint |= r.needs_repaint;
                    if button.was_clicked() {
                        pressed = Some(*press);
                    }
                }
                if a.held.is_none() || a.held == Some(a.field.id()) {
                    out = merge(out, a.field.handle_event(event, &c));
                }
                if matches!(event, Event::PointerUp { .. }) {
                    a.held = None;
                }
                out.handled = true;
            }
            None => {
                out = a.field.handle_event(event, &c);
                if matches!(
                    event,
                    Event::Tick { .. } | Event::Resize(_) | Event::FocusLost | Event::FocusGained
                ) {
                    // The drawing has its own clock.
                    return None;
                }
                out.handled = true;
            }
        }
        if a.field.value() != before {
            a.field.set_error(false);
            if a.what == Ask::Find {
                self.search(None);
            }
        }
        if let Some(press) = pressed {
            self.press_ask(press);
        }
        out.needs_repaint = true;
        out.request_focus |= matches!(event, Event::PointerDown { .. });
        Some(out)
    }
}

fn merge(a: EventResponse, b: EventResponse) -> EventResponse {
    EventResponse {
        handled: a.handled || b.handled,
        needs_repaint: a.needs_repaint || b.needs_repaint,
        ..b
    }
}
