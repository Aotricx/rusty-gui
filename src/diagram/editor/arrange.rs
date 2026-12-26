//! Lines the selection up, mirrors it, locks it and hands its look on.

use super::super::geom::{pivot, raw_bounds, rot, union_bounds};
use super::super::rough::P;
use super::super::scene::{Element, ElementKind};
use super::{DiagramMessage, DiagramState, Style, StyleProp, set_linear_points};
use std::collections::HashMap;

/// Where the selected shapes line up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// At their left edges.
    Left,
    /// At their middles, one above the other.
    Center,
    /// At their right edges.
    Right,
    /// At their top edges.
    Top,
    /// At their middles, side by side.
    Middle,
    /// At their bottom edges.
    Bottom,
}

/// What moves as one: the ids and the box around them.
type Unit = (Vec<String>, (f64, f64, f64, f64));

impl DiagramState {
    /// The groups and single shapes of the selection.
    fn units(&self) -> Vec<Unit> {
        let mut order: Vec<Vec<String>> = Vec::new();
        let mut by_group: HashMap<String, usize> = HashMap::new();
        for e in self.selected_elements() {
            let known = e.group_ids.last().and_then(|g| by_group.get(g).copied());
            if let Some(i) = known {
                order[i].push(e.id.clone());
                continue;
            }
            if let Some(g) = e.group_ids.last() {
                by_group.insert(g.clone(), order.len());
            }
            order.push(vec![e.id.clone()]);
        }
        order
            .into_iter()
            .filter_map(|ids| {
                let around = union_bounds(ids.iter().filter_map(|id| self.scene.element(id)))?;
                Some((ids, around))
            })
            .collect()
    }
    /// How many things of the selection can be lined up: a group counts as one.
    pub fn arrangeable(&self) -> usize {
        self.units().len()
    }
    fn move_units(&mut self, moves: Vec<(Vec<String>, P)>) {
        self.edit(|s| {
            let mut all = Vec::new();
            for (ids, (dx, dy)) in moves {
                let ids = s.with_bound_text(&ids);
                for id in &ids {
                    if let Some(e) = s.scene.element_mut(id) {
                        e.x += dx;
                        e.y += dy;
                        e.touch();
                    }
                }
                all.extend(ids);
            }
            s.update_bindings(&all);
        });
    }
    /// Lines up two or more selected shapes or groups.
    pub fn align(&mut self, how: Align) {
        let units = self.units();
        let all = units
            .iter()
            .map(|u| u.1)
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)));
        let Some(all) = all.filter(|_| units.len() > 1) else {
            return;
        };
        let moves = units
            .into_iter()
            .map(|(ids, b)| {
                let by = match how {
                    Align::Left => (all.0 - b.0, 0.),
                    Align::Center => ((all.0 + all.2 - b.0 - b.2) / 2., 0.),
                    Align::Right => (all.2 - b.2, 0.),
                    Align::Top => (0., all.1 - b.1),
                    Align::Middle => (0., (all.1 + all.3 - b.1 - b.3) / 2.),
                    Align::Bottom => (0., all.3 - b.3),
                };
                (ids, by)
            })
            .collect();
        self.move_units(moves);
    }
    /// Makes the room between three or more selected shapes or groups the same, side by side
    /// or one below the other. The outermost two stay.
    pub fn distribute(&mut self, side_by_side: bool) {
        let mut units = self.units();
        if units.len() < 3 {
            return;
        }
        let span = |b: &(f64, f64, f64, f64)| if side_by_side { (b.0, b.2) } else { (b.1, b.3) };
        units.sort_by(|a, b| {
            let middle = |u: &Unit| span(&u.1).0 + span(&u.1).1;
            middle(a).total_cmp(&middle(b))
        });
        let start = units.iter().map(|u| span(&u.1).0).fold(f64::MAX, f64::min);
        let end = units.iter().map(|u| span(&u.1).1).fold(f64::MIN, f64::max);
        let filled: f64 = units.iter().map(|u| span(&u.1).1 - span(&u.1).0).sum();
        let gap = (end - start - filled) / (units.len() - 1) as f64;
        let mut at = start;
        let moves = units
            .into_iter()
            .map(|(ids, b)| {
                let (low, high) = span(&b);
                let by = at - low;
                at += high - low + gap;
                (ids, if side_by_side { (by, 0.) } else { (0., by) })
            })
            .collect();
        self.move_units(moves);
    }
    /// Mirrors the selection, left to right or top to bottom. Writing stays readable.
    pub fn flip(&mut self, left_to_right: bool) {
        let Some(all) = union_bounds(self.selected_elements()) else {
            return;
        };
        let c = ((all.0 + all.2) / 2., (all.1 + all.3) / 2.);
        let mirror = |p: P| {
            if left_to_right {
                (2. * c.0 - p.0, p.1)
            } else {
                (p.0, 2. * c.1 - p.1)
            }
        };
        let ids = self.selection.clone();
        self.edit(|s| {
            for id in &ids {
                let Some(e) = s.scene.element_mut(id) else {
                    continue;
                };
                if e.points.is_empty() {
                    let (from, to) = (e.center(), mirror(e.center()));
                    e.x += to.0 - from.0;
                    e.y += to.1 - from.1;
                    if e.kind != ElementKind::Text {
                        e.angle = -e.angle;
                    }
                    if e.kind == ElementKind::Image {
                        if left_to_right {
                            e.scale.0 = -e.scale.0;
                        } else {
                            e.scale.1 = -e.scale.1;
                        }
                    }
                } else {
                    let turn = pivot(e);
                    let (x, y, angle) = (e.x, e.y, e.angle);
                    let abs: Vec<P> = e
                        .points
                        .iter()
                        .map(|&(px, py)| mirror(rot((x + px, y + py), turn, angle)))
                        .collect();
                    e.angle = 0.;
                    set_linear_points(e, &abs);
                }
                e.touch();
            }
            for id in &ids {
                for is_end in [false, true] {
                    s.unhold(id, is_end);
                }
            }
            s.update_bindings(&ids);
        });
    }
    /// An elbow arrow finds the nearest side again.
    fn unhold(&mut self, id: &str, is_end: bool) {
        let end = self.scene.element(id).filter(|e| e.elbowed).and_then(|e| {
            let p = if is_end {
                e.points.last()
            } else {
                e.points.first()
            };
            p.map(|p| (e.x + p.0, e.y + p.1))
        });
        if let Some(p) = end {
            self.hold(id, is_end, p);
        }
    }

    /// Keeps the selection from being picked or moved by accident.
    pub fn lock_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        let ids = self.with_bound_text(&self.selection.clone());
        self.edit(|s| s.set_locked(&ids, true));
        self.set_selection(Vec::new());
    }
    fn set_locked(&mut self, ids: &[String], locked: bool) {
        for id in ids {
            if let Some(e) = self.scene.element_mut(id) {
                e.locked = locked;
                e.touch();
            }
        }
    }
    /// The locked shape at a place of the scene, with what is locked together with it.
    pub(in crate::diagram) fn locked_at(&self, p: P) -> Option<Vec<String>> {
        let tol = 8. / self.zoom;
        let mut found = self.scene.elements.iter().rev();
        let e = found.find(|e| !e.is_deleted && super::super::geom::hit(e, p, tol))?;
        e.locked.then(|| self.expand_groups(vec![e.id.clone()]))
    }
    /// Unlocks these shapes and selects them; without any, everything that is locked.
    pub fn unlock(&mut self, ids: Option<Vec<String>>) {
        let ids = ids.unwrap_or_else(|| {
            let all = self.scene.visible().filter(|e| e.locked);
            all.map(|e| e.id.clone()).collect()
        });
        let all = self.with_bound_text(&ids);
        self.edit(|s| s.set_locked(&all, false));
        let free = |id: &String| {
            self.scene
                .element(id)
                .is_some_and(|e| e.container_id.is_none())
        };
        let chosen = ids.iter().filter(|id| free(id)).cloned().collect();
        self.set_selection(chosen);
    }
    /// Whether anything is locked.
    pub fn has_locked(&self) -> bool {
        self.scene.visible().any(|e| e.locked)
    }

    /// Remembers the look of the first selected shape for [`paste_style`](Self::paste_style).
    pub fn copy_style(&mut self) {
        let look = self.selected_elements().first().map(|e| {
            let label = self.label_of(e);
            Style::of(e, label, &self.style)
        });
        if look.is_some() {
            self.copied_style = look;
        }
    }
    /// Whether a look was copied.
    pub fn has_copied_style(&self) -> bool {
        self.copied_style.is_some()
    }
    /// Gives the selection the look copied before.
    pub fn paste_style(&mut self) {
        let Some(look) = self
            .copied_style
            .clone()
            .filter(|_| !self.selection.is_empty())
        else {
            return;
        };
        let keep = self.style.clone();
        self.edit(|s| {
            for prop in look.props() {
                s.apply_style(prop);
            }
        });
        self.style = keep;
    }
    /// The text a shape or an arrow carries.
    pub(in crate::diagram) fn label_of(&self, e: &Element) -> Option<&Element> {
        let id = e.bound_elements.iter().find(|(_, t)| t == "text")?;
        self.scene.element(&id.0).filter(|t| !t.is_deleted)
    }

    /// Removes everything, which can be taken back.
    pub fn clear(&mut self) {
        let ids: Vec<String> = self.scene.visible().map(|e| e.id.clone()).collect();
        if ids.is_empty() {
            return;
        }
        self.edit(|s| s.delete_ids(&ids));
        self.set_selection(Vec::new());
    }
    /// Sets the color behind the drawing. White is the surface of the theme.
    pub fn set_canvas_color(&mut self, color: &str) {
        if self.scene.app_state.view_background_color == color {
            return;
        }
        self.scene.app_state.view_background_color = color.to_owned();
        self.revision += 1;
        self.outbox.push(DiagramMessage::Changed);
    }
    /// Changes the look for now. [`settle`](Self::settle) makes one step of all that was tried.
    pub(in crate::diagram) fn try_style(&mut self, prop: StyleProp) {
        self.checkpoint();
        self.apply_style(prop);
    }
    /// Ends what [`try_style`](Self::try_style) began.
    pub(in crate::diagram) fn settle(&mut self) {
        self.finish();
    }
    /// Selects what lies at a place of the view for its menu; nothing where nothing lies.
    pub(in crate::diagram) fn point_at(&mut self, at: crate::Point) {
        self.pointer = at;
        if self.tool != super::Tool::Select {
            self.set_tool(super::Tool::Select);
        }
        let hit = self.hit_test(self.to_scene(at));
        match hit {
            Some(id) if self.selection.contains(&id) => {}
            Some(id) => {
                let all = self.expand_groups(vec![id]);
                self.set_selection(all);
            }
            None => self.set_selection(Vec::new()),
        }
    }
    /// The box around the selection, in the scene.
    pub(in crate::diagram) fn selection_bounds(&self) -> Option<(f64, f64, f64, f64)> {
        self.selected_elements()
            .into_iter()
            .map(raw_bounds)
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
    }
}

