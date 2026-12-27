//! What opens over the drawing: the menu, the color picker and the names of the buttons.

use super::super::editor::{Align, ArrowKind, Ask, DiagramState, StyleProp, ZOrder};
use super::super::fonts::DiagramFont;
use super::super::render::parse_color;
use super::{Action, DiagramEditor, Item, line_path};
use crate::graphics::{Fill, Frame, PathBuilder, Stroke};
use crate::{
    Canvas, Color, ColorPicker, Constraints, CornerRadii, Event, EventResponse, FontWeight, Key,
    LayoutNode, MenuItem, MouseButton, Point, Rect, Size, UiContext, Widget, WidgetRole,
    widgets::{ContextMenu, Space},
};

/// How long the pointer rests on a button until its name shows.
const TIP_MS: f32 = 500.;

/// What a freely chosen color is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Paint {
    Stroke,
    Fill,
    Canvas,
}

/// What a button shows, beside the plain signs.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Sign {
    Font(DiagramFont),
    /// Lines of text at the left, in the middle or at the right.
    Lines(u8),
    /// A line of text at the top, in the middle or at the bottom of a shape.
    Level(u8),
    Arrow(ArrowKind),
    Head {
        kind: Option<&'static str>,
        start: bool,
    },
    LineUp(Align),
    /// The same room between shapes, side by side or one below the other.
    Spread(bool),
    /// Left to right, or top to bottom.
    Mirror(bool),
    Lock,
    /// Any color, with the one in use.
    Any(String),
}

/// The arrowheads a person can choose, with their names.
pub(super) const HEADS: [(Option<&str>, &str); 6] = [
    (None, "nothing"),
    (Some("arrow"), "arrow"),
    (Some("triangle"), "triangle"),
    (Some("circle"), "circle"),
    (Some("diamond"), "diamond"),
    (Some("bar"), "bar"),
];

/// The open color picker.
pub(super) struct Picking {
    paint: Paint,
    picker: ColorPicker,
    dragging: bool,
}

/// What lies over the drawing besides its panels.
#[derive(Default)]
pub(super) struct Over {
    pub(super) menu: Option<ContextMenu<Space>>,
    /// What the menu was opened on: shapes that are locked.
    locked: Option<Vec<String>>,
    /// Where it was opened.
    at: Point,
    pub(super) picking: Option<Picking>,
    /// How long the pointer rested on a button.
    rested: f32,
    pub(super) asking: Option<super::ask::Asking>,
    /// The mark under the pointer, with where it leads.
    pub(super) link: Option<(Rect, String)>,
    pub(super) link_moved: bool,
}

fn command(id: &str, label: &str, keys: &str, enabled: bool) -> MenuItem {
    let main = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    MenuItem::Action {
        id: id.into(),
        label: label.into(),
        shortcut_hint: (!keys.is_empty()).then(|| keys.replace("Mod", main)),
        danger: matches!(id, "delete" | "clear"),
        disabled: !enabled,
    }
}

