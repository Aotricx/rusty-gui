//! Interactive data tools.
use super::{icon::draw_icon, line_label};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, ClipPolicy, Color, Constraints,
    CornerRadii, Event, EventResponse, FontWeight, IconName, Insets, Key, LayerEntry, LayerKind,
    LayerStack, LayoutNode, Modifiers, MouseButton, Point, Rect, Semantics, Size, TextBox, Theme,
    UiContext, Widget, WidgetId, WidgetRole,
    clipboard::{Clipboard, SystemClipboard},
    data_color, font,
    untrusted::display_text,
};
use FontWeight::{Medium, Regular, SemiBold};
use IconName as I;
use Point as P;
use Rect as R;
type Pos = (usize, usize);
type Rows = Vec<Vec<String>>;
fn strings(items: impl IntoIterator<Item = impl Into<String>>) -> Vec<String> {
    items.into_iter().map(Into::into).collect()
}
fn records(items: impl IntoIterator<Item = impl IntoIterator<Item = impl Into<String>>>) -> Rows {
    items.into_iter().map(strings).collect()
}
fn pad(r: R, x: f32) -> R {
    r.inset(Insets::symmetric(x, 0.))
}
fn width(text: &str, size: f32) -> f32 {
    font::measure_text(text, size, Medium).width
}
fn right(a: &mut Canvas, r: R, text: &str, size: f32, color: Color) {
    weighted_right(a, r, text, size, Medium, color)
}
fn weighted_right(a: &mut Canvas, r: R, text: &str, size: f32, weight: FontWeight, color: Color) {
    let w = (width(text, size) + 1.).min(r.width);
    line_label(
        a,
        R::new(r.right() - w, r.y, w, r.height),
        text,
        size,
        weight,
        color,
        false,
    )
}
fn ink(t: &Theme, index: usize) -> Color {
    let c = data_color(t, index);
    for v in [0., 0.2, 0.4, 0.6, 0.8] {
        let shade = c.mix(t.palette.text, v);
        if shade.contrast_ratio(t.palette.surface) >= 5.2 {
            return shade;
        }
    }
    t.palette.text
}
fn round(a: &mut Canvas, r: R, rad: f32, bg: Color) {
    a.fill_rounded_rect(r, CornerRadii::all(rad), bg)
}
fn outline(a: &mut Canvas, r: R, t: &Theme) {
    a.stroke_rounded_rect(
        r,
        CornerRadii::all(t.radii.sm),
        t.input_border_width(),
        t.palette.focus,
    )
}
fn glyph(a: &mut Canvas, r: R, i: I, t: &Theme, color: Color) {
    let d = t.spacing.s4;
    let p = r.center();
    draw_icon(
        a,
        R::new(p.x - d / 2., p.y - d / 2., d, d),
        i,
        t.input_border_width(),
        color,
    )
}
fn avatar(a: &mut Canvas, r: R, name: &str, t: &Theme) {
    let s = t.spacing;
    let col = name.bytes().fold(0usize, |n, b| n.wrapping_add(b as usize));
    let letters: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect();
    let x = r.x + s.s3;
    a.fill_circle(
        P::new(x, r.center().y),
        s.s3,
        t.palette.surface.mix(data_color(t, col), 0.16),
    );
    line_label(
        a,
        R::new(r.x, r.y, s.s6, r.height),
        &letters,
        t.type_scale.label,
        Medium,
        ink(t, col),
        true,
    );
    line_label(
        a,
        R::new(r.x + s.s8, r.y, (r.width - s.s8).max(0.), r.height),
        name,
        t.type_scale.copy,
        Regular,
        t.palette.text,
        false,
    )
}
fn rule(a: &mut Canvas, r: R, t: &Theme) {
    a.fill_rect(
        R::new(
            r.x,
            r.bottom() - t.border_width(),
            r.width,
            t.border_width(),
        ),
        t.palette.border_subtle,
    )
}
fn feedback() -> EventResponse {
    EventResponse {
        request_focus: true,
        ..EventResponse::HANDLED_REPAINT
    }
}
fn repaint() -> EventResponse {
    EventResponse {
        needs_repaint: true,
        ..EventResponse::IGNORED
    }
}
fn empty(a: &mut Canvas, r: R, t: &Theme, loading: bool, title: &str) {
    let s = t.spacing;
    let p = &t.palette;
    if loading {
        for i in 0..6 {
            let y = r.y + s.s6 + i as f32 * s.s8 * 1.5;
            if y + s.s4 > r.bottom() {
                break;
            }
            round(
                a,
                R::new(
                    r.x + s.s4,
                    y,
                    r.width * if i % 2 == 0 { 0.68 } else { 0.43 },
                    s.s3,
                ),
                t.radii.sm,
                p.surface_sunken,
            )
        }
    } else {
        glyph(
            a,
            R::new(r.x, r.center().y - s.s8, r.width, s.s6),
            I::Folder,
            t,
            p.muted,
        );
        line_label(
            a,
            R::new(r.x, r.center().y, r.width, s.s8),
            title,
            t.type_scale.copy_lg,
            Medium,
            p.muted,
            true,
        )
    }
}