impl Style {
    /// The look of an element and its label. What neither has is taken from `other`.
    pub(in crate::diagram) fn of(e: &Element, label: Option<&Element>, other: &Style) -> Self {
        let mut s = other.clone();
        s.stroke_color.clone_from(&e.stroke_color);
        s.opacity = e.opacity;
        if e.kind != ElementKind::Text {
            s.background_color.clone_from(&e.background_color);
            s.fill_style.clone_from(&e.fill_style);
            s.stroke_width = e.stroke_width;
            s.stroke_style.clone_from(&e.stroke_style);
            s.roughness = e.roughness;
        }
        if e.kind == ElementKind::Arrow {
            s.arrow = super::ArrowKind::of(e);
            s.start_arrowhead.clone_from(&e.start_arrowhead);
            s.end_arrowhead.clone_from(&e.end_arrowhead);
        } else if e.kind != ElementKind::Text {
            s.rounded = e.roundness.is_some();
        }
        if let Some(t) = label.or((e.kind == ElementKind::Text).then_some(e)) {
            s.font = super::super::DiagramFont::of(t.font_family);
            s.font_size = t.font_size;
            s.text_align.clone_from(&t.text_align);
            s.vertical_align.clone_from(&t.vertical_align);
        }
        s
    }
    fn props(&self) -> [StyleProp; 15] {
        [
            StyleProp::StrokeColor(self.stroke_color.clone()),
            StyleProp::Background(self.background_color.clone()),
            StyleProp::FillStyle(self.fill_style.clone()),
            StyleProp::StrokeWidth(self.stroke_width),
            StyleProp::StrokeStyle(self.stroke_style.clone()),
            StyleProp::Roughness(self.roughness),
            StyleProp::Opacity(self.opacity),
            StyleProp::Rounded(self.rounded),
            StyleProp::Font(self.font),
            StyleProp::FontSize(self.font_size),
            StyleProp::TextAlign(self.text_align.clone()),
            StyleProp::VerticalAlign(self.vertical_align.clone()),
            StyleProp::Arrow(self.arrow),
            StyleProp::StartArrowhead(self.start_arrowhead.clone()),
            StyleProp::EndArrowhead(self.end_arrowhead.clone()),
        ]
    }
}