impl DiagramEditor {
    fn menu_items(&self) -> Vec<MenuItem> {
        let st = self.state();
        if self.over.locked.is_some() {
            return vec![command("unlock", "Unlock", "", true)];
        }
        let mut out = Vec::new();
        if st.selection().is_empty() {
            let any = st.scene().visible().next().is_some();
            out.push(command("paste", "Paste", "Mod+V", true));
            out.push(command("all", "Select everything", "Mod+A", any));
            out.push(command("fit", "Show the whole drawing", "", any));
            out.push(MenuItem::Separator);
            let grid = if st.grid().is_some() {
                "Hide the grid"
            } else {
                "Show the grid"
            };
            out.push(command("grid", grid, "Mod+'", true));
            let snap = if st.snaps_to_objects() {
                "Do not snap to shapes"
            } else {
                "Snap to shapes"
            };
            out.push(command("snap", snap, "", true));
            out.push(command("canvas", "Canvas color…", "", true));
            if st.has_locked() {
                out.push(command("unlock", "Unlock everything", "", true));
            }
            out.push(command("find", "Find text…", "Mod+F", any));
            out.push(MenuItem::Separator);
            out.push(command("clear", "Clear the canvas", "", any));
            return out;
        }
        let frames = st.selection().iter().any(|id| st.frame_name(id).is_some());
        let grouped = st
            .selection()
            .iter()
            .filter_map(|id| st.scene().element(id))
            .any(|e| !e.group_ids.is_empty());
        out.push(command("cut", "Cut", "Mod+X", true));
        out.push(command("copy", "Copy", "Mod+C", true));
        out.push(command("paste", "Paste", "Mod+V", true));
        out.push(command("duplicate", "Duplicate", "Mod+D", true));
        out.push(MenuItem::Separator);
        out.push(command("copy-style", "Copy look", "Mod+Alt+C", true));
        let copied = st.has_copied_style();
        out.push(command("paste-style", "Paste look", "Mod+Alt+V", copied));
        out.push(MenuItem::Separator);
        if st.arrangeable() > 1 {
            out.push(command("group", "Group", "Mod+G", true));
        }
        if grouped {
            out.push(command("ungroup", "Ungroup", "Mod+Shift+G", true));
        }
        if st.can_crop() {
            out.push(command("crop", "Crop", "Enter", true));
            if st.is_cropped() {
                out.push(command("uncrop", "Show the whole picture", "", true));
            }
        }
        if st.frames_selected() {
            if st.selection().len() == 1 {
                out.push(command("name", "Rename the frame…", "Enter", true));
            }
            out.push(command("unframe", "Take the frame away", "", true));
        } else if !frames {
            out.push(command("frame", "Put in a frame", "", true));
        }
        out.push(command("link", "Link…", "Mod+K", true));
        if st.link().is_some() {
            out.push(command("open-link", "Open the link", "", true));
        }
        out.push(MenuItem::Separator);
        out.push(command("front", "Bring to front", "", true));
        out.push(command("back", "Send to back", "", true));
        if !st.frames_selected() {
            out.push(command("mirror", "Flip left to right", "Shift+H", true));
            out.push(command(
                "mirror-down",
                "Flip top to bottom",
                "Shift+V",
                true,
            ));
        }
        out.push(command("lock", "Lock", "Mod+Shift+L", true));
        out.push(MenuItem::Separator);
        out.push(command("delete", "Delete", "", true));
        out
    }

