//! A live appearance picker with keyboard navigation and an editable accent seed.

use super::{Control, label};
use crate::theme_presets::{BUILTIN_PRESETS, ThemeSelection, valid_accent};
use crate::{
    AccessAction, AccessRole, Button, Canvas, ClipPolicy, Color, Constraints, CornerRadii,
    CornerStyle, Density, Event, EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton,
    Point, Rect, Semantics, Size, TextBox, Theme, ThemeMode, UiContext, Widget, WidgetId,
    WidgetRole, font,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Preset(usize),
    Mode(ThemeMode),
    Corners(CornerStyle),
    Off,
    Standard,
    Lively,
    Density(Density),
    Hex,
    Reset,
}

impl Action {
    fn selected(self, s: &ThemeSelection) -> bool {
        match self {
            Self::Preset(i) => s.preset_index == i,
            Self::Mode(m) => s.mode == m,
            Self::Corners(c) => s.corners == c,
            Self::Off => s.reduced_motion,
            Self::Standard => !s.reduced_motion && !s.lively_motion,
            Self::Lively => !s.reduced_motion && s.lively_motion,
            Self::Density(d) => s.density == d,
            Self::Hex | Self::Reset => false,
        }
    }
}

struct OptionTile {
    action: Action,
    name: &'static str,
    control: Control,
}

impl OptionTile {
    fn new(name: &'static str, action: Action) -> Self {
        Self {
            action,
            name,
            control: Control::new(),
        }
    }

    fn colors(&self, ctx: &UiContext<'_>) -> (Color, Color) {
        let p = &ctx.theme.palette;
        let c = &self.control;
        if c.disabled {
            (p.muted, p.bg)
        } else if c.hovered && c.pressed {
            (p.text, p.press)
        } else if c.hovered {
            (p.text, p.hover)
        } else {
            (p.text, p.surface)
        }
    }

    fn paint(
        &self,
        canvas: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
        selected: bool,
        previews: &[Swatch],
    ) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let c = &self.control;
        let r = c.visual(ctx);
        let radii = CornerRadii::all(if matches!(self.action, Action::Preset(_)) {
            t.radii.md
        } else {
            t.radii.control()
        });
        let (ink, fill) = self.colors(ctx);
        c.focus_shape(canvas, ctx, radii);
        canvas.fill_rounded_rect(r, radii, fill);
        let border = if c.disabled {
            p.border_subtle
        } else if selected {
            p.accent
        } else {
            p.control_border(c.hovered)
        };
        let weight = if selected || c.pressed {
            t.focus_width
        } else {
            t.border_width()
        };
        canvas.stroke_rounded_rect(r, radii, weight, border);
        let mut text = r.inset(Insets::symmetric(s.s2, 0.));
        if let Action::Preset(i) = self.action {
            let swatch = &previews[i];
            let inset = s.s1_5;
            let strip = Rect::new(
                r.x + inset,
                r.y + inset,
                r.width - 2. * inset,
                t.control_heights.xs,
            );
            let inner = radii.inner(inset);
            canvas.fill_rounded_rect(strip, inner, swatch.surface);
            let dot = strip.height * 0.25;
            canvas.fill_circle(
                Point::new(strip.x + strip.height * 0.5, strip.center().y),
                dot,
                swatch.accent,
            );
            let sample = Rect::new(
                strip.x + strip.height,
                strip.y,
                strip.width - strip.height,
                strip.height,
            );
            label(canvas, sample, "Aa", t.type_scale.label, swatch.text, true);
            text.y = strip.bottom() + s.s0_5;
            text.height = (r.bottom() - text.y - s.s1_5).max(0.);
        } else if selected {
            text.height = (text.height - s.s1).max(0.);
        }
        label(canvas, text, self.name, tile_text(ctx), ink, true);
        // The short inner bar remains legible even for a light golden selection ring.
        if selected {
            let bar = Rect::new(
                r.center().x - s.s2,
                r.bottom() - s.s1 - t.focus_width * 0.5,
                2. * s.s2,
                t.focus_width,
            );
            canvas.fill_rounded_rect(
                bar,
                CornerRadii::all(t.radii.pill),
                if c.disabled { p.muted } else { p.accent_ink },
            );
        }
    }
}

