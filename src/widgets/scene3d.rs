//! Retained orthographic 3D scenes with CPU queries and anchored controls.
mod cut;
pub use cut::Plane3d;
mod data;
mod handles;
pub use handles::{Handle3d, HandleEvent3d, HandlePhase3d};
mod input;
mod math;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub(crate) mod native;
mod pick;
mod render;
#[cfg(target_arch = "wasm32")]
mod web;
use crate::{scene::ImageData, untrusted::display_text, *};
use data::{Bounds, Instance, Tree};
pub use data::{Line3d, Mesh3d, SceneError};
use math::*;
pub use math::{Camera3d, Transform3d, View3d};
pub use pick::{Kind3d, Pick3d, Projection3d, Target3d};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
/// Renderer that supplied an offscreen picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Backend3d {
    /// Depth-buffered CPU drawing.
    Software,
    /// Apple Metal.
    Metal,
    /// Desktop OpenGL on Linux or Windows.
    OpenGl,
}
/// Per-placement appearance. Preview signs and hatching remain visible without hue.
#[derive(Default, Debug, Copy, Clone, Eq, PartialEq)]
pub enum Material3d {
    /// Opaque shaded surface.
    #[default]
    Solid,
    /// Transparent addition marked with plus signs.
    Added,
    /// Transparent removal marked with minus signs and hatching.
    Removed,
}
struct Anchor {
    point: V,
    offset: Point,
    size: Size,
    child: Box<dyn Widget>,
    rect: Option<Rect>,
}
struct Flight {
    from: Camera3d,
    to: Camera3d,
    elapsed: f32,
}
struct Drag {
    start: Point,
    last: Point,
    pivot: V,
    pan: bool,
    region: bool,
    moved: bool,
}
/// A focusable Z-up viewport. Drag to orbit, Shift-drag to pan,
/// Alt-drag for a window or crossing, Home to fit. Page keys walk objects.
pub struct Scene3d {
    id: WidgetId,
    label: String,
    rect: Rect,
    camera: Camera3d,
    fit_pending: bool,
    meshes: BTreeMap<u32, Mesh3d>,
    colors: BTreeMap<u32, Color>,
    materials: BTreeMap<u32, Material3d>,
    instances: BTreeMap<u32, Instance>,
    plane: Option<Plane3d>,
    sections: BTreeMap<u32, Mesh3d>,
    section_limit: usize,
    section_error: Option<SceneError>,
    tree: Tree,
    selected: BTreeSet<Target3d>,
    hover: Option<Target3d>,
    last_pick: Option<Pick3d>,
    handles: Vec<handles::Control>,
    edit: Option<handles::Edit>,
    handle_events: std::collections::VecDeque<HandleEvent3d>,
    anchors: Vec<Anchor>,
    focused_anchor: Option<WidgetId>,
    capture: Option<WidgetId>,
    flight: Option<Flight>,
    drag: Option<Drag>,
    edges: bool,
    hidden: bool,
    pixel_limit: usize,
    work_limit: u64,
    grid: bool,
    cache: RefCell<Option<render::Frame>>,
}
impl Scene3d {
    /// Empty scene. The first layout fits the installed instances.
    pub fn new(label: impl AsRef<str>) -> Self {
        Self {
            id: WidgetId::next(),
            label: display_text(label.as_ref()).into_owned(),
            rect: Rect::ZERO,
            camera: Camera3d::default(),
            fit_pending: true,
            meshes: BTreeMap::new(),
            colors: BTreeMap::new(),
            materials: BTreeMap::new(),
            instances: BTreeMap::new(),
            plane: None,
            sections: BTreeMap::new(),
            section_limit: 2_000_000,
            section_error: None,
            tree: Tree::default(),
            selected: BTreeSet::new(),
            hover: None,
            last_pick: None,
            handles: vec![],
            edit: None,
            handle_events: Default::default(),
            anchors: vec![],
            focused_anchor: None,
            capture: None,
            flight: None,
            drag: None,
            edges: true,
            hidden: false,
            pixel_limit: 16_000_000,
            work_limit: 500_000_000,
            grid: false,
            cache: RefCell::new(None),
        }
    }
    fn child_context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let mut child = *ctx;
        if ctx.is_focused(self.id) && self.focused_anchor.is_some() {
            child.focused = self.focused_anchor
        }
        child
    }
    fn invalidate(&mut self) {
        self.cache.get_mut().take();
    }
    /// Camera snapshot suitable for saving and restoring.
    pub fn camera(&self) -> Camera3d {
        self.camera
    }
    /// Set camera immediately. Returns false for invalid parameters.
    pub fn set_camera(&mut self, c: Camera3d) -> bool {
        if !valid(c.target) || !(1e-30..=1e33).contains(&c.height) || !c.axes.into_iter().all(valid)
        {
            return false;
        }
        self.camera = c;
        self.flight = None;
        self.fit_pending = false;
        self.invalidate();
        true
    }
    /// Orient immediately, keeping current framing or the initial fit.
    pub fn set_view(&mut self, v: View3d) {
        self.camera.orient(v);
        self.flight = None;
        self.invalidate()
    }
    /// Begin a shortest-arc transition. In reduced motion apply immediately.
    pub fn transition(&mut self, v: View3d, theme: &Theme) {
        let mut to = self.camera;
        to.orient(v);
        if theme.motion.reduced {
            self.set_view(v)
        } else {
            self.flight = Some(Flight {
                from: self.camera,
                to,
                elapsed: 0.,
            })
        }
    }
    /// Turn toward the picked surface and center the point on the screen.
    pub fn face_view(&mut self, hit: Pick3d, theme: &Theme) -> bool {
        let mut to = self.camera;
        if !valid(hit.point) || !to.look_at(hit.normal) {
            return false;
        }
        to.target = hit.point;
        if theme.motion.reduced {
            self.set_camera(to)
        } else {
            self.flight = Some(Flight {
                from: self.camera,
                to,
                elapsed: 0.,
            });
            true
        }
    }
    /// Center and fit all instances with a ten percent margin.
    pub fn fit(&mut self) {
        self.flight = None;
        self.fit_pending = true;
        if self.rect.is_empty() {
            return;
        }
        if let Some(b) = self.tree.bounds() {
            self.camera.target = b.center();
            let view = Transform3d {
                rows: self.camera.axes,
                offset: [0.; 3],
            }
            .bounds(b);
            let size = sub(view.hi, view.lo);
            let span = size[1].max(size[0] * f64::from(self.rect.height / self.rect.width));
            if span > 0. {
                self.camera.height = (span * 1.1).clamp(1e-30, 1e33)
            }
            self.fit_pending = false;
            self.invalidate()
        }
    }
    /// Sets the opaque surface color of an existing placement. Alpha is ignored.
    /// Pass `None` to restore the theme. Selection, hover, section hatching and
    /// change previews keep their theme colors. Removing the placement forgets its color.
    pub fn set_color(&mut self, id: u32, color: Option<Color>) {
        let color = color.map(|c| Color::rgb(c.r, c.g, c.b));
        if !self.instances.contains_key(&id) || self.colors.get(&id).copied() == color {
            return;
        }
        if let Some(c) = color {
            self.colors.insert(id, c);
        } else {
            self.colors.remove(&id);
        }
        self.invalidate();
    }
    /// Change one placement without uploading its geometry again.
    pub fn set_material(&mut self, id: u32, material: Material3d) -> Result<(), SceneError> {
        if !self.instances.contains_key(&id) {
            return Err(SceneError::Missing);
        }
        if material == Material3d::Solid {
            self.materials.remove(&id);
        } else {
            self.materials.insert(id, material);
        }
        self.invalidate();
        Ok(())
    }
    /// Current appearance of an instance. Defaults to opaque.
    pub fn material(&self, id: u32) -> Material3d {
        self.materials.get(&id).copied().unwrap_or_default()
    }
    /// Show explicit edges and section contours, optionally dashing occluded spans.
    /// Contours have no edge ID and never become pick or snap targets.
    pub fn set_edges(&mut self, show: bool, hidden: bool) {
        self.edges = show;
        self.hidden = hidden;
        self.invalidate()
    }
    /// Set the maximum attachment area and software work per frame.
    /// Area defaults to 16 million pixels. The software guard counts triangle
    /// bounding-box samples and major-axis line steps (500 million by default).
    /// Exceeding the work limit shows a diagnostic instead of a partial scene.
    pub fn set_draw_budget(&mut self, pixels: usize, work: u64) {
        self.pixel_limit = pixels.max(1);
        self.work_limit = work;
        self.invalidate()
    }
    /// Last laid out rectangle, used by camera and hit queries.
    pub fn viewport(&self) -> Rect {
        self.rect
    }
    /// Toggle a Z-zero reference grid.
    pub fn set_grid(&mut self, show: bool) {
        self.grid = show;
        self.invalidate()
    }
    /// Selected object IDs.
    pub fn selection(&self) -> impl Iterator<Item = Target3d> + '_ {
        self.selected.iter().copied()
    }
    /// Replace the selection, ignoring stale IDs.
    pub fn select(&mut self, targets: impl IntoIterator<Item = Target3d>) {
        self.selected = targets.into_iter().filter(|t| self.exists(*t)).collect();
        self.invalidate()
    }
    /// Currently highlighted object.
    pub fn hover(&self) -> Option<Target3d> {
        self.hover
    }
    /// Override hover, for example from a linked list.
    pub fn set_hover(&mut self, t: Option<Target3d>) {
        let t = t.filter(|&v| self.exists(v));
        if self.hover != t {
            self.hover = t;
            self.invalidate()
        }
    }
    /// Consume the most recent pointer hit.
    pub fn take_pick(&mut self) -> Option<Pick3d> {
        self.last_pick.take()
    }
    /// Center a live child on a world point plus a screen-space offset.
    /// A leader follows the anchor. Hidden anchors leave layout and input.
    pub fn anchor(
        &mut self,
        point: [f64; 3],
        offset: Point,
        size: Size,
        child: impl Widget + 'static,
    ) -> WidgetId {
        let id = child.id();
        self.anchors.push(Anchor {
            point,
            offset,
            size,
            child: Box::new(child),
            rect: None,
        });
        id
    }
    /// Move a mounted anchor without replacing its child.
    pub fn move_anchor(&mut self, id: WidgetId, p: [f64; 3]) {
        if let Some(a) = self.anchors.iter_mut().find(|a| a.child.id() == id) {
            a.point = p
        }
    }
    /// Detach an anchored child.
    pub fn remove_anchor(&mut self, id: WidgetId) {
        if self.focused_anchor == Some(id) {
            self.focused_anchor = None
        }
        self.anchors.retain(|a| a.child.id() != id);
        if self.capture == Some(id) {
            self.capture = None
        }
    }
}
impl Widget for Scene3d {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let u = ctx.theme.spacing.s8;
        c.constrain(Size::new(20. * u, 14. * u))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if self.rect != r {
            self.rect = r;
            self.invalidate()
        }
        if self.fit_pending {
            self.fit()
        }
        let value = self.selection().next().map_or_else(
            || "No selection".into(),
            |t| {
                format!(
                    "{} selected, {:?} {} in {}",
                    self.selected.len(),
                    t.kind,
                    t.id,
                    t.instance
                )
            },
        );
        let [right, _, eye] = self.camera.axes;
        let azimuth = if eye[0].hypot(eye[1]) < 1e-8 {
            right[1].atan2(right[0])
        } else {
            eye[0].atan2(-eye[1])
        };
        let elevation = eye[2].atan2(eye[0].hypot(eye[1]));
        let value = format!(
            "{value}. Azimuth {:.0}°, elevation {:.0}°, view height {:.3}",
            azimuth.to_degrees().rem_euclid(360.),
            elevation.to_degrees(),
            self.camera.height
        );
        let description = "Arrows turn, Shift and arrows pan, plus and minus zoom, Home fits, Page Up and Down select objects.";
        let semantics = Semantics::new(AccessRole::Image)
            .named(&self.label)
            .with_role_description("3D view")
            .with_text_value(value)
            .described(description);
        let mut node = LayoutNode::new(self.id, &self.label, WidgetRole::Control, r)
            .with_interactive(true)
            .with_view_gestures()
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_semantics(semantics);
        for i in 0..self.anchors.len() {
            let p = self.project(self.anchors[i].point);
            let child_ctx = self.child_context(ctx);
            let a = &mut self.anchors[i];
            if !p.visible {
                if a.rect.take().is_some() {
                    a.child.handle_event(&Event::FocusLost, ctx);
                }
                if self.focused_anchor == Some(a.child.id()) {
                    self.focused_anchor = None
                }
                if self.capture == Some(a.child.id()) {
                    self.capture = None
                }
                continue;
            }
            let w = a.size.width.max(ctx.control_height()).min(r.width);
            let h = a.size.height.max(ctx.control_height()).min(r.height);
            let x = (p.screen.x + a.offset.x - w * 0.5)
                .max(r.x)
                .min(r.right() - w);
            let y = (p.screen.y + a.offset.y - h * 0.5)
                .max(r.y)
                .min(r.bottom() - h);
            let child = Rect::new(x, y, w, h);
            a.rect = Some(child);
            node.children.push(a.child.layout(child, &child_ctx))
        }
        self.layout_handles(ctx, &mut node);
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let r = self.rect;
        if r.is_empty() || c.current_clip().intersection(&r).is_none() {
            return;
        }
        c.push_clip(r);
        self.draw(c, t);
        if let Some(d) = self.drag.as_ref().filter(|d| d.region && d.moved) {
            let b = input::region(d.start, d.last);
            c.fill_rect(b, t.palette.accent.with_alpha(0.15));
        }
        for a in &self.anchors {
            if let Some(b) = a.rect {
                let p = self.project(a.point).screen;
                c.draw_line(p, b.center(), t.border_width(), t.palette.text);
                c.fill_circle(p, t.spacing.s1, t.palette.text);
                c.fill_circle(p, t.spacing.s0_5, t.palette.surface);
                a.child.paint(c, &self.child_context(ctx))
            }
        }
        self.paint_handles(c, ctx);
        c.pop_clip();
        if ctx.is_focus_visible(self.id) && self.focused_anchor.is_none() {
            c.draw_focus_ring(
                r,
                CornerRadii::ZERO,
                t.focus_width,
                t.focus_offset,
                t.palette.focus,
            )
        }
    }
    fn wants_tick(&self) -> bool {
        self.flight.is_some()
            || self
                .anchors
                .iter()
                .any(|a| a.rect.is_some() && a.child.wants_tick())
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        self.input(e, c)
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.anchors
            .iter()
            .filter(|a| a.rect.is_some())
            .find_map(|a| a.child.ime_cursor_rect(&self.child_context(c)))
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(response) = self.grip_access(id, action) {
            return response;
        }
        let child_ctx = self.child_context(c);
        for a in &mut self.anchors {
            if a.rect.is_some() {
                let r = a.child.handle_accessibility_action(id, action, &child_ctx);
                if r.request_focus {
                    self.focused_anchor = Some(a.child.id())
                }
                if r.handled {
                    return r;
                }
            }
        }
        crate::widget::keyboard_action(self, id, action, c)
    }
}