    /// Opens the menu of what is at `at` of the window, or of the selection.
    pub(super) fn open_menu(&mut self, at: Option<Point>, ctx: &UiContext<'_>) -> bool {
        let inside = |p: Point| Point::new(p.x - self.bounds.x, p.y - self.bounds.y);
        let point = at.map(inside);
        if self.state().editing_text().is_some() {
            return false;
        }
        self.over.locked = point.and_then(|p| self.state().locked_at(self.state().to_scene(p)));
        if let Some(p) = point.filter(|_| self.over.locked.is_none()) {
            self.state_mut().point_at(p);
        }
        let place = at.unwrap_or_else(|| self.selection_middle());
        self.over.at = place;
        self.over.picking = None;
        let mut items = self.menu_items();
        if ctx.compact {
            // What the panel has too is left out, so the menu fits on a phone.
            let panel = ["front", "back", "mirror", "mirror-down", "lock"];
            items.retain(
                |i| !matches!(i, MenuItem::Action { id, .. } if panel.contains(&id.as_str())),
            );
            items.dedup_by(|a, b| matches!((a, b), (MenuItem::Separator, MenuItem::Separator)));
            // And it has no such keys.
            for item in &mut items {
                if let MenuItem::Action { shortcut_hint, .. } = item {
                    *shortcut_hint = None;
                }
            }
        }
        let mut menu = ContextMenu::new(Space::fixed(0., 0.), items);
        menu.set_viewport(self.bounds);
        menu.open_beside(
            Rect::new(place.x, place.y, 0., 0.),
            &self.focused_on(&menu, ctx),
        );
        let open = menu.is_open();
        self.over.menu = open.then_some(menu);
        open
    }
    fn selection_middle(&self) -> Point {
        let b = self.bounds;
        match self.state().selection_bounds() {
            Some((x0, y0, x1, y1)) => {
                let p = self.state().to_screen(((x0 + x1) / 2., (y0 + y1) / 2.));
                Point::new(
                    (b.x + p.x).clamp(b.x, b.right()),
                    (b.y + p.y).clamp(b.y, b.bottom()),
                )
            }
            None => b.center(),
        }
    }
    /// Children over the drawing have the focus while they are open.
    pub(super) fn focused_on<'a>(&self, w: &dyn Widget, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: ctx.is_focused(self.id()).then_some(w.id()),
            ..*ctx
        }
    }
    fn run(&mut self, id: &str) {
        let locked = self.over.locked.take();
        let s = self.canvas.state_mut();
        match id {
            "unlock" => s.unlock(locked),
            "paste" => s.paste(),
            "all" => s.select_all(),
            "fit" => s.zoom_to_fit_all(),
            "grid" => s.toggle_grid(),
            "snap" => s.set_snap_to_objects(!s.snaps_to_objects()),
            "canvas" => self.pick(Paint::Canvas),
            "clear" => s.clear(),
            "cut" => {
                if s.copy_selection() {
                    s.delete_selection();
                }
            }
            "copy" => {
                s.copy_selection();
            }
            "duplicate" => s.duplicate(),
            "copy-style" => s.copy_style(),
            "paste-style" => s.paste_style(),
            "group" => s.group(),
            "ungroup" => s.ungroup(),
            "front" => s.reorder(ZOrder::Front),
            "back" => s.reorder(ZOrder::Back),
            "mirror" => s.flip(true),
            "mirror-down" => s.flip(false),
            "crop" => {
                s.begin_crop();
            }
            "uncrop" => s.uncrop(),
            "frame" => s.frame_selection(),
            "unframe" => s.remove_frames(),
            "name" => {
                if let Some(id) = s.selection().first().cloned() {
                    self.ask(Ask::Name(id));
                }
            }
            "link" => self.ask(Ask::Link),
            "open-link" => s.open_link(),
            "find" => self.ask(Ask::Find),
            "lock" => s.lock_selection(),
            "delete" => s.delete_selection(),
            _ => {}
        }
        self.gather();
    }
    /// Opens the picker for any color.
    pub(super) fn pick(&mut self, paint: Paint) {
        let style = super::current_style(self.state());
        let (now, label) = match paint {
            Paint::Stroke => (style.stroke_color, "Stroke color"),
            Paint::Fill => (style.background_color, "Background color"),
            Paint::Canvas => {
                let app = &self.state().scene().app_state;
                (app.view_background_color.clone(), "Canvas color")
            }
        };
        let now = parse_color(&now);
        // Nothing yet: a color to start from.
        let now = if now.a == 0 {
            Color::rgb(165, 216, 255)
        } else {
            now
        };
        self.over.picking = Some(Picking {
            paint,
            picker: ColorPicker::new(now).with_label(label),
            dragging: false,
        });
    }
    fn picker_place(&self, ctx: &UiContext<'_>) -> Option<(Rect, f32)> {
        let p = self.over.picking.as_ref()?;
        let t = ctx.theme;
        let (pad, margin) = (t.spacing.s3, t.spacing.s2);
        let b = self.bounds;
        let room = Constraints::loose(Size::new(
            (b.width - 2. * (margin + pad)).clamp(0., 280.),
            (b.height - 2. * (margin + pad)).max(0.),
        ));
        let size = p.picker.measure(room, ctx);
        let (w, h) = (size.width + 2. * pad, size.height + 2. * pad);
        let panel = self
            .chrome(ctx)
            .into_iter()
            .find(|p| p.name == "Properties")
            .filter(|_| !ctx.compact);
        let place = match panel.map(|p| p.rect) {
            Some(r) if r.right() + margin + w <= b.right() - margin => Rect::new(
                r.right() + margin,
                r.y.min(b.bottom() - margin - h).max(b.y + margin),
                w,
                h,
            ),
            // In reach of a thumb, over everything else.
            _ => Rect::new(b.x + (b.width - w) / 2., b.bottom() - margin - h, w, h),
        };
        Some((place, pad))
    }
    pub(super) fn layout_over(&mut self, ctx: &UiContext<'_>) -> Vec<LayoutNode> {
        let mut out: Vec<LayoutNode> = self.layout_ask(ctx).into_iter().collect();
        if let Some((place, pad)) = self.picker_place(ctx) {
            let inner = Rect::new(
                place.x + pad,
                place.y + pad,
                place.width - 2. * pad,
                place.height - 2. * pad,
            );
            if let Some(p) = &mut self.over.picking {
                let mut node = LayoutNode::new(self.id, "Colors", WidgetRole::Overlay, place);
                node.children.push(p.picker.layout(inner, ctx));
                out.push(node);
            }
        }
        if let Some(mut menu) = self.over.menu.take() {
            let place = Rect::new(self.over.at.x, self.over.at.y, 0., 0.);
            let c = self.focused_on(&menu, ctx);
            menu.set_viewport(self.bounds);
            out.extend(menu.layout(place, &c).children);
            self.over.menu = Some(menu);
        }
        out
    }
    pub(super) fn paint_over(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        self.paint_address(canvas, ctx);
        self.paint_ask(canvas, ctx);
        if let (Some(p), Some((place, _))) = (&self.over.picking, self.picker_place(ctx)) {
            let radius = CornerRadii::all(t.radii.lg);
            canvas.draw_elevation_shadow(place, radius, 2, t.mode);
            canvas.fill_rounded_rect(place, radius, t.palette.surface_overlay);
            canvas.stroke_rounded_rect(place, radius, 1., t.palette.border);
            p.picker.paint(canvas, &self.focused_on(&p.picker, ctx));
        }
        if let Some(menu) = &self.over.menu {
            menu.paint(canvas, &self.focused_on(menu, ctx));
        } else if self.over.rested >= TIP_MS && self.over.picking.is_none() {
            self.paint_tip(canvas, ctx);
        }
    }
    /// The name of the button the pointer rests on.
    fn paint_tip(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        // Fingers do not rest on anything.
        if ctx.compact {
            return;
        }
        let t = ctx.theme;
        let panels = self.chrome(ctx);
        let found = panels.iter().find_map(|p| {
            let on = |i: &&Item| i.shown && Some(&i.action) == self.hover.as_ref();
            Some((p, p.items.iter().find(on)?))
        });
        let Some((panel, item)) = found else { return };
        let size = t.type_scale.label;
        let text = crate::font::measure_text(&item.label, size, FontWeight::Medium);
        let (w, h) = (
            text.width + 2. * t.spacing.s2,
            text.height + 2. * t.spacing.s1,
        );
        let gap = t.spacing.s1_5;
        let c = item.rect.center();
        let (x, y) = match panel.name {
            "Properties" => (panel.rect.right() + gap, c.y - h / 2.),
            "Tools" => (c.x - w / 2., panel.rect.bottom() + gap),
            _ => (c.x - w / 2., panel.rect.y - gap - h),
        };
        let b = self.bounds;
        let x = x.min(b.right() - gap - w).max(b.x + gap);
        let r = Rect::new(x, y, w, h);
        let radius = CornerRadii::all(t.radii.sm);
        canvas.draw_elevation_shadow(r, radius, 2, t.mode);
        canvas.fill_rounded_rect(r, radius, t.palette.surface_overlay);
        canvas.stroke_rounded_rect(r, radius, 1., t.palette.border);
        canvas.draw_text(
            &item.label,
            Point::new(r.x + t.spacing.s2, r.y + t.spacing.s1),
            size,
            FontWeight::Medium,
            t.palette.text,
        );
    }

    /// Lets what is open take the event. `None` leaves it to the drawing.
    pub(super) fn over_event(
        &mut self,
        event: &Event,
        ctx: &UiContext<'_>,
    ) -> Option<EventResponse> {
        match event {
            Event::PointerDown { .. } | Event::KeyDown { .. } | Event::Scroll { .. } => {
                self.over.rested = 0.;
            }
            _ => {}
        }
        if let Some(mut menu) = self.over.menu.take() {
            let mut r = menu.handle_event(event, &self.focused_on(&menu, ctx));
            let chosen = menu.take_action();
            if menu.is_open() {
                self.over.menu = Some(menu);
            }
            if let Some(id) = chosen {
                self.run(&id);
            }
            if matches!(
                event,
                Event::Tick { .. } | Event::Resize(_) | Event::FocusLost
            ) {
                return None;
            }
            r.handled = true;
            r.needs_repaint = true;
            return Some(r);
        }
        if let Some(done) = self.picker_event(event, ctx) {
            return Some(done);
        }
        if let Some(done) = self.ask_event(event, ctx) {
            return Some(done);
        }
        if let Event::PointerMove(pos) = event {
            self.rest_on_link(*pos, ctx);
        }
        let place = match event {
            Event::ContextMenu { pos } if self.bounds.contains_half_open(*pos) => Some(*pos),
            Event::KeyDown { key, modifiers, .. }
                if key.opens_context_menu(*modifiers) && ctx.is_focused(self.id) =>
            {
                None
            }
            _ => return None,
        };
        let on_button = place.is_some_and(|p| Self::over_chrome(&self.chrome(ctx), p));
        if on_button || !self.open_menu(place, ctx) {
            return None;
        }
        Some(EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        })
    }
    fn picker_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let (place, _) = self.picker_place(ctx)?;
        let mut p = self.over.picking.take()?;
        let mine = match event {
            Event::PointerDown { pos, .. } => {
                let inside = place.contains_half_open(*pos);
                if !inside {
                    // Pressing something else closes it and does what it does.
                    return None;
                }
                p.dragging = true;
                true
            }
            Event::PointerMove(pos) => p.dragging || place.contains_half_open(*pos),
            Event::PointerUp { pos, .. } | Event::MultiClick { pos, .. } => {
                p.dragging || place.contains_half_open(*pos)
            }
            Event::Scroll { pos, .. } => place.contains_half_open(*pos),
            Event::KeyDown {
                key: Key::Escape, ..
            } => {
                self.state_mut().settle();
                self.gather();
                return Some(EventResponse::HANDLED_REPAINT);
            }
            Event::KeyDown { .. } | Event::KeyUp { .. } | Event::TextInput(_) | Event::Ime(_) => {
                true
            }
            _ => false,
        };
        if !mine {
            self.over.picking = Some(p);
            return None;
        }
        let mut r = p
            .picker
            .handle_event(event, &self.focused_on(&p.picker, ctx));
        if p.picker.take_changed() {
            let hex = p.picker.hex();
            let s = self.canvas.state_mut();
            match p.paint {
                Paint::Stroke => s.try_style(StyleProp::StrokeColor(hex)),
                Paint::Fill => s.try_style(StyleProp::Background(hex)),
                Paint::Canvas => s.set_canvas_color(&hex),
            }
        }
        if let Event::PointerUp {
            button: MouseButton::Left,
            ..
        } = event
        {
            p.dragging = false;
        }
        // One pull along the colors is one step to take back.
        if !p.dragging {
            self.canvas.state_mut().settle();
        }
        self.over.picking = Some(p);
        self.gather();
        r.handled = true;
        r.needs_repaint = true;
        r.request_focus |= matches!(event, Event::PointerDown { .. });
        Some(r)
    }
    pub(super) fn gather(&mut self) {
        let told = self.canvas.state_mut().drain_messages();
        self.messages.extend(told);
    }
    /// Whether the name of a button is about to show.
    pub(super) fn resting(&self) -> bool {
        self.hover.is_some() && self.over.rested < TIP_MS && self.over.menu.is_none()
    }
    /// Counts how long the pointer rests on a button. `true` when its name shows now.
    pub(super) fn rest(&mut self, dt: f32) -> bool {
        if !self.resting() {
            return false;
        }
        self.over.rested += dt;
        self.over.rested >= TIP_MS
    }
    pub(super) fn rest_anew(&mut self) {
        self.over.rested = 0.;
    }
}