// Keep category identities across sorts, moves, filters and changes of theme.
#[derive(Default)]
struct Categories {
    slots: std::collections::HashMap<String, usize>,
}
impl Categories {
    fn add(&mut self, name: &str) {
        if !name.is_empty() && !self.slots.contains_key(name) {
            let n = crate::theme_presets::DATA_PALETTE_LEN;
            let slot = if self.slots.len() >= n {
                self.slots.len() % n
            } else {
                (0..n)
                    .find(|i| !self.slots.values().any(|j| j == i))
                    .unwrap_or_default()
            };
            self.slots.insert(name.into(), slot);
        }
    }
    fn slot(&self, name: &str) -> usize {
        self.slots.get(name).copied().unwrap_or_default()
    }
    fn assign(&mut self, name: &str, slot: usize) {
        self.add(name);
        let slot = slot % crate::theme_presets::DATA_PALETTE_LEN;
        let old = self.slot(name);
        for n in self.slots.values_mut() {
            if *n == slot {
                *n = old
            }
        }
        self.slots.insert(name.into(), slot);
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
type NumberFormatter = Box<dyn Fn(f64) -> String + Send + Sync>;
fn grouped(text: &str) -> String {
    let digits = text.trim_start_matches(['-', '+']);
    let whole = digits.split('.').next().unwrap_or_default();
    if whole.len() <= 3
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || text.parse::<f64>().is_err()
    {
        return text.into();
    }
    let mut result = String::from(&text[..text.len() - digits.len()]);
    for (i, c) in whole.char_indices() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            result.push(',')
        }
        result.push(c)
    }
    result.push_str(&digits[whole.len()..]);
    result
}
fn decimal(value: f64) -> String {
    let n = format!("{value:.2}");
    let n = n.trim_end_matches('0').trim_end_matches('.');
    if n == "-0" { "0".into() } else { n.into() }
}

