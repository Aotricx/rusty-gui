//! Wrapping attachment tiles. All file access stays with the caller.
use super::{
    agent::{
        file_tree::{draw_explorer_icon, short_name},
        kit::flow,
    },
    message_controls::Controls,
};
use crate::{
    AccessAction, AccessRole, Semantics, WidgetRole, prelude::*, scene::ImageData,
    untrusted::safe_file_name,
};
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

/// A command offered on one attachment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AttachmentAction {
    /// Inspect the file.
    Preview,
    /// Save a copy.
    Save,
    /// Show in the enclosing folder.
    Reveal,
    /// Detach from a draft.
    Remove,
}
impl AttachmentAction {
    fn presentation(self) -> (&'static str, IconName) {
        match self {
            Self::Preview => ("Preview", IconName::File),
            Self::Save => ("Save", IconName::ArrowDown),
            Self::Reveal => ("Reveal", IconName::Folder),
            Self::Remove => ("Remove", IconName::Close),
        }
    }
}

/// A request with the original opaque attachment ID, never a file path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentEvent {
    /// Open a preview.
    Preview(String),
    /// Save a copy.
    Save(String),
    /// Show the file in its folder.
    Reveal(String),
    /// Detach the file.
    Remove(String),
}

/// A draft or received file. An item without actions is read-only.
#[derive(Clone)]
pub struct AttachmentItem {
    id: String,
    name: String,
    size: Option<u64>,
    thumbnail: Option<Arc<ImageData>>,
    actions: Vec<AttachmentAction>,
    pending: bool,
    busy: bool,
    identity: WidgetId,
}
/// The size of a file in the words of a file manager, counting in thousands.
///
/// ```
/// use rusty_gui::file_size;
/// assert_eq!(file_size(1), "1 byte");
/// assert_eq!(file_size(999), "999 bytes");
/// assert_eq!(file_size(2_310_000), "2.3 MB");
/// assert_eq!(file_size(212_400), "212 KB");
/// ```
#[must_use]
pub fn file_size(bytes: u64) -> String {
    match bytes {
        1 => return "1 byte".into(),
        0..=999 => return format!("{bytes} bytes"),
        _ => {}
    }
    let mut size = bytes as f64;
    let mut unit = "";
    for next in ["KB", "MB", "GB", "TB", "PB"] {
        // What would be written as 1000 takes the next unit.
        if size < 999.5 {
            break;
        }
        size /= 1000.;
        unit = next;
    }
    if size < 9.95 && unit != "KB" {
        format!("{size:.1} {unit}")
    } else {
        format!("{size:.0} {unit}")
    }
}
impl AttachmentItem {
    /// Uses the safe final filename for display. Supply a unique ID independent of it.
    pub fn new(id: impl Into<String>, name: impl AsRef<str>) -> Self {
        Self {
            id: id.into(),
            name: safe_file_name(name.as_ref()),
            size: None,
            thumbnail: None,
            actions: vec![],
            pending: false,
            busy: false,
            identity: WidgetId::next(),
        }
    }
    /// Returns the opaque identifier to match a request with its attachment.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
    /// Sets the exact byte count, including zero.
    #[must_use]
    pub fn with_size(mut self, bytes: u64) -> Self {
        self.size = Some(bytes);
        self
    }
    /// Supplies decoded pixels. Missing or empty images use a file-type icon.
    #[must_use]
    pub fn with_thumbnail(mut self, image: Arc<ImageData>) -> Self {
        self.thumbnail = Some(image);
        self
    }
    /// A preview is still being prepared. Other commands stay available.
    #[must_use]
    pub fn with_pending(mut self, pending: bool) -> Self {
        self.pending = pending;
        self
    }
    /// Makes all commands unavailable during a transfer.
    #[must_use]
    pub fn with_busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
    /// Chooses independent capabilities. Preview always occupies the name and image.
    #[must_use]
    pub fn with_actions(mut self, actions: impl IntoIterator<Item = AttachmentAction>) -> Self {
        self.actions.clear();
        for a in actions {
            if !self.actions.contains(&a) {
                if a == AttachmentAction::Preview {
                    self.actions.insert(0, a)
                } else {
                    self.actions.push(a)
                }
            }
        }
        self
    }
    fn enabled(&self, a: AttachmentAction) -> bool {
        !self.busy && (!self.pending || a != AttachmentAction::Preview)
    }
    fn detail(&self) -> String {
        let size = match self.size {
            Some(n) => file_size(n),
            None => "Size unknown".to_owned(),
        };
        if self.busy {
            format!("Busy · {size}")
        } else if self.pending {
            format!("Loading · {size}")
        } else {
            size
        }
    }
}