/// The buttons for text: letters, alignment, and its place in a shape.
pub(super) fn text_rows(st: &DiagramState, style: &super::super::Style) -> Vec<Vec<Item>> {
    let set = |prop, label: &str, sign, on| {
        super::item(
            Action::Style(prop),
            label,
            super::Glyph::Sign(sign),
            on,
            true,
        )
    };
    let mut letters: Vec<Item> = DiagramFont::ALL
        .iter()
        .map(|f| {
            let label = format!("{} letters", f.label());
            set(
                StyleProp::Font(*f),
                &label,
                Sign::Font(*f),
                style.font == *f,
            )
        })
        .collect();
    for (i, (key, label)) in [
        ("left", "Text at the left"),
        ("center", "Text in the middle"),
        ("right", "Text at the right"),
    ]
    .into_iter()
    .enumerate()
    {
        letters.push(set(
            StyleProp::TextAlign(key.into()),
            label,
            Sign::Lines(i as u8),
            style.text_align == key,
        ));
    }
    let mut rows = vec![letters];
    let in_shape = st.selection().iter().any(|id| {
        let e = st.scene().element(id);
        e.is_some_and(|e| {
            e.kind != super::ElementKind::Arrow
                && (st.label_of(e).is_some() || e.container_id.is_some())
        })
    });
    if in_shape {
        let places = [
            ("top", "Text at the top"),
            ("middle", "Text half way down"),
            ("bottom", "Text at the bottom"),
        ];
        let places = places.into_iter().enumerate();
        rows.push(
            places
                .map(|(i, (key, label))| {
                    let prop = StyleProp::VerticalAlign(key.into());
                    set(
                        prop,
                        label,
                        Sign::Level(i as u8),
                        style.vertical_align == key,
                    )
                })
                .collect(),
        );
    }
    rows
}

