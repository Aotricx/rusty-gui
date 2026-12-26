//! Frames that hold shapes: who lies in which, their names, and taking one away.

use super::super::frame;
use super::super::geom::{raw_bounds, union_bounds};
use super::super::scene::{Element, ElementKind};
use super::DiagramState;

fn middle_in(e: &Element, frame: &Element) -> bool {
    let b = raw_bounds(e);
    let (x, y) = ((b.0 + b.2) / 2., (b.1 + b.3) / 2.);
    x >= frame.x && x <= frame.x + frame.width && y >= frame.y && y <= frame.y + frame.height
}
fn all_in(e: &Element, frame: &Element) -> bool {
    let b = raw_bounds(e);
    b.0 >= frame.x
        && b.1 >= frame.y
        && b.2 <= frame.x + frame.width
        && b.3 <= frame.y + frame.height
}

impl DiagramState {
    /// `ids` with what lies in those of them that are frames.
    pub(super) fn with_contents(&self, ids: &[String]) -> Vec<String> {
        let mut out = ids.to_vec();
        let holds = |id: &String| {
            let e = self.scene.element(id);
            e.is_some_and(|e| e.kind == ElementKind::Frame)
        };
        let frames: Vec<&String> = ids.iter().filter(|id| holds(id)).collect();
        if frames.is_empty() {
            return out;
        }
        for e in self.scene.visible() {
            if e.frame_id.as_ref().is_some_and(|f| frames.contains(&f)) && !out.contains(&e.id) {
                out.push(e.id.clone());
            }
        }
        out
    }
    /// The frame that `e` lies in now. It stays in its own while its middle does.
    fn frame_for(&self, e: &Element) -> Option<String> {
        let own = frame::around(&self.scene, e).filter(|f| middle_in(e, f));
        let found = own.or_else(|| {
            let mut frames = self.scene.elements.iter().rev();
            frames.find(|f| f.kind == ElementKind::Frame && !f.is_deleted && middle_in(e, f))
        });
        found.map(|f| f.id.clone())
    }
    /// Shapes that were made or moved join the frame they lie in now, and leave the one they
    /// left. A frame that was made or resized takes in what lies in it.
    pub(super) fn settle_frames(&mut self, ids: &[String]) {
        if !self.scene.visible().any(|e| e.kind == ElementKind::Frame) {
            return;
        }
        let mut now: Vec<(String, Option<String>)> = Vec::new();
        for e in self.scene.visible() {
            if e.kind == ElementKind::Frame || e.container_id.is_some() {
                continue;
            }
            if ids.contains(&e.id) {
                let frame = self.frame_for(e);
                if frame != e.frame_id {
                    now.push((e.id.clone(), frame));
                }
            }
        }
        for (id, frame) in now {
            self.put_in_frame(&id, frame);
        }
    }
    /// The contents of a frame after its edges moved.
    pub(super) fn fill_frame(&mut self, id: &str) {
        let Some(f) = self.scene.element(id).cloned() else {
            return;
        };
        if f.kind != ElementKind::Frame {
            return;
        }
        let mut now = Vec::new();
        for e in self.scene.visible() {
            if e.kind == ElementKind::Frame || e.container_id.is_some() {
                continue;
            }
            if e.frame_id.as_deref() == Some(id) {
                if !middle_in(e, &f) {
                    now.push((e.id.clone(), None));
                }
            } else if frame::around(&self.scene, e).is_none() && all_in(e, &f) {
                now.push((e.id.clone(), Some(id.to_owned())));
            }
        }
        for (e, frame) in now {
            self.put_in_frame(&e, frame);
        }
    }
    fn put_in_frame(&mut self, id: &str, frame: Option<String>) {
        let ids = self.with_bound_text(&[id.to_owned()]);
        for id in &ids {
            if let Some(e) = self.scene.element_mut(id) {
                e.frame_id.clone_from(&frame);
                e.touch();
            }
        }
        // The line of the frame lies over what it holds.
        let place = |s: &Self, id: &str| s.scene.elements.iter().position(|e| e.id == id);
        for id in &ids {
            let Some(to) = frame.as_ref().and_then(|f| place(self, f)) else {
                return;
            };
            if let Some(at) = place(self, id).filter(|at| *at > to) {
                let e = self.scene.elements.remove(at);
                self.scene.elements.insert(to, e);
            }
        }
    }
    /// Whether the selection is one frame or several and nothing else.
    pub fn frames_selected(&self) -> bool {
        let sel = self.selected_elements();
        !sel.is_empty() && sel.iter().all(|e| e.kind == ElementKind::Frame)
    }
    /// Draws a frame around the selection.
    pub fn frame_selection(&mut self) {
        let sel = self.selected_elements();
        if sel.is_empty() || sel.iter().any(|e| e.kind == ElementKind::Frame) {
            return;
        }
        let Some((x0, y0, x1, y1)) = union_bounds(sel) else {
            return;
        };
        let room = 16.;
        let mut id = String::new();
        self.edit(|s| {
            let mut f = s.make_element(ElementKind::Frame, (x0 - room, y0 - room));
            f.width = x1 - x0 + 2. * room;
            f.height = y1 - y0 + 2. * room;
            id.clone_from(&f.id);
            let ids = s.selection.clone();
            s.scene.elements.push(f);
            for e in ids {
                s.put_in_frame(&e, Some(id.clone()));
            }
        });
        self.set_selection(vec![id]);
    }
    /// Takes the selected frames away and keeps what lies in them.
    pub fn remove_frames(&mut self) {
        if !self.frames_selected() {
            return;
        }
        let frames = self.selection.clone();
        let held: Vec<String> = self
            .scene
            .visible()
            .filter(|e| e.frame_id.as_ref().is_some_and(|f| frames.contains(f)))
            .map(|e| e.id.clone())
            .collect();
        self.edit(|s| {
            for id in &held {
                if let Some(e) = s.scene.element_mut(id) {
                    e.frame_id = None;
                    e.touch();
                }
            }
            s.delete_ids(&frames);
        });
        self.set_selection(held);
    }
    /// The name of the frame `id`, as it was given.
    pub(in crate::diagram) fn frame_name(&self, id: &str) -> Option<&str> {
        let e = self.scene.element(id)?;
        (e.kind == ElementKind::Frame).then(|| frame::name(e))
    }
    /// Names the frame `id`.
    pub fn name_frame(&mut self, id: &str, name: &str) {
        self.edit(|s| {
            if let Some(e) = s.scene.element_mut(id) {
                if e.kind == ElementKind::Frame && frame::name(e) != name.trim() {
                    frame::set_name(e, name);
                    e.touch();
                }
            }
        });
    }
}