struct Tile {
    outer: Rect,
    main: Rect,
    tools: Vec<Rect>,
}

/// A wrapping, non-scrolling set of attachments. Tab and horizontal arrows visit each
/// available command. Apply changes to the draft only after checking the returned ID.
pub struct AttachmentTray {
    files: Vec<AttachmentItem>,
    controls: Controls<(String, AttachmentAction)>,
    tiles: Vec<Tile>,
    events: VecDeque<AttachmentEvent>,
}
impl AttachmentTray {
    /// Makes a tray in display order.
    pub fn new(items: impl IntoIterator<Item = AttachmentItem>) -> Self {
        let mut tray = Self {
            files: vec![],
            controls: Controls::new(),
            tiles: vec![],
            events: VecDeque::new(),
        };
        tray.set_items(items);
        tray
    }
    /// Reconciles by ID, keeping the first occurrence if an ID repeats.
    pub fn set_items(&mut self, items: impl IntoIterator<Item = AttachmentItem>) {
        let mut seen = HashSet::new();
        self.files = items
            .into_iter()
            .filter(|f| seen.insert(f.id.clone()))
            .collect();
        let keys = self
            .files
            .iter()
            .flat_map(|f| {
                f.actions
                    .iter()
                    .copied()
                    .filter(|&a| f.enabled(a))
                    .map(|a| (f.id.clone(), a))
            })
            .collect();
        self.controls.replace(keys);
        self.tiles.clear();
    }
    /// Takes one request in activation order.
    pub fn take_event(&mut self) -> Option<AttachmentEvent> {
        self.events.pop_front()
    }
    fn act(&mut self, at: Option<usize>) {
        if let Some((id, a)) = at.and_then(|i| self.controls.keys.get(i)) {
            use AttachmentAction::*;
            self.events.push_back(match a {
                Preview => AttachmentEvent::Preview(id.clone()),
                Remove => AttachmentEvent::Remove(id.clone()),
                Save => AttachmentEvent::Save(id.clone()),
                Reveal => AttachmentEvent::Reveal(id.clone()),
            })
        }
    }
    fn plan(&self, r: Rect, c: &UiContext<'_>) -> (Vec<Tile>, Size) {
        if self.files.is_empty() {
            return (vec![], Size::ZERO);
        }
        let s = c.theme.spacing;
        let gap = s.touch_gap.max(s.s2);
        let side = c.control_height();
        let line = crate::font::line_height(c.theme.type_scale.copy)
            .max(crate::font::line_height(c.theme.type_scale.meta));
        let main_h = (line * 2. + s.s1).max(side);
        let cols =
            (((r.width + gap) / (s.s8 * 8. + gap)).floor() as usize).clamp(1, self.files.len());
        let w = ((r.width + gap) / cols as f32 - gap).min(s.s8 * 11.);
        let inner = (w - 2. * gap).max(0.);
        let mut tiles = Vec::new();
        let mut y = r.y;
        for row in self.files.chunks(cols) {
            let mut height = 0f32;
            for (col, file) in row.iter().enumerate() {
                let x = r.x + col as f32 * (w + gap);
                let n = file
                    .actions
                    .iter()
                    .filter(|&&a| a != AttachmentAction::Preview)
                    .count();
                let reserve = n as f32 * (side + gap);
                // Leave the thumbnail and a readable text column when type grows.
                // Keep the breakpoint independent of incoming progress and size updates.
                let text_room = inner - reserve - main_h - s.s2;
                let stacked = n > 0
                    && (inner - reserve < s.s8 * 4. || text_room < c.theme.control_heights.md * 2.);
                let main = Rect::new(
                    x + gap,
                    y + gap,
                    if stacked { inner } else { inner - reserve },
                    main_h,
                );
                let origin = if stacked {
                    Point::new(main.x, main.bottom() + gap)
                } else {
                    Point::new(main.right() + gap, main.center().y - side * 0.5)
                };
                let (tools, size) = flow(origin, inner, side, gap, std::iter::repeat_n(side, n));
                let h = main_h + 2. * gap + if stacked { gap + size.height } else { 0. };
                height = height.max(h);
                tiles.push(Tile {
                    outer: Rect::new(x, y, w, h),
                    main,
                    tools,
                });
            }
            y += height + gap;
        }
        (
            tiles,
            Size::new((w + gap) * cols as f32 - gap, y - r.y - gap),
        )
    }
}
impl Widget for AttachmentTray {
    fn id(&self) -> WidgetId {
        self.controls.id
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        l.constrain(self.plan(Rect::new(0., 0., l.max_width, 0.), c).1)
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.tiles = self.plan(r, c).0;
        let mut root = LayoutNode::new(self.id(), "Attachments", WidgetRole::Container, r);
        let mut rects = vec![];
        for (f, tile) in self.files.iter().zip(&self.tiles) {
            let mut node = LayoutNode::new(f.identity, &f.name, WidgetRole::Surface, tile.outer);
            let mut tools = tile.tools.iter();
            if !f.actions.contains(&AttachmentAction::Preview) {
                node.children.push(
                    LayoutNode::new(f.identity.derived(0), &f.name, WidgetRole::Text, tile.main)
                        .with_semantics(
                            Semantics::new(AccessRole::StaticText)
                                .named(&f.name)
                                .described(f.detail()),
                        ),
                );
            }
            for &a in &f.actions {
                let rect = if a == AttachmentAction::Preview {
                    tile.main
                } else {
                    tools.next().copied().unwrap_or_default()
                };
                let enabled = f.enabled(a);
                let id = if enabled {
                    let id = self.controls.targets.ids[rects.len()];
                    rects.push(rect);
                    id
                } else {
                    f.identity.derived(a as u32 + 1)
                };
                let label = format!("{} {}", a.presentation().0, f.name);
                node.children.push(
                    LayoutNode::new(id, &label, WidgetRole::Control, rect)
                        .with_semantics(
                            Semantics::new(AccessRole::Button)
                                .named(&label)
                                .described(f.detail())
                                .disabled(!enabled),
                        )
                        .with_interactive(enabled),
                );
            }
            root.children.push(node);
        }
        self.controls.place(rects);
        root
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let t = c.theme;
        let (s, p) = (t.spacing, &t.palette);
        let radii = CornerRadii::all(t.radii.lg);
        let inner = radii.inner(s.s2);
        let targets = &self.controls.targets;
        let mut index = 0;
        for (f, tile) in self.files.iter().zip(&self.tiles) {
            canvas.fill_rounded_rect(tile.outer, radii, p.surface);
            canvas.stroke_rounded_rect(tile.outer, radii, t.border_width(), p.border);
            let mut tools = tile.tools.iter();
            for &a in &f.actions {
                let enabled = f.enabled(a);
                let r = if a == AttachmentAction::Preview {
                    tile.main
                } else {
                    tools.next().copied().unwrap_or_default()
                };
                if enabled {
                    if targets.pressed == Some(index) {
                        canvas.fill_rounded_rect(r, inner, p.press)
                    } else if targets.hover == Some(index) {
                        canvas.fill_rounded_rect(r, inner, p.hover)
                    }
                    targets.ring(canvas, index, inner, self.id(), c);
                    index += 1;
                }
                if a != AttachmentAction::Preview {
                    let icon = Rect::new(r.center().x - s.s2, r.center().y - s.s2, s.s4, s.s4);
                    super::icon::symbol(
                        canvas,
                        icon,
                        a.presentation().1,
                        if enabled { p.text } else { p.muted },
                        c,
                    );
                }
            }
            let r = tile.main;
            let d = r.height.min(r.width);
            let frame = Rect::new(r.x, r.y, d, d);
            if let Some(image) = f.thumbnail.as_ref().filter(|v| !v.is_empty()) {
                let natural = Size::new(image.width() as f32, image.height() as f32);
                let rect = ContentFit::Contain.bounds(natural, frame);
                canvas.draw_shared_image(image, rect, rect, inner, 1.);
            } else {
                draw_explorer_icon(canvas, frame, &f.name, false, t)
            }
            let x = frame.right() + s.s2;
            let name = Rect::new(x, r.y, (r.right() - x).max(0.), r.height * 0.5);
            let short = short_name(&f.name, name.width, t.type_scale.copy);
            super::label(
                canvas,
                name,
                short.as_deref().unwrap_or(&f.name),
                t.type_scale.copy,
                p.text,
                false,
            );
            super::label(
                canvas,
                Rect {
                    y: name.bottom(),
                    ..name
                },
                &f.detail(),
                t.type_scale.meta,
                p.muted,
                false,
            );
        }
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let (response, at) = self.controls.event(e, c);
        self.act(at);
        response
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        let (response, at) = self.controls.access(id, a);
        self.act(at);
        response
    }
}