/// The buttons for arrows: how they run, and what is at both ends.
pub(super) fn arrow_rows(style: &super::super::Style) -> Vec<Vec<Item>> {
    let set = |prop, label: &str, sign, on| {
        super::item(
            Action::Style(prop),
            label,
            super::Glyph::Sign(sign),
            on,
            true,
        )
    };
    let runs = [
        (ArrowKind::Sharp, "Straight arrow"),
        (ArrowKind::Round, "Curved arrow"),
        (ArrowKind::Elbow, "Elbow arrow"),
    ];
    let runs = runs
        .into_iter()
        .map(|(k, l)| set(StyleProp::Arrow(k), l, Sign::Arrow(k), style.arrow == k))
        .collect();
    let ends = |start: bool| {
        HEADS
            .iter()
            .map(|&(kind, name)| {
                let own = kind.map(str::to_owned);
                let (now, prop, verb) = if start {
                    let prop = StyleProp::StartArrowhead(own.clone());
                    (&style.start_arrowhead, prop, "Starts")
                } else {
                    let prop = StyleProp::EndArrowhead(own.clone());
                    (&style.end_arrowhead, prop, "Ends")
                };
                let on = *now == own;
                set(
                    prop,
                    &format!("{verb} with {name}"),
                    Sign::Head { kind, start },
                    on,
                )
            })
            .collect()
    };
    vec![runs, ends(true), ends(false)]
}