// A hit map is rebuilt with the visible geometry. Only the marked overlay is active.
struct Hit<K> {
    key: K,
    rect: R,
    id: WidgetId,
    name: String,
    clip: R,
}
struct Hits<K> {
    id: WidgetId,
    bounds: R,
    frame: R,
    items: Vec<Hit<K>>,
    previous: Vec<Hit<K>>,
    hover: Option<K>,
    down: Option<(K, P)>,
    pointer: P,
    menu: Option<Popup>,
    layers: LayerStack,
    editor: Option<TextBox>,
    loading: bool,
}
struct Popup {
    anchor: R,
    breaks: Vec<usize>,
    labels: Vec<&'static str>,
    cursor: usize,
    rect: R,
    ids: Vec<WidgetId>,
}
impl<K: Copy + Eq> Hits<K> {
    fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: R::ZERO,
            frame: R::ZERO,
            items: vec![],
            previous: vec![],
            hover: None,
            down: None,
            pointer: P::new(0., 0.),
            menu: None,
            layers: LayerStack::new(),
            editor: None,
            loading: false,
        }
    }
    fn begin(&mut self, r: R, c: &UiContext) -> R {
        self.frame = r;
        let s = c.theme.spacing;
        self.bounds = r.inset(Insets::all(if c.compact { s.s2 } else { s.s4 }));
        std::mem::swap(&mut self.items, &mut self.previous);
        self.items.clear();
        self.bounds
    }
    fn start_frame(&self, a: &mut Canvas, t: &Theme) {
        let rad = CornerRadii::all(t.radii.xl);
        a.fill_rounded_rect(self.frame, rad, t.palette.surface);
        a.stroke_rounded_rect(
            self.frame,
            rad,
            t.border_width(),
            t.palette.control_border(false),
        );
        a.push_clip(self.bounds)
    }
    fn end_frame(&self, a: &mut Canvas, t: &Theme) {
        let radius = CornerRadii::all(t.radii.xl).inner(self.bounds.x - self.frame.x);
        super::scenes::round_off(a, self.bounds, radius.top_left, t.palette.surface);
        a.pop_clip()
    }
    fn add(&mut self, key: K, r: R, name: impl Into<String>) {
        self.clipped(key, r, name, self.bounds)
    }
    fn clipped(&mut self, key: K, r: R, name: impl Into<String>, clip: R) {
        if r.intersection(&clip).is_some() {
            self.items.push(Hit {
                key,
                rect: r,
                id: self
                    .previous
                    .get(self.items.len())
                    .filter(|v| v.key == key)
                    .map_or_else(WidgetId::next, |v| v.id),
                name: display_text(&name.into()).into_owned(),
                clip,
            })
        }
    }
    fn at(&self, p: P) -> Option<K> {
        self.items
            .iter()
            .rev()
            .find(|hit| hit.clip.contains_half_open(p) && hit.rect.contains_half_open(p))
            .map(|h| h.key)
    }
    fn rect(&self, k: K) -> Option<R> {
        self.items.iter().find(|h| h.key == k).map(|h| h.rect)
    }
    fn edit(&mut self, label: &str, value: &str) {
        self.down = None;
        let mut e = TextBox::new().with_label(label).with_value(value);
        e.select_all();
        self.editor = Some(e)
    }
    fn ctx<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: self
                .editor
                .as_ref()
                .filter(|_| c.is_focused(self.id))
                .map(Widget::id),
            ..*c
        }
    }
    fn popup(&mut self, at: P, labels: Vec<&'static str>) {
        self.down = None;
        let anchor = self
            .at(at)
            .and_then(|k| self.rect(k))
            .unwrap_or_else(|| R::new(at.x, at.y, 0., 0.));
        let mut labels = labels;
        let mut breaks = vec![];
        let mut count = 0;
        labels.retain(|s| {
            if s.is_empty() {
                if count > 0 && breaks.last() != Some(&count) {
                    breaks.push(count)
                }
                false
            } else {
                count += 1;
                true
            }
        });
        if labels.is_empty() {
            return;
        }
        let ids = labels.iter().map(|_| WidgetId::next()).collect();
        self.menu = Some(Popup {
            anchor,
            breaks,
            labels,
            ids,
            cursor: 0,
            rect: R::ZERO,
        })
    }
    fn close(&mut self) {
        self.menu = None;
        self.layers.remove(self.id)
    }
    fn finish(&mut self, name: &str, c: &UiContext, edit: Option<R>) -> LayoutNode {
        let r = self.bounds;
        let mut root = LayoutNode::new(self.id, name, WidgetRole::Control, self.frame)
            .with_interactive(true)
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_semantics(Semantics::new(AccessRole::Table).named(name));
        if self.loading {
            root.label = format!("{name} loading");
            return root;
        }
        let s = c.theme.spacing;
        if let Some(m) = &mut self.menu {
            let step = c.control_height() + s.touch_gap;
            let w = (s.s8 * 7.).min(r.width);
            let h = step * m.labels.len() as f32 + s.s2;
            let gap = s.touch_gap;
            let below = m.anchor.bottom() + gap;
            let above = m.anchor.y - gap - h;
            let y = if below + h <= r.bottom() {
                below
            } else if above >= r.y {
                above
            } else {
                // Right clicks in the middle of a short view can leave neither side free.
                if m.anchor.center().y < r.center().y {
                    (r.bottom() - h).max(r.y)
                } else {
                    r.y
                }
            };
            let x = if m.anchor.center().x > r.center().x {
                m.anchor.right() - w
            } else {
                m.anchor.x
            };
            m.rect = R::new(x.clamp(r.x, (r.right() - w).max(r.x)), y, w, h);
            self.layers.push(LayerEntry {
                id: self.id,
                inside_rects: vec![m.rect],
                kind: LayerKind::Popover,
                dismiss_on_escape: true,
                dismiss_on_outside: true,
            });
            for (i, label) in m.labels.iter().enumerate() {
                let rect = m.item(i, c);
                root.children.push(
                    LayoutNode::new(m.ids[i], *label, WidgetRole::Control, rect).with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(*label)
                            .with_actions(&[AccessActionKind::Press]),
                    ),
                )
            }
            return root;
        }
        if let Some(rect) = edit {
            let ctx = self.ctx(c);
            if let Some(e) = &mut self.editor {
                root.children.push(e.layout(rect, &ctx));
                return root;
            }
        }
        for h in &self.items {
            let mut n = LayoutNode::new(h.id, &h.name, WidgetRole::Control, h.rect).with_semantics(
                Semantics::new(AccessRole::Button)
                    .named(&h.name)
                    .with_actions(&[AccessActionKind::Press]),
            );
            if h.rect.intersection(&h.clip) != Some(h.rect) {
                n.role = WidgetRole::Overlay;
            }
            root.children.push(n)
        }
        root
    }
    fn tint(&self, a: &mut Canvas, h: &Hit<K>, t: &Theme) {
        if self.down.is_some_and(|(k, _)| k == h.key)
            || self.menu.as_ref().is_some_and(|m| m.anchor == h.rect)
        {
            round(a, h.rect, t.radii.sm, t.palette.press)
        } else if self.hover == Some(h.key) {
            round(a, h.rect, t.radii.sm, t.palette.hover)
        }
    }
    fn overlay(&self, a: &mut Canvas, c: &UiContext) {
        let t = c.theme;
        let p = &t.palette;
        if let Some(e) = &self.editor {
            // The keyboard focus ring can extend into the panel padding.
            a.pop_clip();
            e.paint(a, &self.ctx(c));
            a.push_clip(self.bounds)
        }
        if let Some(m) = &self.menu {
            let rad = CornerRadii::all(t.radii.lg);
            a.fill_rounded_rect(m.rect, rad, p.surface_overlay);
            a.stroke_rounded_rect(m.rect, rad, t.border_width(), p.border);
            for (i, label) in m.labels.iter().enumerate() {
                let r = m.item(i, c);
                if m.breaks.contains(&i) {
                    a.fill_rect(
                        R::new(
                            r.x,
                            r.y - t.spacing.touch_gap / 2.,
                            r.width,
                            t.border_width(),
                        ),
                        p.border_subtle,
                    )
                }
                if i == m.cursor {
                    a.fill_rounded_rect(r, rad.inner(t.spacing.touch_gap), p.selected);
                    if c.is_focus_visible(self.id) {
                        a.mark_focus(r)
                    }
                }
                line_label(
                    a,
                    pad(r, t.spacing.s3),
                    label,
                    t.type_scale.copy,
                    Medium,
                    if matches!(*label, "Clear shift" | "Clear") {
                        p.danger
                    } else {
                        p.text
                    },
                    false,
                )
            }
        }
    }
    fn input(&mut self, e: &Event, c: &UiContext) -> Input<K> {
        use Input::*;
        let own = c.is_focused(self.id);
        if self.loading {
            return Done(EventResponse::IGNORED);
        }
        if matches!(e, Event::FocusLost) {
            self.down = None;
            self.hover = None;
            self.close();
        }
        if let Some(menu) = &mut self.menu {
            let mut accept = false;
            match *e {
                Event::PointerDown { pos, .. } if !menu.rect.contains_half_open(pos) => {
                    self.close();
                    return Done(feedback());
                }
                Event::PointerDown { pos, .. }
                | Event::PointerMove(pos)
                | Event::PointerUp { pos, .. } => {
                    if let Some(i) =
                        (0..menu.labels.len()).find(|&i| menu.item(i, c).contains_half_open(pos))
                    {
                        menu.cursor = i;
                        accept = matches!(e, Event::PointerUp { .. })
                    }
                }
                Event::KeyDown { key, .. } if own => match key {
                    Key::Escape | Key::Tab => {
                        self.close();
                        return Done(feedback());
                    }
                    Key::ArrowUp => menu.cursor = menu.cursor.saturating_sub(1),
                    Key::ArrowDown => menu.cursor = (menu.cursor + 1).min(menu.labels.len() - 1),
                    Key::Enter => accept = true,
                    _ => {}
                },
                _ => return Done(EventResponse::IGNORED),
            }
            if accept {
                let label = menu.labels[menu.cursor];
                self.close();
                return Command(label);
            }
            return Done(EventResponse::HANDLED_REPAINT);
        }
        let ctx = self.ctx(c);
        if let Some(editor) = &mut self.editor {
            if own
                && matches!(
                    e,
                    Event::KeyDown {
                        key: Key::Escape,
                        ..
                    }
                )
            {
                self.editor = None;
                return Cancel;
            }
            let tab = own && matches!(e, Event::KeyDown { key: Key::Tab, .. });
            let outside =
                matches!(e,Event::PointerDown{pos,..} if !editor.bounds().contains_half_open(*pos));
            let res = editor.handle_event(e, &ctx);
            if tab || outside || editor.was_submitted() {
                let value = editor.value().to_owned();
                self.editor = None;
                return Submit(value, tab);
            }
            return Done(res);
        }
        match *e {
            Event::PointerMove(pos) => {
                self.pointer = pos;
                self.hover = self.at(pos);
                Move(pos)
            }
            Event::PointerDown {
                pos,
                button,
                modifiers,
            } => {
                self.pointer = pos;
                self.down = self.at(pos).map(|key| (key, pos));
                match self.down {
                    Some((k, _)) => Down(k, pos, button, modifiers),
                    None => Done(EventResponse::IGNORED),
                }
            }
            Event::PointerUp { pos, .. } => {
                if let Some((key, start)) = self.down.take() {
                    Up(key, start, pos)
                } else {
                    Done(EventResponse::IGNORED)
                }
            }
            // A touch host sends a hold instead of a mouse down before a drag.
            Event::LongPress { pos } if c.compact => {
                self.pointer = pos;
                self.down = self.at(pos).map(|key| (key, pos));
                self.down.map_or(Done(EventResponse::IGNORED), |(key, p)| {
                    Down(key, p, MouseButton::Left, Modifiers::default())
                })
            }
            Event::MultiClick { pos, .. } | Event::LongPress { pos, .. } => {
                self.at(pos).map_or(Done(EventResponse::IGNORED), Double)
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } if self.bounds.contains_half_open(pos) => Wheel(delta_x, delta_y, modifiers),
            Event::KeyDown { key: Key::Tab, .. } if c.focused.is_none() => Done(feedback()),
            Event::KeyDown { key, modifiers, .. } if own => Press(key, modifiers),
            _ => Done(EventResponse::IGNORED),
        }
    }
}
impl Popup {
    fn item(&self, i: usize, c: &UiContext) -> R {
        let gap = c.theme.spacing.touch_gap;
        R::new(
            self.rect.x + gap,
            self.rect.y + gap + i as f32 * (c.control_height() + gap),
            self.rect.width - 2. * gap,
            c.control_height(),
        )
    }
}
enum Input<K> {
    Done(EventResponse),
    Down(K, P, MouseButton, Modifiers),
    Up(K, P, P),
    Move(P),
    Double(K),
    Wheel(f32, f32, Modifiers),
    Press(Key, Modifiers),
    Submit(String, bool),
    Cancel,
    Command(&'static str),
}
macro_rules! input_methods {
    () => {
        fn id(&self) -> WidgetId {
            self.hits.id
        }
        fn ime_cursor_rect(&self, c: &UiContext) -> Option<R> {
            self.hits
                .editor
                .as_ref()?
                .ime_cursor_rect(&self.hits.ctx(c))
        }
        fn wants_tick(&self) -> bool {
            self.hits.editor.as_ref().is_some_and(Widget::wants_tick)
        }
        fn tick_interval_ms(&self) -> Option<f32> {
            self.hits.editor.as_ref()?.tick_interval_ms()
        }
        fn handle_accessibility_action(
            &mut self,
            id: WidgetId,
            action: &AccessAction,
            c: &UiContext,
        ) -> EventResponse {
            let ctx = self.hits.ctx(c);
            if let Some(e) = &mut self.hits.editor {
                if e.id() == id {
                    return e.handle_accessibility_action(id, action, &ctx);
                }
            }
            if *action == AccessAction::Press {
                let pos = if let Some(m) = &self.hits.menu {
                    m.ids
                        .iter()
                        .position(|&x| x == id)
                        .map(|i| m.item(i, c).center())
                } else {
                    self.hits
                        .items
                        .iter()
                        .find(|h| h.id == id)
                        .and_then(|h| h.rect.intersection(&h.clip))
                        .map(|r| r.center())
                };
                if let Some(p) = pos {
                    return crate::widget::pointer_action(self, p, c);
                }
            }
            crate::widget::keyboard_action(self, id, action, c)
        }
    };
}
/// A data tool that can temporarily own text input or a menu in an enclosing page.
pub trait DataTool {
    /// Keep the editor alive while new data is on its way.
    fn editing(&self) -> bool;
    /// Route outside presses and Escape to this menu first.
    fn menu_open(&self) -> bool;
}
macro_rules! desk {
    ($($ty:ty),*) => {$(
        impl DataTool for $ty {
            fn editing(&self) -> bool { self.hits.editor.is_some() }
            fn menu_open(&self) -> bool { self.hits.menu.is_some() }
        }
    )*};
}
mod grid;
pub use grid::*;

mod plan;
pub use plan::*;

mod inspect;
pub use inspect::*;

mod sheetcalc;
pub use sheetcalc::*;

mod shifts;
pub use shifts::*;

mod pivot;
pub use pivot::*;