/// The size of the name on a tile.
fn tile_text(ctx: &UiContext<'_>) -> f32 {
    if ctx.compact {
        ctx.theme.type_scale.copy
    } else {
        ctx.theme.type_scale.label
    }
}

struct Swatch {
    surface: Color,
    accent: Color,
    text: Color,
}

struct Group {
    id: WidgetId,
    title: &'static str,
    heading: Rect,
    tiles: Vec<OptionTile>,
}

impl Group {
    fn minimum_tile_width(&self, ctx: &UiContext<'_>) -> f32 {
        self.tiles
            .iter()
            .map(|tile| {
                font::measure_text(tile.name, tile_text(ctx), FontWeight::Medium).width
                    + 2. * ctx.theme.spacing.s3
            })
            .fold(ctx.control_height(), f32::max)
    }

    fn new(title: &'static str, tiles: Vec<OptionTile>) -> Self {
        Self {
            id: WidgetId::next(),
            title,
            heading: Rect::ZERO,
            tiles,
        }
    }
}

struct Grid {
    heading: Rect,
    cells: Vec<Rect>,
}

/// A responsive card for choosing an appearance. Apply [`Self::active_theme`] when
/// [`Self::take_changed`] returns true and lay out again with the new tokens.
///
/// Tab and Shift+Tab move between groups, with Left/Right and Home/End selecting
/// within a group. Picking a preset restores its corner style and clears the
/// override. Reset clears only the override. Escape discards invalid input.
pub struct ThemeSelector {
    id: WidgetId,
    bounds: Rect,
    selection: ThemeSelection,
    changed: bool,
    groups: [Group; 6],
    hex: TextBox,
    reset: Button,
    focus: Action,
    previews: Vec<Swatch>,
    preview_mode: Option<ThemeMode>,
    scroll: f32,
    max_scroll: f32,
}

impl Default for ThemeSelector {
    fn default() -> Self {
        Self::new()
    }
}