/// The buttons that line shapes up.
pub(super) fn align_row() -> Vec<Item> {
    let row = [
        (Align::Left, "Line up at the left"),
        (Align::Center, "Line up in the middle"),
        (Align::Right, "Line up at the right"),
        (Align::Top, "Line up at the top"),
        (Align::Middle, "Line up half way down"),
        (Align::Bottom, "Line up at the bottom"),
    ];
    row.into_iter()
        .map(|(a, l)| {
            let sign = super::Glyph::Sign(Sign::LineUp(a));
            super::item(Action::Align(a), l, sign, false, true)
        })
        .collect()
}

/// Draws a sign in `r`, a square.
pub(super) fn draw_sign(
    f: &mut Frame,
    sign: &Sign,
    r: Rect,
    ink: Color,
    stroke: Stroke,
    dark: bool,
) {
    let at = |x: f32, y: f32| Point::new(r.x + x * r.width, r.y + y * r.height);
    let boxed = |x: f32, y: f32, w: f32, h: f32| {
        let (p, q) = (at(x, y), at(x + w, y + h));
        PathBuilder::new()
            .rounded_rect(Rect::new(p.x, p.y, q.x - p.x, q.y - p.y), 1.)
            .build()
    };
    let thin = Stroke {
        width: 1.3,
        ..stroke
    };
    let line = |f: &mut Frame, pts: &[(f32, f32)]| f.stroke(&line_path(pts, r, false), thin);
    match sign {
        Sign::Font(font) => font.wear(|| {
            let (s, size) = ("Aa", r.height * 0.95);
            let w = crate::font::measure_text(s, size, FontWeight::Regular);
            let c = r.center();
            let p = Point::new(c.x - w.width / 2., c.y - w.height / 2.);
            let text = crate::graphics::CanvasText::new(s, p, size, FontWeight::Regular, ink);
            f.text(text.styled());
        }),
        Sign::Lines(k) => {
            for (i, len) in [1f32, 0.6, 0.85, 0.5].into_iter().enumerate() {
                let y = 0.11 + i as f32 * 0.26;
                let x = (1. - len) * [0., 0.5, 1.][usize::from(*k).min(2)];
                line(f, &[(x, y), (x + len, y)]);
            }
        }
        Sign::Level(k) => {
            f.stroke(&boxed(0., 0., 1., 1.), thin);
            let y = [0.25, 0.5, 0.75][usize::from(*k).min(2)];
            line(f, &[(0.25, y), (0.75, y)]);
        }
        Sign::Arrow(kind) => {
            match kind {
                ArrowKind::Sharp => line(f, &[(0., 1.), (1., 0.)]),
                ArrowKind::Round => {
                    let mut b = PathBuilder::new();
                    b.move_to(at(0., 1.))
                        .cubic_to(at(0.05, 0.4), at(0.4, 0.05), at(1., 0.));
                    f.stroke(&b.build(), thin);
                }
                ArrowKind::Elbow => line(f, &[(0., 1.), (0.5, 1.), (0.5, 0.), (1., 0.)]),
            }
            let tip = match kind {
                ArrowKind::Sharp => [(0.55, 0.05), (1., 0.), (0.95, 0.45)],
                _ => [(0.72, -0.24), (1., 0.), (0.72, 0.28)],
            };
            line(f, &tip);
        }
        Sign::Head { kind, start } => {
            let x = |v: f32| if *start { 1. - v } else { v };
            let end = match kind {
                Some("triangle" | "diamond") => 0.45,
                Some("circle") => 0.55,
                _ => 1.,
            };
            line(f, &[(x(0.), 0.5), (x(end), 0.5)]);
            let solid = |f: &mut Frame, pts: &[(f32, f32)]| {
                f.fill(&line_path(pts, r, true), Fill::new(ink));
            };
            match kind {
                Some("arrow") => line(f, &[(x(0.62), 0.15), (x(1.), 0.5), (x(0.62), 0.85)]),
                Some("triangle") => solid(f, &[(x(0.45), 0.15), (x(1.), 0.5), (x(0.45), 0.85)]),
                Some("diamond") => solid(
                    f,
                    &[(x(0.4), 0.5), (x(0.7), 0.2), (x(1.), 0.5), (x(0.7), 0.8)],
                ),
                Some("circle") => {
                    let c = PathBuilder::new()
                        .circle(at(x(0.77), 0.5), r.width * 0.23)
                        .build();
                    f.fill(&c, Fill::new(ink));
                }
                Some("bar") => line(f, &[(x(1.), 0.15), (x(1.), 0.85)]),
                _ => {}
            }
        }
        Sign::LineUp(a) => {
            // Two bars at a line.
            let flat = matches!(a, Align::Left | Align::Center | Align::Right);
            let k = match a {
                Align::Left | Align::Top => 0.,
                Align::Center | Align::Middle => 0.5,
                Align::Right | Align::Bottom => 1.,
            };
            let turn = |x: f32, y: f32| if flat { (x, y) } else { (y, x) };
            line(f, &[turn(k, 0.), turn(k, 1.)]);
            for (y, len) in [(0.18, 0.8), (0.58, 0.5)] {
                let x = 0.1 + (0.8 - len) * k;
                let (p, q) = (turn(x, y), turn(x + len, y + 0.24));
                f.fill(&boxed(p.0, p.1, q.0 - p.0, q.1 - p.1), Fill::new(ink));
            }
        }
        Sign::Spread(beside) => {
            let turn = |x: f32, y: f32| if *beside { (x, y) } else { (y, x) };
            line(f, &[turn(0., 0.), turn(0., 1.)]);
            line(f, &[turn(1., 0.), turn(1., 1.)]);
            let (p, q) = (turn(0.36, 0.2), turn(0.64, 0.8));
            f.fill(&boxed(p.0, p.1, q.0 - p.0, q.1 - p.1), Fill::new(ink));
        }
        Sign::Mirror(across) => {
            let turn = |x: f32, y: f32| if *across { (x, y) } else { (y, x) };
            for y in [0., 0.4, 0.8] {
                line(f, &[turn(0.5, y), turn(0.5, y + 0.2)]);
            }
            let one = [turn(0.34, 0.1), turn(0., 0.9), turn(0.34, 0.9)];
            f.stroke(&line_path(&one, r, true), thin);
            let two = [turn(0.66, 0.1), turn(1., 0.9), turn(0.66, 0.9)];
            f.fill(&line_path(&two, r, true), Fill::new(ink));
        }
        Sign::Lock => {
            f.stroke(&boxed(0.12, 0.45, 0.76, 0.52), thin);
            let mut b = PathBuilder::new();
            b.move_to(at(0.28, 0.45))
                .line_to(at(0.28, 0.28))
                .cubic_to(at(0.28, -0.06), at(0.72, -0.06), at(0.72, 0.28))
                .line_to(at(0.72, 0.45));
            f.stroke(&b.build(), thin);
        }
        Sign::Any(color) => {
            // The colors around, the one in use in the middle.
            let c = r.center();
            let ring = r.width * 0.46;
            for i in 0..12u8 {
                let turn = |k: f32| {
                    let a = std::f32::consts::TAU * k / 12.;
                    Point::new(c.x + a.cos() * ring, c.y + a.sin() * ring)
                };
                let part = PathBuilder::new()
                    .move_to(turn(f32::from(i)))
                    .line_to(turn(f32::from(i) + 1.1))
                    .build();
                let hue = crate::widgets::hsb_to_rgb(f32::from(i) * 30., 0.75, 0.9);
                f.stroke(&part, Stroke::new(3., hue));
            }
            let own = super::themed(parse_color(color), dark);
            if own.a > 0 {
                let dot = PathBuilder::new().circle(c, r.width * 0.24).build();
                f.fill(&dot, Fill::new(own));
                f.stroke(&dot, Stroke::new(1., ink.with_alpha(0.4)));
            }
        }
    }
}