impl ThemeSelector {
    /// Starts with the default dark Lagoon appearance.
    #[must_use]
    pub fn new() -> Self {
        use Action::{Corners, Mode, Preset};
        use OptionTile as Tile;
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            selection: ThemeSelection::default(),
            changed: false,
            groups: [
                Group::new(
                    "Theme",
                    BUILTIN_PRESETS
                        .iter()
                        .enumerate()
                        .map(|(i, p)| Tile::new(p.name, Preset(i)))
                        .collect(),
                ),
                Group::new(
                    "Color mode",
                    vec![
                        Tile::new("Dark", Mode(ThemeMode::Dark)),
                        Tile::new("Light", Mode(ThemeMode::Light)),
                    ],
                ),
                Group::new(
                    "Corners",
                    vec![
                        Tile::new("Square", Corners(CornerStyle::Square)),
                        Tile::new("Sharp", Corners(CornerStyle::Sharp)),
                        Tile::new("Soft", Corners(CornerStyle::Soft)),
                        Tile::new("Round", Corners(CornerStyle::Round)),
                        Tile::new("Circle", Corners(CornerStyle::Circle)),
                    ],
                ),
                Group::new(
                    "Motion",
                    vec![
                        Tile::new("Off", Action::Off),
                        Tile::new("Standard", Action::Standard),
                        Tile::new("Lively", Action::Lively),
                    ],
                ),
                Group::new(
                    "Density",
                    vec![
                        Tile::new("Comfortable", Action::Density(Density::Comfortable)),
                        Tile::new("Compact", Action::Density(Density::Compact)),
                    ],
                ),
                Group::new("Custom accent", Vec::new()),
            ],
            hex: TextBox::new()
                .with_label("Custom accent")
                .with_placeholder("#rrggbb"),
            reset: Button::new("Reset"),
            focus: Preset(0),
            previews: Vec::new(),
            preview_mode: None,
            scroll: 0.,
            max_scroll: 0.,
        }
    }

    /// Initializes from preferences without reporting a user change.
    #[must_use]
    pub fn with_selection(mut self, mut selection: ThemeSelection) -> Self {
        if selection.preset_index >= BUILTIN_PRESETS.len() {
            selection.preset_index = 0;
        }
        selection.custom_accent = selection.custom_accent.filter(|s| valid_accent(s));
        self.focus = Action::Preset(selection.preset_index);
        self.selection = selection;
        self.sync_field();
        self.changed = false;
        self
    }

    /// Returns the current preferences, excluding invalid edits.
    #[must_use]
    pub fn selection(&self) -> &ThemeSelection {
        &self.selection
    }

    /// Generates the theme to apply in the parent view.
    #[must_use]
    pub fn active_theme(&self) -> Theme {
        self.selection.build_theme()
    }

    /// Returns and clears the pending change flag.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Enables or disables the entire card and cancels pending presses.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.hex.set_disabled(disabled);
        self.reset.set_disabled(disabled);
        for tile in self.groups.iter_mut().flat_map(|g| &mut g.tiles) {
            tile.control.disabled = disabled;
            tile.control.reset();
        }
    }

    fn sync_field(&mut self) {
        self.hex
            .set_value(self.selection.custom_accent.as_deref().unwrap_or_default());
        self.hex.set_error(false);
    }

    fn activate(&mut self, action: Action) {
        let old = self.selection.clone();
        match action {
            Action::Preset(i) => {
                self.selection.preset_index = i;
                self.selection.corners = BUILTIN_PRESETS[i].default_corners;
                self.selection.custom_accent = None;
                self.sync_field();
            }
            Action::Mode(m) => self.selection.mode = m,
            Action::Corners(c) => self.selection.corners = c,
            Action::Off | Action::Standard | Action::Lively => {
                self.selection.reduced_motion = action == Action::Off;
                self.selection.lively_motion = action == Action::Lively;
            }
            Action::Density(d) => self.selection.density = d,
            Action::Reset => {
                self.selection.custom_accent = None;
                self.sync_field();
            }
            Action::Hex => {
                let value = self.hex.value();
                let invalid = !value.is_empty() && !valid_accent(value);
                if !invalid {
                    self.selection.custom_accent = (!value.is_empty()).then(|| value.to_owned());
                }
                self.hex.set_error(invalid);
            }
        }
        self.changed |= self.selection != old;
    }

    fn child_context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let focused = if ctx.is_focused(self.id) && !self.hex.is_disabled() {
            match self.focus {
                Action::Hex => Some(self.hex.id()),
                Action::Reset => Some(self.reset.id()),
                action => self
                    .groups
                    .iter()
                    .flat_map(|g| &g.tiles)
                    .find(|t| t.action == action)
                    .map(|t| t.control.id),
            }
        } else {
            None
        };
        UiContext { focused, ..*ctx }
    }

    // The same measured grid drives hit testing, painting and layout probes.
    fn grid(&self, r: Rect, ctx: &UiContext<'_>) -> (Vec<Grid>, f32) {
        let t = ctx.theme;
        let s = t.spacing;
        let gap = s.s2.max(s.touch_gap);
        let inner = r.inset(Insets::all(s.s4));
        let mut y = inner.y;
        let mut grids = Vec::new();
        for group in &self.groups {
            let heading = Rect::new(
                inner.x,
                y,
                inner.width,
                font::line_height(t.type_scale.copy),
            );
            y = heading.bottom() + gap;
            let mut cells = Vec::new();
            if group.tiles.is_empty() {
                let width = self
                    .reset
                    .measure(Constraints::loose(inner.size()), ctx)
                    .width;
                let input = Rect::new(inner.x, y, inner.width - width - gap, ctx.control_height());
                cells.push(input);
                cells.push(Rect::new(input.right() + gap, y, width, input.height));
                y = input.bottom();
            } else {
                let preset = matches!(group.tiles[0].action, Action::Preset(_));
                let width = group.minimum_tile_width(ctx);
                let n = group.tiles.len();
                // Balance wrapped groups, e.g. arrange four corners as 2+2 instead of 3+1.
                let capacity = (((inner.width + gap) / (width + gap)).floor() as usize).clamp(1, n);
                let rows = n.div_ceil(capacity);
                let columns = n.div_ceil(rows);
                let w = (inner.width + gap) / columns as f32 - gap;
                let h = if preset {
                    t.control_heights.xs + s.s2 + ctx.control_height()
                } else {
                    ctx.control_height()
                };
                for i in 0..n {
                    let x = inner.x + (i % columns) as f32 * (w + gap);
                    cells.push(Rect::new(x, y + (i / columns) as f32 * (h + gap), w, h));
                }
                y += rows as f32 * (h + gap) - gap;
            }
            grids.push(Grid { heading, cells });
            y += s.s4;
        }
        (grids, y - r.y)
    }

    fn reveal_focus(&mut self, ctx: &UiContext<'_>) {
        if self.max_scroll <= 0. {
            return;
        }
        let Some(id) = self.child_context(ctx).focused else {
            return;
        };
        let root = self.layout(self.bounds, ctx);
        if let Some(index) = root.children.iter().position(|n| n.id == id) {
            let gap = ctx.theme.spacing.s2;
            let mut r = root.children[index].bounds.inflate(gap);
            // On backwards traversal include the group title whenever it fits
            // alongside the target. Tall grids still prioritize the focus ring.
            if let Some(heading) = root.children[..index]
                .iter()
                .rev()
                .find(|n| n.role == WidgetRole::Text)
            {
                let top = heading.bounds.y - gap;
                let height = r.bottom() - top;
                if height <= self.bounds.height {
                    r.y = top;
                    r.height = height;
                }
            }
            let delta = (r.bottom() - self.bounds.bottom()).max(0.) + (r.y - self.bounds.y).min(0.);
            self.scroll_by(delta, ctx);
        }
    }

    fn scroll_by(&mut self, delta: f32, ctx: &UiContext<'_>) -> bool {
        let next = (self.scroll + delta).clamp(0., self.max_scroll);
        if next == self.scroll {
            return false;
        }
        self.scroll = next;
        self.layout(self.bounds, ctx);
        true
    }

    fn navigate(&mut self, key: Key, shift: bool, ctx: &UiContext<'_>) -> bool {
        if key == Key::Tab {
            let stops = self
                .groups
                .iter()
                .flat_map(|g| &g.tiles)
                .filter(|t| t.action.selected(&self.selection))
                .map(|t| t.action)
                .chain([Action::Hex, Action::Reset])
                .collect::<Vec<_>>();
            // Assistive technology can focus an unchosen tile; leave from its group's stop.
            let here = self
                .groups
                .iter()
                .find(|g| g.tiles.iter().any(|t| t.action == self.focus))
                .and_then(|g| g.tiles.iter().find(|t| t.action.selected(&self.selection)))
                .map_or(self.focus, |t| t.action);
            let Some(i) = stops.iter().position(|&action| action == here) else {
                return false;
            };
            let Some(&next) = stops.get(if shift { i.wrapping_sub(1) } else { i + 1 }) else {
                return false;
            };
            self.focus = next;
        } else if self.focus == Action::Hex {
            if key != Key::Escape {
                return false;
            }
            self.sync_field();
        } else {
            let Some((tiles, i)) = self.groups.iter().find_map(|g| {
                g.tiles
                    .iter()
                    .position(|tile| tile.action == self.focus)
                    .map(|i| (&g.tiles, i))
            }) else {
                return false;
            };
            let n = tiles.len();
            let index = match key {
                Key::ArrowLeft | Key::ArrowUp => (i + n - 1) % n,
                Key::ArrowRight | Key::ArrowDown => (i + 1) % n,
                Key::Home => 0,
                Key::End => n - 1,
                _ => return false,
            };
            self.focus = tiles[index].action;
            self.activate(self.focus);
        }
        self.reveal_focus(ctx);
        true
    }
}

impl Widget for ThemeSelector {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size {
        // Prefer two rows of previews when there is room.
        let spacing = ctx.theme.spacing;
        let columns = BUILTIN_PRESETS.len().div_ceil(2) as f32;
        let width = columns * self.groups[0].minimum_tile_width(ctx)
            + (columns - 1.) * spacing.s2.max(spacing.touch_gap)
            + 2. * spacing.s4;
        let size = constraints.constrain(Size::new(width.ceil(), constraints.max_height));
        let (_, height) = self.grid(Rect::new(0., 0., size.width, size.height), ctx);
        constraints.constrain(Size::new(size.width, height))
    }

    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        let t = ctx.theme;
        let p = &t.palette;
        if self.preview_mode != Some(t.mode) {
            self.preview_mode = Some(t.mode);
            self.previews = (0..BUILTIN_PRESETS.len())
                .map(|preset_index| {
                    let palette = ThemeSelection {
                        preset_index,
                        mode: t.mode,
                        ..Default::default()
                    }
                    .build_theme()
                    .palette;
                    Swatch {
                        surface: palette.surface_sunken,
                        accent: palette.accent,
                        text: palette.text,
                    }
                })
                .collect();
        }
        let (grids, height) = self.grid(bounds, ctx);
        self.max_scroll = (height - bounds.height).max(0.);
        self.scroll = self.scroll.min(self.max_scroll);
        let mut root = LayoutNode::new(self.id, "ThemeSelector", WidgetRole::Surface, bounds);
        if self.max_scroll > 0. {
            root.clip_policy = ClipPolicy::ScrollViewport;
        }
        let child = self.child_context(ctx);
        let shift = |r: Rect| Rect {
            y: r.y - self.scroll,
            ..r
        };
        for (group, grid) in self.groups.iter_mut().zip(grids) {
            group.heading = shift(grid.heading);
            root.children.push(
                LayoutNode::new(group.id, group.title, WidgetRole::Text, group.heading)
                    .with_contrast(p.muted, p.surface, false),
            );
            if group.tiles.is_empty() {
                root.children
                    .push(self.hex.layout(shift(grid.cells[0]), &child));
                root.children
                    .push(self.reset.layout(shift(grid.cells[1]), &child));
            }
            for (tile, cell) in group.tiles.iter_mut().zip(grid.cells) {
                tile.control.bounds = shift(cell);
                let (fg, bg) = tile.colors(ctx);
                root.children.push(
                    LayoutNode::new(
                        tile.control.id,
                        tile.name,
                        WidgetRole::Control,
                        tile.control.bounds,
                    )
                    .with_semantics(
                        Semantics::new(AccessRole::Radio)
                            .named(tile.name)
                            .checked(tile.action.selected(&self.selection))
                            .selected(tile.action.selected(&self.selection))
                            .disabled(tile.control.disabled),
                    )
                    .with_interactive(!tile.control.disabled)
                    .with_contrast(fg, bg, false),
                );
            }
        }
        root
    }

    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.bounds.is_empty() {
            return;
        }
        let t = ctx.theme;
        let p = &t.palette;
        let child = self.child_context(ctx);
        let radii = CornerRadii::all(t.radii.xl);
        canvas.fill_rounded_rect(self.bounds, radii, p.surface);
        canvas.push_clip(self.bounds);
        for group in &self.groups {
            // A scroll edge can bisect a group heading. Leave the
            // partial line clear until it can be read as a whole.
            if group.heading.y >= self.bounds.y && group.heading.bottom() <= self.bounds.bottom() {
                label(
                    canvas,
                    group.heading,
                    group.title,
                    t.type_scale.copy,
                    p.muted,
                    false,
                );
            }
            for tile in &group.tiles {
                tile.paint(
                    canvas,
                    &child,
                    tile.action.selected(&self.selection),
                    &self.previews,
                );
            }
        }
        self.hex.paint(canvas, &child);
        self.reset.paint(canvas, &child);
        canvas.pop_clip();
        canvas.stroke_rounded_rect(self.bounds, radii, t.border_width(), p.border);
    }

    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.hex.ime_cursor_rect(&self.child_context(ctx))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if target == self.id {
            return crate::widget::keyboard_action(self, target, action, ctx);
        }
        if self.hex.is_disabled() {
            return EventResponse::IGNORED;
        }
        // Tiles are handled here: a click at their centre misses one scrolled out of view.
        let tile = self
            .groups
            .iter()
            .flat_map(|g| &g.tiles)
            .find(|t| t.control.id == target)
            .map(|t| (t.action, t.control.disabled));
        if let Some((chosen, disabled)) = tile {
            if disabled || !matches!(action, AccessAction::Press | AccessAction::Focus) {
                return EventResponse::IGNORED;
            }
            self.focus = chosen;
            if *action == AccessAction::Press {
                self.activate(chosen);
            }
            let focused = UiContext {
                focused: Some(self.id),
                ..*ctx
            };
            self.reveal_focus(&focused);
            return EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        let child = self.child_context(ctx);
        let response = self.hex.handle_accessibility_action(target, action, &child);
        if super::claimed(&response) {
            if response.request_focus {
                self.focus = Action::Hex;
            }
            if response.handled && !matches!(action, AccessAction::Focus) {
                self.activate(Action::Hex);
            }
            return response;
        }
        let response = self
            .reset
            .handle_accessibility_action(target, action, &child);
        if super::claimed(&response) {
            if response.request_focus {
                self.focus = Action::Reset;
            }
            if self.reset.was_clicked() {
                self.activate(Action::Reset);
            }
        }
        response
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.hex.is_disabled() {
            return EventResponse::IGNORED;
        }
        if let Event::KeyDown { key, modifiers, .. } = event {
            if ctx.is_focused(self.id) && self.navigate(*key, modifiers.shift, ctx) {
                return EventResponse::HANDLED_REPAINT;
            }
        }
        if let Event::Scroll { pos, delta_y, .. } = event {
            if self.bounds.contains(*pos) && self.scroll_by(*delta_y, ctx) {
                return EventResponse::HANDLED_REPAINT;
            }
        }
        // A clipped child cannot receive a press outside the card. Keep routing
        // move/up during capture so dragging out cancels a pending activation.
        if let Event::PointerDown { pos, .. } | Event::MultiClick { pos, .. } = event {
            if !self.bounds.contains(*pos) {
                return EventResponse {
                    release_focus: ctx.is_focused(self.id),
                    needs_repaint: ctx.is_focused(self.id),
                    ..EventResponse::IGNORED
                };
            }
        }
        // A partially visible tile may extend past the viewport. Route a release
        // outside it as a miss, even if the point is inside its unclipped bounds.
        let outside;
        let event = match *event {
            Event::PointerUp {
                pos,
                button,
                modifiers,
            } if !self.bounds.contains(pos) => {
                outside = Event::PointerUp {
                    pos: Point::new(self.bounds.x, pos.y),
                    button,
                    modifiers,
                };
                &outside
            }
            _ => event,
        };
        let child = self.child_context(ctx);
        let mut response = self.hex.handle_event(event, &child);
        if response.request_focus {
            self.focus = Action::Hex;
        }
        if response.handled
            && matches!(
                event,
                Event::TextInput(_)
                    | Event::Ime(crate::ImeEvent::Commit { .. })
                    | Event::KeyDown { .. }
            )
        {
            self.activate(Action::Hex);
        }
        let reset = self.reset.handle_event(event, &child);
        if reset.request_focus {
            self.focus = Action::Reset;
        }
        response = response.merge(reset);
        let mut action = self.reset.was_clicked().then_some(Action::Reset);
        for tile in self.groups.iter_mut().flat_map(|g| &mut g.tiles) {
            let (result, clicked) = tile.control.interact(event, &child);
            if result.request_focus {
                self.focus = tile.action;
            }
            if clicked {
                action = Some(tile.action);
            }
            response = response.merge(result);
        }
        if response.request_focus {
            response.release_focus = false;
        }
        if let Some(action) = action {
            self.activate(action);
        }
        if matches!(
            event,
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } | Event::FocusLost
        ) {
            // Restore the roving stop in the same group after a cancelled press.
            for group in &self.groups {
                if group.tiles.iter().any(|tile| tile.action == self.focus) {
                    if let Some(active) = group
                        .tiles
                        .iter()
                        .find(|tile| tile.action.selected(&self.selection))
                    {
                        self.focus = active.action;
                    }
                    break;
                }
            }
        }
        response
    }
}
