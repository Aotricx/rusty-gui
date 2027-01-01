//! X11 backend. Xlib is resolved only when opening a live window.

// SAFETY, for each `unsafe` block here without a reason of its own: a function of Xlib, looked up
// by its name with the signature of its header, is called with the open connection, on the thread
// that has it; out pointers point to live variables, and what Xlib hands over is copied before it
// is freed, once. The window with Win32, which shares this file, brings its own functions.

// Both desktop software backends use the same layout, input, and pixel pipeline.
// Win32 includes this file by path, with the Xlib-specific parts compiled out.

/// Swaps red and blue in complete RGBA pixels, preserving alpha. Any partial
/// pixel or excess destination bytes are left untouched.
pub fn rgba_to_bgra(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(in crate::platform) mod desktop {
    use crate::{
        Event, Insets, Pixmap, Point, Rect, Size, UiContext, Widget, WidgetId, WindowConfig,
        input::{PointerInfo, PointerKind},
        platform::{HostInput, WindowHandle, motion::MotionPreference},
        renderer::{CpuRenderer, CpuSurface, PhysicalSize, Renderer, damage_pixel_rects},
    };
    use std::time::Instant;

    pub(in crate::platform) const WHEEL_STEP: f32 = 40.;

    /// A painted frame: its size, the physical rectangles to present and the BGRA pixels.
    pub(in crate::platform) type Painted<'a> = (u32, u32, Vec<(u32, u32, u32, u32)>, &'a mut [u8]);

    pub(in crate::platform) struct Host {
        widget: Box<dyn Widget>,
        config: WindowConfig,
        preference: MotionPreference,
        focus: Option<WidgetId>,
        pub(in crate::platform) input: HostInput,
        pub(in crate::platform) last_tick: Option<Instant>,
        /// Minimized or hidden.
        unseen: bool,
        pub(in crate::platform) dirty: bool,
        surface: CpuSurface,
        tracker: crate::scene::DamageTracker,
        bgra: Vec<u8>,
        /// Repaints only what changed between widget frames.
        painter: crate::paint::FramePainter,
        /// The layered compositor can ask GL for the scene while keeping widgets on the CPU.
        backdrop: crate::paint::CpuBackdrop,
        /// The drawn backdrop; `pixmap` then holds only the foreground over it.
        backdrop_pixmap: Option<Pixmap>,
        /// The whole frame must be presented (first frame, resize, exposure).
        expose: bool,
        handle: Option<WindowHandle>,
        native_pointer: Option<PointerInfo>,
        updates: crate::platform::WindowUpdates,
        kind: crate::window::WindowKind,
        scene: Option<crate::scene::Scene>,
    }

    /// The widget behind a scene window: it has nothing to lay out or handle.
    struct SceneWindow;

    impl Widget for SceneWindow {
        fn id(&self) -> WidgetId {
            WidgetId::from_raw(0x0005_ce4e)
        }
        fn measure(&self, c: crate::Constraints, _: &UiContext<'_>) -> Size {
            c.constrain(Size::ZERO)
        }
        fn layout(&mut self, bounds: Rect, _: &UiContext<'_>) -> crate::LayoutNode {
            crate::LayoutNode::new(self.id(), "Scene", crate::WidgetRole::Container, bounds)
        }
        fn paint(&self, _: &mut crate::Canvas<'_>, _: &UiContext<'_>) {}
        fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> crate::EventResponse {
            crate::EventResponse::default()
        }
    }

    /// Premultiplies alpha while swapping to BGRA, the layout of ARGB visuals and layered
    /// windows.
    fn rgba_to_premultiplied_bgra(src: &[u8], dst: &mut [u8]) {
        for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            let a = u32::from(s[3]);
            let mul = |c: u8| ((u32::from(c) * a + 127) / 255) as u8;
            d.copy_from_slice(&[mul(s[2]), mul(s[1]), mul(s[0]), s[3]]);
        }
    }

    /// A surface of `width` by `height` pixels.
    fn surface(width: u32, height: u32, scale: f32) -> Result<CpuSurface, String> {
        CpuSurface::from_physical(PhysicalSize::new(width, height), scale)
            .map_err(|e| e.to_string())
    }

    fn context(
        config: &WindowConfig,
        focused: Option<WidgetId>,
        focus_visible: bool,
        scale_factor: f32,
    ) -> UiContext<'_> {
        UiContext {
            focused,
            theme: &config.theme,
            compact: config.compact,
            focus_visible,
            scale_factor,
        }
    }

    impl Host {
        /// Where the widget is laid out: a custom title bar owns the window edge.
        fn content_bounds(&self) -> Rect {
            let size = self.size();
            let bounds = Rect::new(0., 0., size.width, size.height);
            if self.config.chrome.is_custom() {
                bounds
            } else {
                bounds.inset(Insets::all(self.config.theme.spacing.s6))
            }
        }

        pub(in crate::platform) fn new(
            config: WindowConfig,
            widget: impl Widget + 'static,
        ) -> Result<Self, String> {
            let surface = surface(config.width, config.height, 1.)?;
            // Every window has one, so a late fallback font can repaint it.
            let handle = Some(config.handle.clone().unwrap_or_default());
            let preference = MotionPreference::new(&config.theme);
            let mut host = Self {
                handle,
                native_pointer: None,
                focus: Some(widget.id()),
                widget: Box::new(widget),
                config,
                surface,
                tracker: crate::scene::DamageTracker::new(),
                preference,
                bgra: Vec::new(),
                painter: crate::paint::FramePainter::new(),
                backdrop: crate::paint::CpuBackdrop::new(),
                backdrop_pixmap: None,
                expose: true,
                input: HostInput::default(),
                last_tick: None,
                unseen: false,
                dirty: true,
                updates: Default::default(),
                kind: crate::window::WindowKind::Normal,
                scene: None,
            };
            host.dispatch(Event::Resize(host.size()));
            Ok(host)
        }

        /// Opens a host for a window described by `settings` showing `content`.
        pub(in crate::platform) fn with_content(
            settings: crate::window::WindowSettings,
            content: crate::platform::WindowContent,
        ) -> Result<Self, String> {
            let kind = settings.kind;
            let config = WindowConfig {
                title: settings.title,
                width: settings.width,
                height: settings.height,
                theme: settings.theme,
                compact: settings.compact,
                handle: settings.handle,
                chrome: settings.chrome,
            };
            let mut host = match content {
                crate::platform::WindowContent::Widget(widget) => {
                    let mut host = Self::new(config, SceneWindow)?;
                    host.focus = Some(widget.id());
                    host.widget = widget;
                    host.dispatch(Event::Resize(host.size()));
                    host
                }
                crate::platform::WindowContent::Scene(scene) => {
                    let mut host = Self::new(config, SceneWindow)?;
                    host.scene = Some(scene);
                    host
                }
            };
            host.kind = kind;
            Ok(host)
        }

        pub(in crate::platform) fn update_motion(&mut self, reduced: bool) {
            if self.preference.apply(&mut self.config.theme, reduced) {
                self.dirty = true;
                self.dispatch(Event::Tick { dt_ms: 0. });
            }
        }

        /// Normal window or overlay panel.
        pub(in crate::platform) fn kind(&self) -> crate::window::WindowKind {
            self.kind
        }

        /// Replaces the panel behaviour after a runtime change.
        pub(in crate::platform) fn set_kind(&mut self, kind: crate::window::WindowKind) {
            self.kind = kind;
            self.dirty = true;
        }

        /// A copy of the last painted frame (RGBA, straight alpha).
        pub(in crate::platform) fn frame(&mut self) -> Pixmap {
            if self.dirty || self.bgra.is_empty() {
                self.paint_damage();
                // A readback must not consume pending damage.
                self.invalidate();
            }
            let mut frame = self.surface.pixmap.clone();
            if !self.is_panel() {
                // The presentable buffer includes any separately composited backdrop.
                super::rgba_to_bgra(&self.bgra, &mut frame.data);
            }
            frame
        }

        /// Replaces the window chrome.
        pub(in crate::platform) fn set_chrome(&mut self, chrome: crate::platform::WindowChrome) {
            self.config.chrome = chrome;
            self.dirty = true;
        }

        /// Asks for a repaint and a full present (the window was exposed).
        pub(in crate::platform) fn invalidate(&mut self) {
            self.dirty = true;
            self.expose = true;
        }

        /// Whether the window is a transparent overlay panel.
        pub(in crate::platform) fn is_panel(&self) -> bool {
            matches!(self.kind, crate::window::WindowKind::Panel(_))
        }

        pub(in crate::platform) fn size(&self) -> Size {
            let scale = self.scale();
            Size::new(
                self.surface.pixmap.width as f32 / scale,
                self.surface.pixmap.height as f32 / scale,
            )
        }

        /// How many pixels it is wide and high.
        #[cfg(not(target_os = "windows"))]
        pub(in crate::platform) fn size_in_pixels(&self) -> (u32, u32) {
            let pixmap = &self.surface.pixmap;
            (pixmap.width, pixmap.height)
        }

        /// Pixels per point.
        pub(in crate::platform) fn scale(&self) -> f32 {
            self.surface.pixmap.scale_factor
        }

        /// Draws the same points with `scale` pixels each. A new window calls it before its first
        /// frame.
        pub(in crate::platform) fn set_scale(&mut self, scale: f32) -> Result<(), String> {
            let pixels = |points: f32| (points * scale).round().max(1.) as u32;
            let size = self.size();
            self.surface = surface(pixels(size.width), pixels(size.height), scale)?;
            self.painter.invalidate();
            self.tracker.reset();
            self.invalidate();
            Ok(())
        }

        /// Draws with `scale` pixels for a point in the window as large as it is.
        pub(in crate::platform) fn set_scale_in_place(&mut self, scale: f32) -> Result<(), String> {
            let (w, h) = (self.surface.pixmap.width, self.surface.pixmap.height);
            self.set_scale(scale)?;
            self.resize(w, h)
        }

        pub(in crate::platform) fn resize(&mut self, w: u32, h: u32) -> Result<(), String> {
            if w > 0 && h > 0 && (w, h) != (self.surface.pixmap.width, self.surface.pixmap.height) {
                self.surface = surface(w, h, self.scale())?;
                self.painter.invalidate();
                self.tracker.reset();
                self.dirty = true;
                self.expose = true;
                self.dispatch(Event::Resize(self.size()));
            }
            Ok(())
        }

        /// Records the native timestamp and device kind for pointer events that follow.
        pub(in crate::platform) fn set_pointer(&mut self, time_ms: u64, kind: PointerKind) {
            self.native_pointer = Some(PointerInfo::new(time_ms, kind));
        }

        pub(in crate::platform) fn dispatch(&mut self, event: Event) -> bool {
            if event.is_pointer() || matches!(event, Event::Touch { .. }) {
                self.input.pointer = self.native_pointer;
            }
            let ctx = context(
                &self.config,
                self.focus,
                self.input.focus_visible,
                self.scale(),
            );
            let (response, focus) = self.input.dispatch(self.widget.as_mut(), &event, ctx);
            self.dirty |= response.needs_repaint || self.focus != focus;
            self.focus = focus;
            if self.input.armed {
                self.last_tick.get_or_insert_with(Instant::now);
            } else {
                self.last_tick = None;
            }
            response.handled
        }

        /// Cross-thread wake handle supplied through the window configuration.
        pub(in crate::platform) fn handle(&self) -> Option<&WindowHandle> {
            self.handle.as_ref()
        }

        /// Delivers work posted from other threads. Returns whether anything was pending.
        pub(in crate::platform) fn pump_wakes(&mut self) -> bool {
            let Some(handle) = self.handle.clone() else {
                return false;
            };
            let Some(redraw) = handle.drain(|event| {
                self.dispatch(event.clone());
            }) else {
                return false;
            };
            self.dirty |= redraw;
            let updates = handle.take_updates();
            if let Some(title) = &updates.title {
                self.config.title.clone_from(title);
            }
            if let Some(chrome) = updates.chrome {
                self.config.chrome = chrome;
                self.dirty = true;
            }
            self.updates.absorb(updates);
            true
        }

        /// Title, chrome and control requests posted through the window handle that the
        /// native window has not applied yet.
        pub(in crate::platform) fn take_updates(&mut self) -> crate::platform::WindowUpdates {
            std::mem::take(&mut self.updates)
        }

        /// The chrome currently in effect.
        pub(in crate::platform) fn chrome(&self) -> crate::platform::WindowChrome {
            self.config.chrome
        }

        /// Whether an unhandled press at `pos` should start a window move.
        pub(in crate::platform) fn is_title_bar(&self, pos: Point) -> bool {
            self.config.chrome.in_title_bar(pos, self.size().width)
        }

        /// Whether a finger at `pos` holds the window itself: the title bar that the app draws,
        /// where it has nothing to press.
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        pub(in crate::platform) fn is_window_at(&mut self, pos: Point) -> bool {
            if !self.is_title_bar(pos) {
                return false;
            }
            let bounds = self.content_bounds();
            let scale = self.scale();
            let ctx = context(&self.config, self.focus, self.input.focus_visible, scale);
            let Size { width, height } = self.size();
            let window = Rect::new(0., 0., width, height);
            let layout = self
                .input
                .layout(self.widget.as_mut(), window, bounds, &ctx);
            let reach = ctx.theme.control_heights.touch;
            crate::runtime::hit(&layout, pos).is_none()
                && crate::runtime::touch_target(&layout, pos, reach).is_none()
        }

        /// Tells whether the window is minimized or hidden. Until it is back nothing is painted
        /// and it ticks once a second: animations for nobody keep a processor busy, but a
        /// terminal may read what its program writes on a tick.
        pub(in crate::platform) fn set_unseen(&mut self, unseen: bool) {
            self.dirty |= std::mem::replace(&mut self.unseen, unseen) && !unseen;
        }

        /// Nobody sees the window here, and nobody who takes its frames elsewhere.
        fn rests(&self) -> bool {
            self.unseen && !self.handle.as_ref().is_some_and(|h| h.frame_capture())
        }

        /// Whether there is something new to show and somebody to see it.
        pub(in crate::platform) fn wants_frame(&self) -> bool {
            self.dirty && !self.rests()
        }

        /// How long the next tick can wait, if there is one to come.
        #[cfg(any(target_os = "linux", test))]
        pub(in crate::platform) fn next_tick(&self) -> Option<std::time::Duration> {
            Some(self.tick_period().saturating_sub(self.last_tick?.elapsed()))
        }

        /// The time between ticks while frames are armed.
        pub(in crate::platform) fn tick_period(&self) -> std::time::Duration {
            let period = self.input.tick_period();
            if self.rests() {
                period.max(std::time::Duration::from_secs(1))
            } else {
                period
            }
        }

        pub(in crate::platform) fn tick(&mut self) {
            if let Some(last) = self.last_tick {
                let now = Instant::now();
                let dt_ms = now.duration_since(last).as_secs_f32() * 1000.;
                self.last_tick = Some(now);
                let dt_ms = self.input.since_last_tick(dt_ms);
                self.dispatch(Event::Tick { dt_ms });
            }
        }

        pub(in crate::platform) fn pixels(&mut self) -> (u32, u32, &mut [u8]) {
            (
                self.surface.pixmap.width,
                self.surface.pixmap.height,
                &mut self.bgra,
            )
        }

        #[cfg(any(test, windows))]
        pub(in crate::platform) fn paint(&mut self) -> (u32, u32, &mut [u8]) {
            let (w, h, _, pixels) = self.paint_damage();
            (w, h, pixels)
        }

        /// Paints the frame and returns its size, the physical rectangles that changed since
        /// the last paint (the whole window after an exposure) and the BGRA pixels.
        pub(in crate::platform) fn paint_damage(&mut self) -> Painted<'_> {
            let _device = crate::widgets::scene3d::native::window(true);
            let (w, h) = (self.surface.pixmap.width, self.surface.pixmap.height);
            let ctx = context(
                &self.config,
                self.focus,
                self.input.focus_visible,
                self.scale(),
            );
            let size = self.size();
            let bounds = Rect::new(0., 0., size.width, size.height);
            // A custom title bar owns the window edge, so the app lays out the full surface.
            let content = if self.config.chrome.is_custom() {
                bounds
            } else {
                bounds.inset(Insets::all(ctx.theme.spacing.s6))
            };
            self.input
                .layout(self.widget.as_mut(), bounds, content, &ctx);
            let panel = self.is_panel();
            let bg = if panel {
                crate::Color::TRANSPARENT
            } else {
                ctx.theme.palette.bg
            };
            let handles = self.input.handles(self.widget.as_ref(), size);
            let menu = self.input.with_menu(self.widget.as_ref());
            let shown = handles.as_ref().map_or(&menu as &dyn Widget, |h| h);
            let mut damage = crate::paint::FrameDamage::Full;
            let mut layered = false;
            let recorded = if panel || self.scene.is_some() {
                None
            } else {
                crate::paint::record_native(shown, &ctx, bounds.size(), bg)
            };
            let mut scene_rects = None;
            let recorded = recorded.map(std::sync::Arc::new);
            if let Some(scene) = self.scene.as_ref().or(recorded.as_deref()) {
                self.painter.invalidate();
                // A recorded scene is only made when the window has no scene of its own.
                let change = match &recorded {
                    Some(owned) => self.tracker.compute_shared(owned.clone()),
                    None => self.tracker.compute(scene),
                };
                if CpuRenderer::new()
                    .render(&mut self.surface, scene, &change)
                    .is_ok()
                {
                    scene_rects = Some(
                        damage_pixel_rects(
                            &change,
                            self.surface.pixmap.scale_factor,
                            self.surface.physical_size(),
                        )
                        .into_iter()
                        .map(|r| (r.x, r.y, r.width, r.height))
                        .collect::<Vec<_>>(),
                    );
                } else {
                    self.tracker.reset();
                    CpuRenderer::replay_to_canvas(scene, &mut self.surface.pixmap.canvas());
                }
            } else if panel {
                self.tracker.reset();
                self.painter.invalidate();
                let mut canvas = self.surface.pixmap.canvas();
                canvas.clear(bg);
                shown.paint(&mut canvas, &ctx);
            } else {
                self.tracker.reset();
                // A window with a backdrop section is split, so a new backdrop picture costs a
                // composite, not a repaint of the widgets over it. Frame capture needs whole
                // pixels, so it paints plain.
                let capturing = self.handle.as_ref().is_some_and(|h| h.frame_capture());
                let split = if capturing {
                    None
                } else {
                    self.painter.paint_layered(
                        &mut self.surface.pixmap,
                        &mut self.backdrop,
                        |canvas| shown.paint(canvas, &ctx),
                    )
                };
                if let Some(frame) = split {
                    layered = true;
                    damage = frame.damage;
                    let current = self
                        .backdrop_pixmap
                        .as_ref()
                        .is_some_and(|b| (b.width, b.height) == (w, h));
                    if !current {
                        self.backdrop_pixmap =
                            Some(Pixmap::new(w, h, self.surface.pixmap.scale_factor));
                    }
                    if frame.backdrop_changed || !current {
                        if let Some(target) = self.backdrop_pixmap.as_mut() {
                            self.backdrop.render(target);
                        }
                        damage = crate::paint::FrameDamage::Full;
                    }
                } else {
                    damage = self.painter.paint(&mut self.surface.pixmap, bg, |canvas| {
                        shown.paint(canvas, &ctx)
                    });
                }
            }
            if let Some(handles) = handles {
                self.input.touch = Some(handles.done());
            }

            // Animations discovered during layout arm frames without another event.
            self.input.poll_wants_tick(self.widget.as_ref());
            if self.input.armed {
                self.last_tick.get_or_insert_with(Instant::now);
            }
            if self.bgra.len() != self.surface.pixmap.data.len() {
                // The presentable copy is new: it takes the whole pixmap this frame.
                self.bgra.resize(self.surface.pixmap.data.len(), 0);
                damage = crate::paint::FrameDamage::Full;
            }
            let rects = scene_rects
                .unwrap_or_else(|| damage.pixel_rects(w, h, self.surface.pixmap.scale_factor));
            if !layered {
                if let Some(handle) = &self.handle {
                    if handle.frame_capture()
                        && (!rects.is_empty() || handle.last_frame_shared().is_none())
                    {
                        handle.publish_frame(&self.surface.pixmap);
                    }
                }
            }
            if let (true, Some(backdrop)) = (layered, self.backdrop_pixmap.as_ref()) {
                crate::paint::composite_bgra(
                    backdrop,
                    &self.surface.pixmap,
                    &rects,
                    &mut self.bgra,
                );
            } else {
                let stride = w as usize * 4;
                for &(x, y, rw, rh) in &rects {
                    for row in y as usize..(y + rh) as usize {
                        let range =
                            row * stride + x as usize * 4..row * stride + (x + rw) as usize * 4;
                        let (Some(src), Some(dst)) = (
                            self.surface.pixmap.data.get(range.clone()),
                            self.bgra.get_mut(range),
                        ) else {
                            continue;
                        };
                        if panel {
                            rgba_to_premultiplied_bgra(src, dst);
                        } else {
                            super::rgba_to_bgra(src, dst);
                        }
                    }
                }
            }
            // Only what changed goes to the screen, unless the window was exposed.
            let present = if std::mem::take(&mut self.expose) {
                vec![(0, 0, w, h)]
            } else {
                rects
            };
            self.dirty = false;
            (w, h, present, &mut self.bgra)
        }
        /// Lays out the widget tree for the Windows UI Automation provider, returning the root
        /// node and the focused widget (`None` while the window is inactive).
        #[cfg(target_os = "windows")]
        pub(in crate::platform) fn accessibility_layout(
            &mut self,
        ) -> (crate::LayoutNode, Option<WidgetId>) {
            let bounds = self.content_bounds();
            let ctx = context(
                &self.config,
                self.focus,
                self.input.focus_visible,
                self.scale(),
            );
            let Size { width, height } = self.size();
            let window = Rect::new(0., 0., width, height);
            let root = self
                .input
                .layout(self.widget.as_mut(), window, bounds, &ctx);
            let focused = HostInput::reading_focus(self.widget.as_ref(), &root, &ctx);
            (root, focused.filter(|_| !self.input.blurred))
        }

        /// The caret of the focused text field in physical pixels, and whether the field holds a
        /// secret.
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        pub(in crate::platform) fn caret(&self) -> Option<(Rect, bool)> {
            if self.input.blurred {
                return None;
            }
            let scale = self.scale();
            let ctx = context(&self.config, self.focus, self.input.focus_visible, scale);
            let (r, secret) = crate::input::query_caret(|| self.widget.ime_cursor_rect(&ctx))?;
            let r = Rect::new(r.x * scale, r.y * scale, r.width * scale, r.height * scale);
            Some((r, secret))
        }

        /// Performs an assistive-technology action exactly like the equivalent input.
        #[cfg(target_os = "windows")]
        pub(in crate::platform) fn perform_accessibility_action(
            &mut self,
            target: WidgetId,
            action: &crate::AccessAction,
        ) {
            let bounds = self.content_bounds();
            let ctx = context(
                &self.config,
                self.focus,
                self.input.focus_visible,
                self.scale(),
            );
            let (response, focus) =
                self.input
                    .perform_action(self.widget.as_mut(), target, action, bounds, ctx);
            self.dirty |= response.needs_repaint || self.focus != focus;
            self.focus = focus;
            if self.input.armed {
                self.last_tick.get_or_insert_with(Instant::now);
            } else {
                self.last_tick = None;
            }
        }
    }

    // --- AT-SPI hook (Linux only; kept apart from the rendering code above) ---------------
    #[cfg(target_os = "linux")]
    impl Host {
        /// Remembers a title set on the window, for accessibility.
        pub(in crate::platform) fn set_title(&mut self, title: &str) {
            title.clone_into(&mut self.config.title);
        }

        /// Window title, used to name the accessibility application.
        pub(in crate::platform) fn a11y_title(&self) -> String {
            self.config.title.clone()
        }

        /// Services the AT-SPI adapter: applies queued assistive-technology actions, then
        /// republishes the semantic tree when the UI changed. An error means the bus is gone
        /// and the adapter should be dropped. `typed_in` says whether this is the window that
        /// got the keyboard last: one that only came on the screen, such as a panel, did not.
        pub(in crate::platform) fn sync_accessibility(
            &mut self,
            adapter: &mut crate::platform::atspi::AtspiAdapter,
            typed_in: bool,
        ) -> Result<(), crate::platform::atspi_bus::Error> {
            let actions = adapter.pump()?;
            adapter.set_active(typed_in && !self.input.blurred)?;
            let acted = !actions.is_empty();
            if acted {
                let bounds = self.content_bounds();
                for (target, action) in actions {
                    let ctx = context(
                        &self.config,
                        self.focus,
                        self.input.focus_visible,
                        self.scale(),
                    );
                    let (resp, focus) = self.input.perform_action(
                        self.widget.as_mut(),
                        target,
                        &action,
                        bounds,
                        ctx,
                    );
                    self.dirty |= resp.needs_repaint || self.focus != focus;
                    self.focus = focus;
                    if self.input.armed {
                        self.last_tick.get_or_insert_with(Instant::now);
                    } else {
                        self.last_tick = None;
                    }
                }
            }
            if self.dirty {
                let layout = self.accessibility_layout();
                let ctx = context(
                    &self.config,
                    self.focus,
                    self.input.focus_visible,
                    self.scale(),
                );
                let focused = HostInput::reading_focus(self.widget.as_ref(), &layout, &ctx);
                adapter.update(&layout, focused)?;
            }
            Ok(())
        }

        fn accessibility_layout(&mut self) -> crate::LayoutNode {
            let bounds = self.content_bounds();
            let ctx = context(
                &self.config,
                self.focus,
                self.input.focus_visible,
                self.scale(),
            );
            let Size { width, height } = self.size();
            let window = Rect::new(0., 0., width, height);
            self.input
                .layout(self.widget.as_mut(), window, bounds, &ctx)
        }
    }

    /// A window with a backdrop section whose picture follows `shade` and whose foreground
    /// follows `hover`.
    #[cfg(test)]
    struct Layered {
        id: WidgetId,
        shade: std::rc::Rc<std::cell::Cell<u8>>,
        hover: std::rc::Rc<std::cell::Cell<bool>>,
        /// The picture for the shade it was made for (a new picture is a new backdrop).
        picture: std::cell::RefCell<Option<(u8, crate::scene::ImageData)>>,
    }

    #[cfg(test)]
    impl Widget for Layered {
        fn id(&self) -> WidgetId {
            self.id
        }
        fn measure(&self, c: crate::Constraints, _: &UiContext<'_>) -> Size {
            c.constrain(Size::new(200., 100.))
        }
        fn layout(&mut self, b: Rect, _: &UiContext<'_>) -> crate::LayoutNode {
            crate::LayoutNode::new(self.id, "Layered", crate::WidgetRole::Container, b)
        }
        fn paint(&self, c: &mut crate::Canvas<'_>, _: &UiContext<'_>) {
            let all = Rect::new(0., 0., 400., 300.);
            let mut kept = self.picture.borrow_mut();
            if kept.as_ref().is_none_or(|(s, _)| *s != self.shade.get()) {
                let color = crate::Color::rgb(self.shade.get(), 80, 120);
                *kept = Some((
                    self.shade.get(),
                    crate::scene::ImageData::from_solid(2, 2, color),
                ));
            }
            let Some((_, image)) = kept.as_ref() else {
                return;
            };
            c.begin_backdrop();
            c.fill_rect(all, crate::Color::rgb(5, 5, 5));
            c.draw_image(image, all, all, crate::CornerRadii::ZERO, 1.);
            c.begin_foreground();
            c.fill_rect(
                Rect::new(10., 10., 40., 20.),
                if self.hover.get() {
                    crate::Color::rgba(250, 60, 60, 200)
                } else {
                    crate::Color::rgba(60, 60, 250, 120)
                },
            );
        }
        fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> crate::EventResponse {
            crate::EventResponse::IGNORED
        }
    }

    /// A screen with twice the pixels shows the same window, only sharper.
    #[test]
    fn a_scaled_host_keeps_its_points_and_has_all_pixels() -> Result<(), String> {
        let widget = Layered {
            id: WidgetId::next(),
            shade: Default::default(),
            hover: Default::default(),
            picture: Default::default(),
        };
        let config = WindowConfig::desktop("Sharp", 200, 100, crate::Theme::default_dark());
        let mut host = Host::new(config, widget)?;
        host.set_scale(1.5)?;
        assert_eq!(host.size(), Size::new(200., 100.));
        let (w, h, rects, pixels) = host.paint_damage();
        assert_eq!((w, h, pixels.len()), (300, 150, 300 * 150 * 4));
        assert_eq!(rects, vec![(0, 0, 300, 150)]);
        // The system counts a window in pixels.
        host.resize(600, 300)?;
        assert_eq!(host.size(), Size::new(400., 200.));
        // GNOME and Plasma resize a window themselves, before they tell the new scale.
        host.set_scale_in_place(3.)?;
        assert_eq!(host.size(), Size::new(200., 100.));
        assert_eq!(host.paint_damage().0, 600);
        Ok(())
    }

    #[test]
    fn a_layered_host_presents_only_what_changed() -> Result<(), String> {
        use std::{cell::Cell, rc::Rc};
        let (shade, hover) = (Rc::new(Cell::new(40)), Rc::new(Cell::new(false)));
        let widget = Layered {
            id: WidgetId::next(),
            shade: shade.clone(),
            hover: hover.clone(),
            picture: Default::default(),
        };
        let config = WindowConfig::desktop("Layered", 200, 100, crate::Theme::default_dark());
        let mut host = Host::new(config, widget)?;
        let (w, h, rects, _) = host.paint_damage();
        assert_eq!(
            rects,
            vec![(0, 0, w, h)],
            "the first frame is presented whole"
        );

        hover.set(true);
        let (_, _, rects, pixels) = host.paint_damage();
        let touched: u32 = rects.iter().map(|r| r.2 * r.3).sum();
        assert!(
            touched > 0 && touched < w * h / 2,
            "hover is local: {rects:?}"
        );
        // The hovered square is composited over the backdrop picture, not over black.
        let at = (20 * w as usize + 20) * 4;
        assert!(
            pixels[at + 2] > 150,
            "red foreground: {:?}",
            &pixels[at..at + 4]
        );
        assert_eq!(pixels[at + 3], 255);
        let far = (80 * w as usize + 150) * 4;
        assert_eq!(
            &pixels[far..far + 3],
            &[120, 80, 40],
            "backdrop picture (BGR)"
        );

        shade.set(200);
        let (_, _, rects, pixels) = host.paint_damage();
        assert_eq!(
            rects,
            vec![(0, 0, w, h)],
            "a new backdrop recomposites everything"
        );
        assert_eq!(&pixels[far..far + 3], &[120, 80, 200]);

        // A screenshot must include the backdrop, even without continuous capture.
        let shot = host.frame();
        assert_eq!(shot.pixel(150, 80), crate::Color::rgb(200, 80, 120));

        // Switching to a recorded scene and back must not reuse either stale backing.
        host.scene = Some(crate::scene::Scene::empty(crate::Color::BLACK));
        assert_eq!(host.paint_damage().2, vec![(0, 0, w, h)]);
        assert!(host.paint_damage().2.is_empty());
        host.scene = None;
        let (_, _, rects, pixels) = host.paint_damage();
        assert_eq!(rects, vec![(0, 0, w, h)]);
        assert_eq!(&pixels[far..far + 3], &[120, 80, 200]);

        host.invalidate();
        let (_, _, rects, _) = host.paint_damage();
        assert_eq!(
            rects,
            vec![(0, 0, w, h)],
            "an exposure presents the whole window"
        );
        let (_, _, rects, _) = host.paint_damage();
        assert!(rects.is_empty(), "nothing changed, nothing presented");
        Ok(())
    }

    #[test]
    fn premultiplied_bgra_scales_colour_by_alpha() {
        let mut out = [0u8; 8];
        rgba_to_premultiplied_bgra(&[200, 100, 50, 128, 10, 20, 30, 255], &mut out);
        assert_eq!(out, [25, 50, 100, 128, 30, 20, 10, 255]);
    }

    #[test]
    fn panel_hosts_paint_transparent_and_normal_hosts_opaque() -> Result<(), String> {
        use crate::{
            Theme,
            platform::WindowContent,
            window::{PanelStyle, WindowKind, WindowSettings},
        };
        let theme = Theme::default_dark();
        let mut settings =
            WindowSettings::from(WindowConfig::desktop("Panel", 40, 30, theme.clone()));
        settings.kind = WindowKind::Panel(PanelStyle::overlay());
        let scene = crate::scene::Scene::empty(crate::Color::TRANSPARENT);
        let mut panel = Host::with_content(settings, WindowContent::Scene(scene))?;
        assert!(matches!(panel.kind(), WindowKind::Panel(_)));
        let (w, h, pixels) = panel.paint();
        assert_eq!((w, h), (40, 30));
        assert!(pixels.chunks_exact(4).all(|p| p == [0, 0, 0, 0]));

        let settings = WindowSettings::from(WindowConfig::desktop("Normal", 40, 30, theme));
        let scene = crate::scene::Scene::empty(crate::Color::rgb(10, 20, 30));
        let mut normal = Host::with_content(settings, WindowContent::Scene(scene))?;
        assert!(normal.paint().2.chunks_exact(4).all(|p| p[3] == 255));
        Ok(())
    }

    /// A chat waits in the tray with the caret in its message field.
    #[test]
    fn a_window_nobody_sees_paints_and_animates_only_for_who_takes_its_frames() -> Result<(), String>
    {
        let handle = crate::platform::WindowHandle::new();
        let mut config =
            crate::platform::WindowConfig::desktop("Example", 80, 60, crate::Theme::default_dark());
        config.handle = Some(handle.clone());
        let mut host = Host::new(config, crate::TextBox::new())?;
        host.dispatch(Event::FocusGained);
        host.paint();
        let second = std::time::Duration::from_secs(1);
        assert!(host.next_tick().is_some() && host.tick_period() < second);
        host.set_unseen(true);
        handle.request_redraw();
        assert!(host.pump_wakes());
        assert!(!host.wants_frame());
        assert_eq!(host.tick_period(), second);
        assert!(handle.set_frame_capture(true));
        assert!(host.wants_frame() && host.tick_period() < second);
        assert!(handle.set_frame_capture(false));
        host.set_unseen(false);
        assert!(host.wants_frame() && host.tick_period() < second);
        Ok(())
    }

    /// A finger moves the window by the title bar an app draws, but not by a button in it.
    #[test]
    fn a_finger_holds_the_window_where_the_title_bar_is_empty() -> Result<(), String> {
        use crate::{Button, Column, Point, Row, Scrollable, Theme, platform::WindowChrome};
        let mut config = WindowConfig::desktop("Example", 400, 300, Theme::default_dark());
        config.chrome = WindowChrome::custom(48.);
        let mut host = Host::new(config, Row::new().push(Button::new("Back")))?;
        assert!(!host.is_window_at(Point::new(20., 16.)), "the button");
        assert!(host.is_window_at(Point::new(300., 16.)), "beside it");
        assert!(!host.is_window_at(Point::new(300., 200.)), "the page");
        // The rows of a list that was scrolled lie behind the title bar, where nobody sees them.
        let mut page = Column::new();
        for n in 0..40 {
            page = page.push(Button::new(format!("A long name for row {n}")));
        }
        let head = Row::new().push(Button::new("Back"));
        host.widget = Box::new(Column::new().push(head).push(Scrollable::new(page)));
        host.paint();
        host.dispatch(Event::Scroll {
            pos: Point::new(100., 200.),
            delta_x: 0.,
            delta_y: 300.,
            modifiers: Default::default(),
        });
        host.paint();
        assert!(host.is_window_at(Point::new(100., 8.)), "over the list");
        Ok(())
    }

    #[test]
    fn native_host_tracks_focus_capture_and_frame_requests() -> Result<(), String> {
        use crate::{Key, MouseButton, Point, TextBox, Theme, audit_tree};

        for theme in [Theme::default_dark(), Theme::default_light()] {
            for compact in [false, true] {
                let mut config = WindowConfig::desktop("Example", 320, 120, theme.clone());
                config.compact = compact;
                let handle = WindowHandle::new();
                config.handle = Some(handle.clone());
                let field = TextBox::new().with_label("Project name");
                let id = field.id();
                let mut host = Host::new(config, field)?;
                assert_eq!(host.focus, Some(id));
                assert!(!host.input.focus_visible);
                let ctx = context(&host.config, host.focus, false, 1.);
                let viewport = Rect::new(0., 0., 320., 120.);
                let node = host
                    .widget
                    .layout(viewport.inset(Insets::all(theme.spacing.s6)), &ctx);
                assert!(audit_tree(&node, viewport, compact).is_empty());
                assert_eq!(host.paint().2.len(), 320 * 120 * 4);
                // An unchanged frame reports no damage.
                assert!(host.paint_damage().2.is_empty());
                assert!(handle.set_frame_capture(true));
                assert!(host.paint_damage().2.is_empty());
                assert_eq!(
                    handle.last_frame().ok_or("missing frame")?.data,
                    host.surface.pixmap.data
                );
                assert!(!host.dirty);
                host.dispatch(Event::KeyDown {
                    keypad: false,
                    key: Key::Tab,
                    modifiers: Default::default(),
                });
                assert!(host.input.focus_visible && host.dirty);
                host.dispatch(Event::PointerDown {
                    pos: Point::new(60., 60.),
                    button: MouseButton::Left,
                    modifiers: Default::default(),
                });
                assert!(!host.input.focus_visible);
                assert_eq!(host.input.capture.captured(), Some(id));
                assert!(host.last_tick.is_some());
                host.tick();
                host.dispatch(Event::FocusLost);
                assert_eq!(host.input.capture.captured(), None);
                assert!(host.last_tick.is_none());
                assert_eq!(host.focus, None);
                host.tick();
                assert!(host.last_tick.is_none());
                host.dispatch(Event::FocusGained);
                assert_eq!(host.focus, Some(id));
                host.resize(400, 150)?;
                assert_eq!(host.paint().2.len(), 400 * 150 * 4);
            }
        }
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
use crate::{Key, Modifiers, MouseButton, Point};

/// Whether an X11 keysym is a keypad key (`KP_Space` through `KP_Equal`, including the
/// `KP_Home`..`KP_Delete` navigation keys and `KP_Enter`).
#[cfg(not(target_os = "windows"))]
#[must_use]
pub fn is_keypad_keysym(keysym: u32) -> bool {
    (0xff80..=0xffbd).contains(&keysym)
}

/// Converts navigation, editing, keypad, Latin-1 and Unicode X11 key symbols.
#[cfg(not(target_os = "windows"))]
#[must_use]
pub fn translate_keysym(keysym: u32) -> Key {
    match keysym {
        0xff08 => Key::Backspace,
        0xffff | 0xff9f => Key::Delete,
        0xff0d | 0xff8d => Key::Enter,
        0xff1b => Key::Escape,
        0xff09 | 0xfe20 | 0xff89 => Key::Tab,
        0xff50 | 0xff95 => Key::Home,
        0xff57 | 0xff9c => Key::End,
        0xff55 | 0xff9a => Key::PageUp,
        0xff56 | 0xff9b => Key::PageDown,
        0xff51 | 0xff96 => Key::ArrowLeft,
        0xff52 | 0xff97 => Key::ArrowUp,
        0xff53 | 0xff98 => Key::ArrowRight,
        0xff54 | 0xff99 => Key::ArrowDown,
        0xffbe..=0xffd5 => Key::function((keysym - 0xffbd) as u8),
        // The keypad's PF1 to PF4 and its Insert with Num Lock off.
        0xff91..=0xff94 => Key::function((keysym - 0xff90) as u8),
        0xff63 | 0xff9e => Key::INSERT,
        0xff67 => Key::MENU,
        0xff80 => Key::Character(' '),
        0xffbd => Key::Character('='),
        0xffaa..=0xffb9 => Key::Character((keysym as u8 - 0x80) as char),
        0x20..=0x7e | 0xa0..=0xff => Key::Character(keysym as u8 as char),
        0x01000000..=0x0110ffff => char::from_u32(keysym & 0xffffff)
            .filter(|c| !c.is_control())
            .map_or(Key::Unknown, Key::Character),
        _ => Key::Unknown,
    }
}

/// The key an X11 key press reports. `symbol` has Shift and the locks applied, `code` is the X11 key
/// code and `unicode` knows the letters of the older symbol sets (Cyrillic, Greek, Polish and
/// others), which most layouts still send.
#[cfg(not(target_os = "windows"))]
#[must_use]
pub fn x11_key(
    symbol: u32,
    code: u32,
    modifiers: Modifiers,
    unicode: impl Fn(u32) -> Option<char>,
) -> Key {
    let key = translate_keysym(symbol);
    let typed = match key {
        Key::Character(c) => Some(c),
        Key::Unknown => unicode(symbol).filter(|c| !c.is_control()),
        _ => return key,
    };
    // An X11 key code is eight higher than the input code.
    let us = crate::input::us_character(code.saturating_sub(8));
    // A key without any character, such as Shift itself, is not the letter on it.
    if typed.is_none() && us.is_none() {
        return Key::Unknown;
    }
    crate::input::shortcut_character(typed, us, modifiers).map_or(Key::Unknown, Key::Character)
}

/// Maps Shift, Control, Mod1 (Alt) and Mod4 (Super) independently of lock/button masks.
#[cfg(not(target_os = "windows"))]
#[must_use]
pub fn translate_modifiers(state: u32) -> Modifiers {
    Modifiers {
        shift: state & 1 != 0,
        ctrl: state & 4 != 0,
        alt: state & 8 != 0,
        meta: state & 64 != 0,
    }
}

/// Updates the previous press and returns the click count. X server timestamps
/// wrap every 2^32 milliseconds. Allow 400 ms and four pixels of movement.
#[cfg(not(target_os = "windows"))]
#[must_use]
pub fn detect_multiclick(
    last: &mut Option<(u32, Point, MouseButton, u8)>,
    time: u32,
    pos: Point,
    button: MouseButton,
) -> u8 {
    let count = match *last {
        Some((t, p, b, n))
            if b == button
                && time.wrapping_sub(t) <= 400
                && (p.x - pos.x).hypot(p.y - pos.y) <= 4. =>
        {
            n.saturating_add(1)
        }
        _ => 1,
    };
    *last = Some((time, pos, button, count));
    count
}

/// A window size the software surface can back: the server may report one far beyond the
/// renderer's limit (16384 pixels a side), which must not end the event loop.
#[cfg(not(target_os = "windows"))]
#[must_use]
pub fn clamp_surface(width: u32, height: u32) -> (u32, u32) {
    (width.min(16_384), height.min(16_384))
}

#[cfg(target_os = "linux")]
pub(in crate::platform) use x11::{Older, parent_window};
#[cfg(target_os = "linux")]
pub use x11::{X11WindowExecutor, finish_startup, run_window, run_windows};

#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[path = "linux/frame.rs"]
mod frame;

#[cfg(target_os = "linux")]
mod x11 {
    use std::time::{Duration, Instant};
    // `tests/platform_backends.rs` reads this file from another folder, where rustfmt misses the
    // module: format it by its name.
    #[rustfmt::skip]
    mod drop;
    #[rustfmt::skip]
    mod fingers;
    #[rustfmt::skip]
    mod shadow;
    #[rustfmt::skip]
    mod sharp;
    #[rustfmt::skip]
    mod startup;
    #[rustfmt::skip]
    mod sway;
    #[rustfmt::skip]
    mod tray;
    pub use startup::finish_startup;
    pub(in crate::platform) use tray::Older;

    use super::{
        clamp_surface,
        desktop::{Host, WHEEL_STEP},
        detect_multiclick,
        frame::{Edge, class_property, icon_words},
        is_keypad_keysym, translate_modifiers, x11_key,
    };
    use crate::{
        Event, Key, MouseButton, Pixmap, Point, Widget, WindowConfig, WindowError, WindowId,
        event::TouchPhase,
        input::{CursorIcon, PointerKind, committed_text},
        platform::{
            OUTSIDE, WindowContent, WindowControl,
            dialogs::CLOSE_REQUESTED,
            identity::app_identity,
            input_method::{Act, Press, Target, Typing},
            synth::dl::Library,
            x11_scale,
        },
        scene::Scene,
        window::{PanelStyle, WindowAction, WindowCommandExecutor, WindowKind, WindowSettings},
    };
    use std::cell::RefCell;
    use std::ffi::{CString, c_char, c_int, c_long, c_ulong, c_void};
    use std::ptr::{null, null_mut};
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::sync::mpsc::{Receiver, TryRecvError};

    type Handle = *mut c_void;
    type Xid = c_ulong;

    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }

    unsafe extern "C" {
        fn poll(fds: *mut c_void, count: c_ulong, timeout: c_int) -> c_int;
        fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
        fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
        fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
        fn close(fd: c_int) -> c_int;
    }

    /// Non-blocking self-pipe whose write end any thread may poke to interrupt `poll`.
    struct WakePipe {
        read: c_int,
        write: c_int,
    }

    impl WakePipe {
        fn new() -> Result<Self, String> {
            let mut fds = [0 as c_int; 2];
            // O_CLOEXEC (0o2000000) keeps the pipe out of child processes; O_NONBLOCK = 0o4000.
            if unsafe { pipe2(fds.as_mut_ptr(), 0o2_000_000 | 0o4000) } != 0 {
                return Err(format!("pipe: {}", std::io::Error::last_os_error()));
            }
            Ok(Self {
                read: fds[0],
                write: fds[1],
            })
        }
        fn poke(&self) {
            // A full pipe already guarantees a pending wake, so the result is irrelevant.
            let byte = 1u8;
            unsafe { write(self.write, (&byte as *const u8).cast(), 1) };
        }
        fn drain(&self) {
            let mut buf = [0u8; 64];
            while unsafe { read(self.read, buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
        }
    }

    impl Drop for WakePipe {
        fn drop(&mut self) {
            unsafe {
                close(self.read);
                close(self.write);
            }
        }
    }

    // Only the prefix accessed by the presenter is needed. Xlib owns the header.
    #[repr(C)]
    struct Image {
        width: i32,
        height: i32,
        offset: i32,
        format: i32,
        data: *mut c_char,
        order: i32,
        unit: i32,
        bit_order: i32,
        pad: i32,
        depth: i32,
        stride: i32,
        bpp: i32,
        red: c_ulong,
        green: c_ulong,
        blue: c_ulong,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Header {
        kind: i32,
        serial: c_ulong,
        sent: i32,
        display: Handle,
        window: Xid,
    }

    // XKeyEvent and XButtonEvent have identical layouts. XMotionEvent has
    // the same prefix through state.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Input {
        header: Header,
        root: Xid,
        child: Xid,
        time: c_ulong,
        x: i32,
        y: i32,
        root_x: i32,
        root_y: i32,
        state: u32,
        detail: u32,
        same_screen: i32,
    }

    /// `XFocusChangeEvent`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Focus {
        header: Header,
        mode: i32,
        detail: i32,
    }

    /// `XCrossingEvent`. Unlike the other input events it has its state at the end.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Crossing {
        header: Header,
        root: Xid,
        child: Xid,
        time: c_ulong,
        x: i32,
        y: i32,
        root_x: i32,
        root_y: i32,
        mode: i32,
        detail: i32,
        same_screen: i32,
        focus: i32,
        state: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Expose {
        header: Header,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        count: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Configure {
        header: Header,
        window: Xid,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Property {
        header: Header,
        atom: Xid,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Client {
        header: Header,
        message_type: Xid,
        format: i32,
        data: [c_long; 5],
    }

    // XSelectionEvent. The header's window is the one that asked.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Selection {
        header: Header,
        selection: Xid,
        target: Xid,
        property: Xid,
        time: c_ulong,
    }

    #[repr(C)]
    union XEvent {
        kind: i32,
        header: Header,
        input: Input,
        crossing: Crossing,
        focus: Focus,
        expose: Expose,
        configure: Configure,
        client: Client,
        property: Property,
        selection: Selection,
        cookie: fingers::Cookie,
        pad: [c_long; 24],
    }

    // Keep the library alive until after all display resources have been freed.
    macro_rules! xlib {
        ($($name:ident($($arg:ty),*) -> $ret:ty;)+) => {
            #[allow(non_snake_case)]
            struct Xlib {
                _library: Library,
                $($name: unsafe extern "C" fn($($arg),*) -> $ret,)+
            }

            impl Xlib {
                fn load() -> Result<Self, String> {
                    let library = Library::open(&[c"libX11.so.6", c"libX11.so"])
                        .ok_or("The X11 libraries are missing. Install libX11 (libx11-6 on Debian and Ubuntu).")?;
                    Ok(Self {
                        $($name: {
                            let missing = || format!("The X11 libraries are too old: {} is missing.", stringify!($name));
                            let name = concat!(stringify!($name), "\0");
                            let name = std::ffi::CStr::from_bytes_with_nul(name.as_bytes())
                                .map_err(|_| missing())?;
                            library.symbol(name).ok_or_else(missing)?
                        },)+
                        _library: library,
                    })
                }
            }
        };
    }

    xlib! {
        XOpenDisplay(*const c_char) -> Handle;
        XGetSelectionOwner(Handle,Xid) -> Xid;
        XConvertSelection(Handle,Xid,Xid,Xid,Xid,c_ulong) -> i32;
        XGrabServer(Handle) -> i32;
        XUngrabServer(Handle) -> i32;
        XGetWindowProperty(Handle,Xid,Xid,c_long,c_long,i32,Xid,*mut Xid,*mut i32,*mut c_ulong,*mut c_ulong,*mut *mut u8) -> i32;
        XFree(Handle) -> i32;
        XCloseDisplay(Handle) -> i32;
        XDefaultScreen(Handle) -> i32;
        XRootWindow(Handle, i32) -> Xid;
        XDefaultVisual(Handle, i32) -> Handle;
        XDefaultDepth(Handle, i32) -> i32;
        XConnectionNumber(Handle) -> i32;
        XCreateSimpleWindow(Handle, Xid, i32, i32, u32, u32, u32, c_ulong, c_ulong) -> Xid;
        XDestroyWindow(Handle, Xid) -> i32;
        XStoreName(Handle, Xid, *const c_char) -> i32;
        XInternAtom(Handle, *const c_char, i32) -> Xid;
        XSetWMProtocols(Handle, Xid, *mut Xid, i32) -> i32;
        XSelectInput(Handle, Xid, c_long) -> i32;
        XMapWindow(Handle, Xid) -> i32;
        XSetWindowBackground(Handle, Xid, c_ulong) -> i32;
        XSetWindowBackgroundPixmap(Handle, Xid, Xid) -> i32;
        XCreateGC(Handle, Xid, c_ulong, Handle) -> Handle;
        XFreeGC(Handle, Handle) -> i32;
        XCreatePixmap(Handle, Xid, u32, u32, u32) -> Xid;
        XFreePixmap(Handle, Xid) -> i32;
        XCreateImage(Handle, Handle, u32, i32, i32, *mut c_char, u32, u32, i32, i32) -> *mut Image;
        XPutImage(Handle, Xid, Handle, *mut Image, i32, i32, i32, i32, u32, u32) -> i32;
        XDestroyImage(*mut Image) -> i32;
        XGetImage(Handle, Xid, i32, i32, u32, u32, c_ulong, i32) -> *mut Image;
        XClearWindow(Handle, Xid) -> i32;
        XFlush(Handle) -> i32;
        XPending(Handle) -> i32;
        XNextEvent(Handle, *mut XEvent) -> i32;
        XLookupString(*mut Input, *mut c_char, i32, *mut Xid, Handle) -> i32;
        XCreateFontCursor(Handle, u32) -> Xid;
        XDefineCursor(Handle, Xid, Xid) -> i32;
        XFreeCursor(Handle, Xid) -> i32;
        XChangeProperty(Handle, Xid, Xid, Xid, i32, i32, *const u8, i32) -> i32;
        XSendEvent(Handle, Xid, i32, c_long, *mut XEvent) -> i32;
        XUngrabPointer(Handle, c_ulong) -> i32;
        XIconifyWindow(Handle, Xid, i32) -> i32;
        XWithdrawWindow(Handle, Xid, i32) -> i32;
        XSetWMNormalHints(Handle, Xid, *mut SizeHints) -> ();
        XDisplayWidth(Handle, i32) -> i32;
        XDisplayHeight(Handle, i32) -> i32;
        XCreateWindow(Handle, Xid, i32, i32, u32, u32, u32, i32, u32, Handle, c_ulong, *mut SetWindowAttributes) -> Xid;
        XMatchVisualInfo(Handle, i32, i32, i32, *mut VisualInfo) -> i32;
        XCreateColormap(Handle, Xid, Handle, i32) -> Xid;
        XFreeColormap(Handle, Xid) -> i32;
        XMoveWindow(Handle, Xid, i32, i32) -> i32;
        XResizeWindow(Handle, Xid, u32, u32) -> i32;
        XMoveResizeWindow(Handle, Xid, i32, i32, u32, u32) -> i32;
        XRaiseWindow(Handle, Xid) -> i32;
        XGetGeometry(Handle, Xid, *mut Xid, *mut i32, *mut i32, *mut u32, *mut u32, *mut u32, *mut u32) -> i32;
        XSetWMHints(Handle, Xid, *mut WmHints) -> i32;
        XTranslateCoordinates(Handle, Xid, Xid, i32, i32, *mut i32, *mut i32, *mut Xid) -> i32;
        XSetErrorHandler(Option<unsafe extern "C" fn(Handle, *mut c_void) -> c_int>) -> *mut c_void;
    }

    /// What `libxkbcommon` knows about key symbols. Every Linux desktop has it. Without it the
    /// letters of older symbol sets stay unknown.
    pub(super) struct KeySymbols {
        _library: Library,
        to_utf32: unsafe extern "C" fn(u32) -> u32,
    }

    impl KeySymbols {
        pub(super) fn load() -> Option<Self> {
            let library = Library::open(&[c"libxkbcommon.so.0", c"libxkbcommon.so"])?;
            Some(Self {
                to_utf32: library.symbol(c"xkb_keysym_to_utf32")?,
                _library: library,
            })
        }

        pub(super) fn character(&self, symbol: u32) -> Option<char> {
            // Safety: a pure function of one number. Zero means that there is no character.
            let c = unsafe { (self.to_utf32)(symbol) };
            char::from_u32(c).filter(|c| *c != '\0')
        }
    }

    /// Xlib's default handler exits the process on any protocol error, such as a request for a
    /// window that was just destroyed.
    unsafe extern "C" fn ignore_error(_: Handle, _: *mut c_void) -> c_int {
        0
    }

    /// `XSetWindowAttributes`.
    #[repr(C)]
    struct SetWindowAttributes {
        background_pixmap: Xid,
        background_pixel: c_ulong,
        border_pixmap: Xid,
        border_pixel: c_ulong,
        bit_gravity: i32,
        win_gravity: i32,
        backing_store: i32,
        backing_planes: c_ulong,
        backing_pixel: c_ulong,
        save_under: i32,
        event_mask: c_long,
        do_not_propagate: c_long,
        override_redirect: i32,
        colormap: Xid,
        cursor: Xid,
    }

    /// `XVisualInfo`.
    #[repr(C)]
    struct VisualInfo {
        visual: Handle,
        visual_id: c_ulong,
        screen: i32,
        depth: i32,
        class: i32,
        red_mask: c_ulong,
        green_mask: c_ulong,
        blue_mask: c_ulong,
        colormap_size: i32,
        bits_per_rgb: i32,
    }

    /// `XWMHints`.
    #[repr(C)]
    struct WmHints {
        flags: c_long,
        input: i32,
        initial_state: i32,
        icon_pixmap: Xid,
        icon_window: Xid,
        icon_x: i32,
        icon_y: i32,
        icon_mask: Xid,
        window_group: Xid,
    }

    /// `XSizeHints`
    #[repr(C)]
    #[derive(Default)]
    struct SizeHints {
        flags: c_long,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        min_width: i32,
        min_height: i32,
        max_width: i32,
        max_height: i32,
        increments: [i32; 2],
        aspects: [i32; 4],
        base: [i32; 2],
        gravity: i32,
    }

    /// The Shape extension (libXext), used for the input region of click-through panels and for
    /// their outline on a screen without a compositor.
    struct Xext {
        _library: Library,
        combine_rectangles:
            unsafe extern "C" fn(Handle, Xid, i32, i32, i32, *const c_void, i32, i32, i32),
        combine_mask: unsafe extern "C" fn(Handle, Xid, i32, i32, i32, Xid, i32),
    }

    impl Xext {
        fn load() -> Option<Self> {
            let library = Library::open(&[c"libXext.so.6", c"libXext.so"])?;
            Some(Self {
                combine_rectangles: library.symbol(c"XShapeCombineRectangles")?,
                combine_mask: library.symbol(c"XShapeCombineMask")?,
                _library: library,
            })
        }
    }

    /// News about the monitors (libXrandr). A desktop writes its work area before the server has
    /// the monitor that came or went, so the work area alone leads to half of the new layout.
    struct Monitors {
        _library: Library,
        update: unsafe extern "C" fn(*mut XEvent) -> i32,
        /// The number of its first event, `RRScreenChangeNotify`.
        changed: i32,
    }

    impl Monitors {
        fn watch(display: Handle, root: Xid) -> Option<Self> {
            type Query = unsafe extern "C" fn(Handle, *mut i32, *mut i32) -> i32;
            type Select = unsafe extern "C" fn(Handle, Xid, i32);
            let library = Library::open(&[c"libXrandr.so.2", c"libXrandr.so"])?;
            let query: Query = library.symbol(c"XRRQueryExtension")?;
            let select: Select = library.symbol(c"XRRSelectInput")?;
            let (mut changed, mut error) = (0, 0);
            // SAFETY: the signatures of libXrandr, on a live connection.
            unsafe {
                if query(display, &mut changed, &mut error) == 0 {
                    return None;
                }
                select(display, root, 1); // RRScreenChangeNotifyMask
            }
            Some(Self {
                update: library.symbol(c"XRRUpdateConfiguration")?,
                changed,
                _library: library,
            })
        }

        /// Whether `event` says that the monitors are different. Xlib then knows the new size.
        fn heard(&self, event: &XEvent) -> bool {
            // SAFETY: every event starts with its kind, and the call only reads the event.
            unsafe {
                let mine = event.kind == self.changed;
                if mine {
                    (self.update)(std::ptr::from_ref(event).cast_mut());
                }
                mine
            }
        }
    }

    /// One connection to the X server, shared by every window of the application.
    struct Conn {
        x: Xlib,
        xext: Option<Xext>,
        monitors: Option<Monitors>,
        fingers: Option<fingers::Fingers>,
        symbols: Option<KeySymbols>,
        display: Handle,
        screen: i32,
        root: Xid,
        protocols: Xid,
        delete: Xid,
        settings_selection: Xid,
        /// Owned by the program that mixes transparent windows, if one runs.
        compositor_selection: Xid,
        settings_property: Xid,
        manager_atom: Xid,
        manager: std::cell::Cell<Xid>,
        ping: Xid,
        /// Settings of the whole screen, the scale among them.
        resources: Xid,
        work_area: Xid,
        state: Xid,
        maximized: [Xid; 2],
        fullscreen: Xid,
        minimized: Xid,
        /// Whether the desktop shows what a window draws, see [`Frozen`].
        shown: Xid,
        drop: drop::Names,
    }

    impl Drop for Conn {
        fn drop(&mut self) {
            unsafe {
                (self.x.XCloseDisplay)(self.display);
            }
        }
    }

    impl Conn {
        fn reduced_motion(&self) -> bool {
            let x = &self.x;
            let d = self.display;
            let (mut actual, mut format, mut len, mut remaining, mut data) =
                (0, 0, 0, 0, null_mut());
            // SAFETY: keep the owner alive across subscription and bounded
            // property read. Release the server before parsing or dispatching.
            unsafe {
                (x.XGrabServer)(d);
                let owner = (x.XGetSelectionOwner)(d, self.settings_selection);
                if owner == 0 || owner == self.root {
                    self.manager.set(0);
                    (x.XUngrabServer)(d);
                    (x.XFlush)(d);
                    return false;
                }
                if owner != self.manager.get() {
                    (x.XSelectInput)(d, owner, (1 << 17) | (1 << 22)); // structure and property changes
                    self.manager.set(owner);
                }
                // XGetWindowProperty counts 32-bit units. Limit input to 256 KiB.
                let property = self.settings_property;
                let status = (x.XGetWindowProperty)(
                    d,
                    owner,
                    property,
                    0,
                    65536,
                    0,
                    property,
                    &mut actual,
                    &mut format,
                    &mut len,
                    &mut remaining,
                    &mut data,
                );
                (x.XUngrabServer)(d);
                (x.XFlush)(d);
                if data.is_null() {
                    return false;
                }
                let reduced = status == 0
                    && actual == property
                    && format == 8
                    && remaining == 0
                    && len <= 262144
                    && crate::platform::motion::xsettings_reduced(std::slice::from_raw_parts(
                        data,
                        len as usize,
                    ))
                    .unwrap_or(false);
                (x.XFree)(data.cast());
                reduced
            }
        }

        /// The name of the window manager, empty when none says it.
        fn manager_name(&self) -> String {
            let atom = |name: &std::ffi::CStr| unsafe {
                (self.x.XInternAtom)(self.display, name.as_ptr(), 0)
            };
            let check = self.longs(self.root, atom(c"_NET_SUPPORTING_WM_CHECK"));
            check.first().map_or_else(String::new, |window| {
                self.text(*window as Xid, atom(c"_NET_WM_NAME"))
            })
        }

        /// Whether a program mixes transparent windows with those below them.
        fn compositor(&self) -> bool {
            unsafe { (self.x.XGetSelectionOwner)(self.display, self.compositor_selection) != 0 }
        }

        fn open() -> Result<Rc<Self>, String> {
            let x = Xlib::load()?;
            unsafe {
                let ask = || Some((x.XOpenDisplay)(null())).filter(|d| !d.is_null());
                let named = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
                let Some(display) = startup::until_answered(named, ask, std::thread::sleep) else {
                    return Err("There is no X11 display to open a window on. Start this on a graphical desktop; a Wayland desktop needs XWayland.".into());
                };
                (x.XSetErrorHandler)(Some(ignore_error));
                let screen = (x.XDefaultScreen)(display);
                let selection =
                    CString::new(format!("_XSETTINGS_S{screen}")).map_err(|e| e.to_string())?;
                let compositor =
                    CString::new(format!("_NET_WM_CM_S{screen}")).map_err(|e| e.to_string())?;
                // Subscribe once per connection to ICCCM manager announcements.
                // Changes of the resource database are changes of a property.
                (x.XSelectInput)(
                    display,
                    (x.XRootWindow)(display, screen),
                    (1 << 17) | (1 << 22),
                );
                let atom = |name: &std::ffi::CStr| (x.XInternAtom)(display, name.as_ptr(), 0);
                let conn = Self {
                    ping: atom(c"_NET_WM_PING"),
                    resources: atom(c"RESOURCE_MANAGER"),
                    work_area: atom(c"_NET_WORKAREA"),
                    state: atom(c"_NET_WM_STATE"),
                    maximized: [
                        atom(c"_NET_WM_STATE_MAXIMIZED_VERT"),
                        atom(c"_NET_WM_STATE_MAXIMIZED_HORZ"),
                    ],
                    fullscreen: atom(c"_NET_WM_STATE_FULLSCREEN"),
                    minimized: atom(c"_NET_WM_STATE_HIDDEN"),
                    shown: atom(c"_XWAYLAND_ALLOW_COMMITS"),
                    drop: drop::Names::new(atom),
                    xext: Xext::load(),
                    monitors: Monitors::watch(display, (x.XRootWindow)(display, screen)),
                    fingers: fingers::Fingers::open(display),
                    symbols: KeySymbols::load(),
                    protocols: (x.XInternAtom)(display, c"WM_PROTOCOLS".as_ptr(), 0),
                    delete: (x.XInternAtom)(display, c"WM_DELETE_WINDOW".as_ptr(), 0),
                    root: (x.XRootWindow)(display, screen),
                    screen,
                    settings_selection: (x.XInternAtom)(display, selection.as_ptr(), 0),
                    compositor_selection: (x.XInternAtom)(display, compositor.as_ptr(), 0),
                    settings_property: (x.XInternAtom)(display, c"_XSETTINGS_SETTINGS".as_ptr(), 0),
                    manager_atom: (x.XInternAtom)(display, c"MANAGER".as_ptr(), 0),
                    manager: std::cell::Cell::new(0),
                    display,
                    x,
                };
                conn.wait_for_desktop();
                x11_scale::refresh();
                Ok(Rc::new(conn))
            }
        }
    }

    impl Conn {
        /// The desktop without its panels, in X11 pixels.
        fn desktop(&self) -> (i32, i32, u32, u32) {
            // SAFETY: plain calls on a live connection.
            let (width, height) = unsafe {
                (
                    (self.x.XDisplayWidth)(self.display, self.screen).max(1),
                    (self.x.XDisplayHeight)(self.display, self.screen).max(1),
                )
            };
            // KWin may still count in an earlier, larger scale.
            match self.longs(self.root, self.work_area).as_slice() {
                &[x, y, w, h, ..]
                    if x < width as c_ulong && y < height as c_ulong && w > 0 && h > 0 =>
                {
                    (
                        x as i32,
                        y as i32,
                        w.min(width as c_ulong - x) as u32,
                        h.min(height as c_ulong - y) as u32,
                    )
                }
                _ => (0, 0, width as u32, height as u32),
            }
        }

        /// Pixels of a window of `size` points. A normal one fits on the screen beside its panels.
        fn fit(&self, size: (f32, f32), panel: bool) -> (u32, u32) {
            let pixels = |points| x11_scale::pixels(points).max(1) as u32;
            let (width, height) = (pixels(size.0), pixels(size.1));
            if panel {
                return (width, height);
            }
            let (_, _, w, h) = self.desktop();
            (width.min(w), height.min(h))
        }

        /// Whether the window manager is KWin (Plasma).
        fn is_kwin(&self) -> bool {
            // SAFETY: plain calls on a live connection.
            unsafe {
                let atom =
                    |name: &std::ffi::CStr| (self.x.XInternAtom)(self.display, name.as_ptr(), 0);
                self.longs(self.root, atom(c"_NET_SUPPORTED"))
                    .contains(&atom(c"_KDE_NET_WM_FRAME_STRUT"))
            }
        }

        /// Whether the window manager is Mutter (GNOME) or made from it: only those tell a window
        /// at which edges it is snapped.
        fn is_mutter(&self) -> bool {
            // SAFETY: plain calls on a live connection.
            unsafe {
                let atom =
                    |name: &std::ffi::CStr| (self.x.XInternAtom)(self.display, name.as_ptr(), 0);
                self.longs(self.root, atom(c"_NET_SUPPORTED"))
                    .contains(&atom(c"_GTK_EDGE_CONSTRAINTS"))
            }
        }
    }

    /// How small and large a window can get, in points.
    #[derive(Clone, Copy)]
    struct Limits {
        /// Whether the program says where the window opens.
        placed: bool,
        min: Option<crate::Size>,
        max: Option<crate::Size>,
        /// The person cannot change the size, so what the program chose is a limit too.
        fixed: bool,
    }

    impl Limits {
        fn of(settings: &WindowSettings) -> Self {
            let size = crate::Size::new(settings.width as f32, settings.height as f32);
            let fixed = (!settings.resizable).then_some(size);
            Self {
                placed: settings.position.is_some(),
                min: settings.min_size.or(fixed),
                max: fixed.filter(|_| !matches!(settings.kind, WindowKind::Panel(_))),
                fixed: fixed.is_some() && settings.min_size.is_none(),
            }
        }

        /// The program gives a window of a fixed size another one. Desktops would refuse to make it
        /// smaller than the first.
        fn follow(&mut self, size: crate::Size) {
            if self.fixed {
                self.min = Some(size);
                self.max = self.max.map(|_| size);
            }
        }

        /// The same for the window manager, which counts in pixels.
        fn hints(&self, pixels: impl Fn(f32) -> i32) -> SizeHints {
            const POSITION: c_long = 1 | (1 << 2); // by the person and by the program
            const MIN: c_long = 1 << 4;
            const MAX: c_long = 1 << 5;
            let mut hints = SizeHints::default();
            if self.placed {
                hints.flags |= POSITION;
            }
            if let Some(min) = self.min {
                hints.flags |= MIN;
                (hints.min_width, hints.min_height) = (pixels(min.width), pixels(min.height));
            }
            if let Some(max) = self.max {
                hints.flags |= MAX;
                (hints.max_width, hints.max_height) = (pixels(max.width), pixels(max.height));
            }
            hints
        }
    }

    /// One native window on the shared connection.
    struct Window {
        c: Rc<Conn>,
        id: Xid,
        gc: Handle,
        visual: Handle,
        depth: u32,
        colormap: Xid,
        /// Whether the window is cut to what it draws ([`Window::cut_out`]).
        cut: std::cell::Cell<bool>,
        limits: Limits,
        /// The shadow handed to the window manager while the window has no frame of its.
        shadow: RefCell<Option<shadow::Shadow>>,
        /// Where it belongs on sway, which would leave it in the middle of the screen.
        berth: Option<sway::Berth>,
    }

    /// The parts of a picture that are more seen than seen through, as `XRectangle`s. Equal rows
    /// below each other share theirs.
    fn opaque_areas(pixels: &[u8], width: u32) -> Vec<[u16; 4]> {
        let mut areas: Vec<[u16; 4]> = Vec::new();
        let mut above = 0;
        for (y, row) in pixels.chunks_exact(width.max(1) as usize * 4).enumerate() {
            let start = areas.len();
            let mut x = 0;
            for run in row
                .chunks_exact(4)
                .map(|pixel| pixel[3] >= 128)
                .collect::<Vec<_>>()
                .chunk_by(|a, b| a == b)
            {
                if run.first() == Some(&true) {
                    areas.push([x, y as u16, run.len() as u16, 1]);
                }
                x += run.len() as u16;
            }
            let (before, now) = areas.split_at_mut(start);
            let last = &mut before[above..];
            let same = !now.is_empty()
                && last.len() == now.len()
                && last
                    .iter()
                    .zip(now.iter())
                    .all(|(a, b)| (a[0], a[2]) == (b[0], b[2]) && usize::from(a[1] + a[3]) == y);
            if same {
                last.iter_mut().for_each(|area| area[3] += 1);
                areas.truncate(start);
                continue;
            }
            above = start;
        }
        areas
    }

    impl Drop for Window {
        fn drop(&mut self) {
            let _ = TYPED_IN.compare_exchange(self.id, 0, Relaxed, Relaxed);
            // Null/zero handles also cover partial initialization.
            unsafe {
                if !self.gc.is_null() {
                    (self.c.x.XFreeGC)(self.c.display, self.gc);
                }
                if self.id != 0 {
                    (self.c.x.XDestroyWindow)(self.c.display, self.id);
                }
                if self.colormap != 0 {
                    (self.c.x.XFreeColormap)(self.c.display, self.colormap);
                }
                (self.c.x.XFlush)(self.c.display);
            }
        }
    }

    /// What a panel says it is to the window manager.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum PanelHint {
        /// A small window next to the others, which can take the keyboard.
        Utility,
        /// The same on Hyprland, which gives a utility no focus when it opens and ignores the
        /// request for it: a menu never heard that the person went on.
        Dialog,
        /// Window managers neither focus a dock nor let the person resize it.
        Dock,
        /// The window manager keeps out: the panel stays where the program puts it.
        Free,
        /// The same as a dock. Hyprland gives a press on any other free panel to the program
        /// that has the keyboard, and lets a free window of the normal type take the keyboard.
        FreeDock,
    }

    impl PanelHint {
        fn of(focusable: bool, manager: &str) -> Self {
            let hyprland = manager.starts_with("Hyprland");
            match manager {
                _ if focusable && hyprland => Self::Dialog,
                _ if focusable => Self::Utility,
                // i3 stretches a dock over the whole width, sway makes a tile of it and Hyprland
                // puts it in a box with a border at a place of its own.
                "i3" | "wlroots wm" => Self::Free,
                _ if hyprland => Self::FreeDock,
                _ => Self::Dock,
            }
        }

        fn unmanaged(self) -> bool {
            matches!(self, Self::Free | Self::FreeDock)
        }

        fn window_type(self) -> &'static std::ffi::CStr {
            match self {
                Self::Dock | Self::FreeDock => c"_NET_WM_WINDOW_TYPE_DOCK",
                Self::Dialog => c"_NET_WM_WINDOW_TYPE_DIALOG",
                Self::Utility | Self::Free => c"_NET_WM_WINDOW_TYPE_UTILITY",
            }
        }
    }

    /// The button held on a panel and where the pointer was last seen with it. sway stops telling
    /// about the pointer when it leaves a window it does not manage, also about the release, and
    /// the panel would follow the pointer with no button down.
    #[derive(Default)]
    struct Grasp(Option<(MouseButton, Point)>);

    impl Grasp {
        /// Notes an event of the pointer. Returns the release that got lost, if one did.
        fn note(&mut self, kind: i32, state: u32, button: u32, pos: Point) -> Option<Event> {
            match kind {
                BUTTON_PRESS if button == 1 => self.0 = Some((MouseButton::Left, pos)),
                BUTTON_RELEASE if button == 1 => self.0 = None,
                // Button 1 is still down.
                MOTION if state & (1 << 8) != 0 => {
                    if let Some((_, at)) = &mut self.0 {
                        *at = pos;
                    }
                }
                MOTION => {
                    return self.0.take().map(|(button, pos)| Event::PointerUp {
                        pos,
                        button,
                        modifiers: crate::Modifiers::default(),
                    });
                }
                _ => {}
            }
            None
        }
    }

    // Keys, buttons, leaving, movement, exposure, structure, focus and properties.
    const INPUT_MASK: c_long =
        0xf | (1 << 5) | (1 << 6) | (1 << 15) | (1 << 17) | (1 << 21) | (1 << 22);

    impl Window {
        /// Opens a window. A panel gets a 32-bit ARGB visual so its transparent pixels show
        /// what is behind it (the desktop needs a compositing manager for that), the type of its
        /// [`PanelHint`] with always-on-top, skip-taskbar and sticky states, and no
        /// decorations.
        fn open(c: &Rc<Conn>, settings: &WindowSettings) -> Result<Self, String> {
            let (x, display) = (&c.x, c.display);
            let panel = match settings.kind {
                WindowKind::Panel(style) => Some(style),
                WindowKind::Normal => None,
            };
            let manager = panel.map(|_| c.manager_name()).unwrap_or_default();
            let hint = panel.map(|style| PanelHint::of(style.focusable, &manager));
            let at = settings
                .position
                .map_or((0, 0), |p| (x11_scale::pixels(p.x), x11_scale::pixels(p.y)));
            let (width, height) = c.fit(
                (settings.width as f32, settings.height as f32),
                panel.is_some(),
            );
            unsafe {
                let mut window = Self {
                    c: Rc::clone(c),
                    id: 0,
                    gc: null_mut(),
                    visual: (x.XDefaultVisual)(display, c.screen),
                    depth: (x.XDefaultDepth)(display, c.screen) as u32,
                    colormap: 0,
                    cut: std::cell::Cell::new(false),
                    limits: Limits::of(settings),
                    shadow: RefCell::new(None),
                    berth: hint
                        .filter(|hint| !hint.unmanaged() && settings.position.is_some())
                        .and_then(|_| sway::Berth::new(&manager, at)),
                };
                let id = if panel.is_some() {
                    let mut info = std::mem::zeroed::<VisualInfo>();
                    // TrueColor = 4. A 32-bit TrueColor visual carries per-pixel alpha.
                    if (x.XMatchVisualInfo)(display, c.screen, 32, 4, &mut info) == 0 {
                        return Err(
                            "The X server has no 32-bit ARGB visual for transparent panels.".into(),
                        );
                    }
                    window.visual = info.visual;
                    window.depth = 32;
                    window.colormap = (x.XCreateColormap)(display, c.root, info.visual, 0);
                    let mut attributes = std::mem::zeroed::<SetWindowAttributes>();
                    attributes.colormap = window.colormap;
                    attributes.event_mask = INPUT_MASK;
                    attributes.override_redirect = hint.is_some_and(PanelHint::unmanaged).into();
                    // CWBackPixel | CWBorderPixel | CWOverrideRedirect | CWEventMask | CWColormap
                    (x.XCreateWindow)(
                        display,
                        c.root,
                        at.0,
                        at.1,
                        width,
                        height,
                        0,
                        32,
                        1, // InputOutput
                        info.visual,
                        (1 << 1) | (1 << 3) | (1 << 9) | (1 << 11) | (1 << 13),
                        &mut attributes,
                    )
                } else {
                    (x.XCreateSimpleWindow)(display, c.root, at.0, at.1, width, height, 0, 0, 0)
                };
                if id == 0 {
                    return Err("Could not create X11 window".into());
                }
                window.id = id;
                window.set_title(&settings.title);
                window.identify();
                window.set_sizes();
                let mut protocols = [c.delete, c.ping];
                (x.XSetWMProtocols)(display, id, protocols.as_mut_ptr(), 2);
                window.take_drops();
                (x.XSelectInput)(display, id, INPUT_MASK);
                if let Some(fingers) = &c.fingers {
                    fingers.watch(display, id);
                }
                window.gc = (x.XCreateGC)(display, id, 0, null_mut());
                if window.gc.is_null() {
                    return Err("Could not create X11 graphics context".into());
                }
                match panel.zip(hint) {
                    Some((style, hint)) => {
                        window.decorate(true);
                        window.set_panel_hints(&style, hint);
                        window.set_click_through(style.click_through);
                    }
                    None => {
                        window.frame(settings.chrome.is_custom());
                        window.set_input_hint(true);
                        let handle = settings.handle.as_ref();
                        if handle.is_some_and(|handle| handle.take_opens_maximized()) {
                            window.open_maximized();
                        }
                    }
                }
                let start = panel
                    .is_none()
                    .then(|| {
                        let passive = settings
                            .handle
                            .as_ref()
                            .is_some_and(|h| h.take_passive_start());
                        window.take_start(passive)
                    })
                    .flatten();
                window.bare();
                (x.XMapWindow)(display, id);
                if let Some(start) = start {
                    window.end_start(start);
                }
                if settings.position.is_some() {
                    // Some window managers place a new window; ask again once it is mapped.
                    (x.XMoveWindow)(display, id, at.0, at.1);
                }
                (x.XFlush)(display);
                Ok(window)
            }
        }

        /// Leaves the window without a background until the server asks for its picture: sway
        /// loses a first picture that comes before it knows the window, and the window then stays
        /// invisible. `Slot::seen` gives the background back.
        fn bare(&self) {
            // SAFETY: a plain call on a live connection and window. No pixmap means none at all.
            unsafe { (self.c.x.XSetWindowBackgroundPixmap)(self.c.display, self.id, 0) };
        }

        /// Sets both the legacy name and the UTF-8 `_NET_WM_NAME` that window managers read.
        fn set_title(&self, title: &str) {
            let title = title.replace('\0', "");
            let Ok(legacy) = CString::new(title.as_str()) else {
                return;
            };
            let (name, utf8) = (self.atom(c"_NET_WM_NAME"), self.atom(c"UTF8_STRING"));
            unsafe {
                (self.c.x.XStoreName)(self.c.display, self.id, legacy.as_ptr());
                (self.c.x.XChangeProperty)(
                    self.c.display,
                    self.id,
                    name,
                    utf8,
                    8,
                    0, // PropModeReplace
                    title.as_ptr(),
                    title.len() as i32,
                );
            }
        }

        /// Says which program and process the window belongs to.
        fn identify(&self) {
            let identity = app_identity();
            let class = class_property(&identity.id);
            // SAFETY: Xlib copies the bytes, `len` of them.
            let text = |property: Xid, bytes: &[u8]| unsafe {
                (self.c.x.XChangeProperty)(
                    self.c.display,
                    self.id,
                    property,
                    31, // XA_STRING
                    8,
                    0,
                    bytes.as_ptr(),
                    bytes.len() as i32,
                );
            };
            text(self.atom(c"WM_CLASS"), &class);
            // A process number means something only with the name of its computer.
            if let Ok(host) = std::fs::read_to_string("/proc/sys/kernel/hostname") {
                text(self.atom(c"WM_CLIENT_MACHINE"), host.trim().as_bytes());
                self.set_property(self.atom(c"_NET_WM_PID"), 6, &[std::process::id().into()]);
            }
            let icon = icon_words(&identity.icons);
            if !icon.is_empty() {
                self.set_property(self.atom(c"_NET_WM_ICON"), 6, &icon);
            }
        }

        /// Tells the window manager the smallest size, and that a position was chosen.
        fn set_sizes(&self) {
            let mut hints = self.limits.hints(x11_scale::least);
            // SAFETY: Xlib copies the hints.
            unsafe { (self.c.x.XSetWMNormalHints)(self.c.display, self.id, &mut hints) };
        }

        /// How many pixels the window really has.
        fn real_size(&self) -> Option<(u32, u32)> {
            let (mut root, mut x, mut y) = (0, 0, 0);
            let (mut w, mut h, mut border, mut depth) = (0, 0, 0, 0);
            // SAFETY: Xlib fills the results.
            let known = unsafe {
                (self.c.x.XGetGeometry)(
                    self.c.display,
                    self.id,
                    &mut root,
                    &mut x,
                    &mut y,
                    &mut w,
                    &mut h,
                    &mut border,
                    &mut depth,
                )
            };
            (known != 0).then_some((w, h))
        }

        /// Whether the window wants the keyboard.
        fn set_input_hint(&self, input: bool) {
            // InputHint (1) and StateHint (2, a normal window).
            let mut hints = WmHints {
                flags: 3,
                input: i32::from(input),
                initial_state: 1,
                icon_pixmap: 0,
                icon_window: 0,
                icon_x: 0,
                icon_y: 0,
                icon_mask: 0,
                window_group: 0,
            };
            // SAFETY: Xlib copies the hints.
            unsafe { (self.c.x.XSetWMHints)(self.c.display, self.id, &mut hints) };
        }

        /// Whether the window is maximized, whether it fills the screen and whether it is minimized.
        /// GNOME leaves a minimized window mapped and only says it here.
        fn read_state(&self) -> (bool, bool, bool) {
            let state = self.c.longs(self.id, self.c.state);
            (
                self.c.maximized.iter().all(|atom| state.contains(atom)),
                state.contains(&self.c.fullscreen),
                state.contains(&self.c.minimized),
            )
        }

        /// Brings the window to the front, also a hidden or minimized one.
        fn raise(&self) {
            // SAFETY: plain calls on a live connection and window.
            unsafe {
                (self.c.x.XMapWindow)(self.c.display, self.id);
                (self.c.x.XRaiseWindow)(self.c.display, self.id);
            }
            // Source 2 is a choice of the person. With 1 several desktops only mark the window
            // in the task bar, since the click was in the tray or in a launcher.
            self.client_message(self.c.root, c"_NET_ACTIVE_WINDOW", [2, 0, 0, 0, 0]);
        }

        /// Answers the window manager, which closes programs that do not.
        fn pong(&self, data: [c_long; 5]) {
            let mut event = XEvent {
                client: Client {
                    header: Header {
                        kind: CLIENT_MESSAGE,
                        serial: 0,
                        sent: 1,
                        display: self.c.display,
                        window: self.c.root,
                    },
                    message_type: self.c.protocols,
                    format: 32,
                    data,
                },
            };
            // SAFETY: the event lives for the call.
            unsafe {
                (self.c.x.XSendEvent)(
                    self.c.display,
                    self.c.root,
                    0,
                    (1 << 19) | (1 << 20),
                    &mut event,
                );
                (self.c.x.XFlush)(self.c.display);
            }
        }

        fn withdraw(&self) {
            // SAFETY: as above.
            unsafe {
                (self.c.x.XWithdrawWindow)(self.c.display, self.id, self.c.screen);
                (self.c.x.XFlush)(self.c.display);
            }
        }

        /// Screen position of the client area's top-left corner.
        fn origin(&self) -> Point {
            let (mut x, mut y, mut child) = (0, 0, 0);
            unsafe {
                (self.c.x.XTranslateCoordinates)(
                    self.c.display,
                    self.id,
                    self.c.root,
                    0,
                    0,
                    &mut x,
                    &mut y,
                    &mut child,
                );
            }
            Point::new(x as f32, y as f32)
        }

        /// Window type, stacking and focus hints of an overlay panel.
        fn set_panel_hints(&self, style: &PanelStyle, hint: PanelHint) {
            let atom_list = |names: &[&std::ffi::CStr]| -> Vec<Xid> {
                names.iter().map(|name| self.atom(name)).collect()
            };
            let set_atoms = |property: &std::ffi::CStr, atoms: &[Xid]| unsafe {
                (self.c.x.XChangeProperty)(
                    self.c.display,
                    self.id,
                    self.atom(property),
                    4, // XA_ATOM
                    32,
                    0,
                    atoms.as_ptr().cast(),
                    atoms.len() as i32,
                );
            };
            set_atoms(c"_NET_WM_WINDOW_TYPE", &atom_list(&[hint.window_type()]));
            let mut states = vec![
                c"_NET_WM_STATE_ABOVE",
                c"_NET_WM_STATE_SKIP_TASKBAR",
                c"_NET_WM_STATE_SKIP_PAGER",
            ];
            if style.all_spaces {
                states.push(c"_NET_WM_STATE_STICKY");
            }
            set_atoms(c"_NET_WM_STATE", &atom_list(&states));
            let set_numbers = |property: &std::ffi::CStr, numbers: &[c_long]| unsafe {
                (self.c.x.XChangeProperty)(
                    self.c.display,
                    self.id,
                    self.atom(property),
                    6, // XA_CARDINAL
                    32,
                    0,
                    numbers.as_ptr().cast(),
                    numbers.len() as i32,
                );
            };
            if style.all_spaces {
                // On every desktop.
                set_numbers(c"_NET_WM_DESKTOP", &[0xffff_ffff]);
            }
            // A panel draws its own edge. Without this, compositors put the shadow of a box
            // around what can be a see-through window.
            set_numbers(c"_GTK_FRAME_EXTENTS", &[0; 4]);
            // Without it the panel never takes the keyboard.
            self.set_input_hint(style.focusable);
        }

        /// Gives the window an empty input region (pointer events pass through to the windows
        /// below) or restores the default one, with the Shape extension.
        fn set_click_through(&self, through: bool) {
            let Some(ext) = &self.c.xext else { return };
            const SHAPE_INPUT: i32 = 2;
            const SHAPE_SET: i32 = 0;
            unsafe {
                if through {
                    (ext.combine_rectangles)(
                        self.c.display,
                        self.id,
                        SHAPE_INPUT,
                        0,
                        0,
                        null(),
                        0,
                        SHAPE_SET,
                        0,
                    );
                } else {
                    (ext.combine_mask)(self.c.display, self.id, SHAPE_INPUT, 0, 0, 0, SHAPE_SET);
                }
                (self.c.x.XFlush)(self.c.display);
            }
        }

        fn atom(&self, name: &std::ffi::CStr) -> Xid {
            unsafe { (self.c.x.XInternAtom)(self.c.display, name.as_ptr(), 0) }
        }

        /// Shows or removes the window manager's decorations through `_MOTIF_WM_HINTS`
        /// (honoured by essentially every X11 window manager).
        fn decorate(&self, custom: bool) {
            // flags = MWM_HINTS_DECORATIONS, then functions, decorations, input mode, status.
            let hints: [c_long; 5] = [2, 0, if custom { 0 } else { 1 }, 0, 0];
            let property = self.atom(c"_MOTIF_WM_HINTS");
            unsafe {
                (self.c.x.XChangeProperty)(
                    self.c.display,
                    self.id,
                    property,
                    property,
                    32,
                    0, // PropModeReplace
                    hints.as_ptr().cast(),
                    5,
                );
            }
        }

        /// Leaves the frame to the window manager, or takes it over with its shadow.
        fn frame(&self, custom: bool) {
            self.decorate(custom);
            let mut shadow = self.shadow.borrow_mut();
            if custom && shadow.is_none() {
                *shadow = self.cast_shadow();
            }
        }

        fn client_message(&self, target: Xid, kind: &std::ffi::CStr, data: [c_long; 5]) {
            let mut event = XEvent {
                client: Client {
                    header: Header {
                        kind: CLIENT_MESSAGE,
                        serial: 0,
                        sent: 1,
                        display: self.c.display,
                        window: self.id,
                    },
                    message_type: self.atom(kind),
                    format: 32,
                    data,
                },
            };
            // SubstructureNotify | SubstructureRedirect so the window manager receives it.
            const MASK: c_long = (1 << 19) | (1 << 20);
            unsafe {
                (self.c.x.XSendEvent)(self.c.display, target, 0, MASK, &mut event);
                (self.c.x.XFlush)(self.c.display);
            }
        }

        /// Starts a move (8) or a resize (the number of the [`Edge`]) that follows the pointer.
        fn follow_pointer(&self, (root_x, root_y): (i32, i32), direction: c_long) {
            unsafe {
                (self.c.x.XUngrabPointer)(self.c.display, 0);
            }
            // Button 1, source indication 1 = normal application.
            self.client_message(
                self.c.root,
                c"_NET_WM_MOVERESIZE",
                [root_x as c_long, root_y as c_long, direction, 1, 1],
            );
        }

        /// Says before the window is shown that it is maximized. Asking afterwards comes too late on
        /// desktops that maximize a large window by themselves: it would turn that around.
        fn open_maximized(&self) {
            unsafe {
                (self.c.x.XChangeProperty)(
                    self.c.display,
                    self.id,
                    self.c.state,
                    4, // XA_ATOM
                    32,
                    0,
                    self.c.maximized.as_ptr().cast(),
                    2,
                );
            }
        }

        fn toggle_maximized(&self) {
            let state = self.c.longs(self.id, self.c.state);
            let [vertical, horizontal] = self.c.maximized;
            let action = maximizing([vertical, horizontal].map(|way| state.contains(&way)));
            self.client_message(
                self.c.root,
                c"_NET_WM_STATE",
                [action, vertical as c_long, horizontal as c_long, 1, 0],
            );
        }

        /// Applies pending title, chrome and control requests. Returns `true` when the person
        /// asked to close the window.
        fn apply(&self, updates: crate::platform::WindowUpdates) -> bool {
            if let Some(title) = updates.title {
                self.set_title(&title);
            }
            if let Some(chrome) = updates.chrome {
                self.frame(chrome.is_custom());
            }
            let mut close = false;
            for control in updates.controls {
                match control {
                    WindowControl::Close => close = true,
                    WindowControl::Minimize => unsafe {
                        (self.c.x.XIconifyWindow)(self.c.display, self.id, self.c.screen);
                    },
                    WindowControl::ToggleMaximize => self.toggle_maximized(),
                }
            }
            unsafe { (self.c.x.XFlush)(self.c.display) };
            close
        }

        /// Cuts a panel to the pixels it draws while nothing on the screen mixes windows: its
        /// transparent parts would be a black box over the windows below.
        fn cut_out(&self, pixels: &[u8], width: u32) {
            let Some(ext) = &self.c.xext else { return };
            const SHAPE_BOUNDING: i32 = 0;
            const SHAPE_SET: i32 = 0;
            let mixed = self.c.compositor();
            if mixed && !self.cut.replace(false) {
                return;
            }
            unsafe {
                if mixed {
                    (ext.combine_mask)(self.c.display, self.id, SHAPE_BOUNDING, 0, 0, 0, SHAPE_SET);
                } else {
                    self.cut.set(true);
                    let areas = opaque_areas(pixels, width);
                    (ext.combine_rectangles)(
                        self.c.display,
                        self.id,
                        SHAPE_BOUNDING,
                        0,
                        0,
                        areas.as_ptr().cast(),
                        areas.len() as i32,
                        SHAPE_SET,
                        0,
                    );
                }
            }
        }

        fn present(
            &self,
            host: &mut Host,
            exposed: &mut Vec<Expose>,
            enlarged: Option<&mut sharp::Enlarged>,
        ) -> Result<(), String> {
            let painted = host.dirty;
            let mut rects = if painted {
                host.paint_damage().2
            } else {
                Vec::new()
            };
            // Exposure loses server pixels, never the host backing store.
            let (mut w, mut h, mut pixels) = host.pixels();
            if let Some(enlarged) = enlarged {
                rects = enlarged.take(pixels, &rects);
                (w, h) = enlarged.many;
                pixels = &mut enlarged.pixels;
            }
            // Only a panel has a colormap of its own.
            if self.colormap != 0 && (painted || !exposed.is_empty()) {
                self.cut_out(pixels, w);
            }
            for e in exposed.drain(..) {
                let x = e.x.max(0) as u32;
                let y = e.y.max(0) as u32;
                let right = (e.x.saturating_add(e.width).max(0) as u32).min(w);
                let bottom = (e.y.saturating_add(e.height).max(0) as u32).min(h);
                if x < right
                    && y < bottom
                    && !rects.iter().any(|&(a, b, rw, rh)| {
                        a <= x && b <= y && a + rw >= right && b + rh >= bottom
                    })
                {
                    rects.push((x, y, right - x, bottom - y));
                }
            }
            if rects.is_empty() {
                return Ok(());
            }
            unsafe {
                // ZPixmap, 32-bit scanline padding. Ask Xlib for the native
                // layout before attaching Rust storage to the image.
                let image = (self.c.x.XCreateImage)(
                    self.c.display,
                    self.visual,
                    self.depth,
                    2,
                    0,
                    null_mut(),
                    w,
                    h,
                    32,
                    0,
                );
                if image.is_null() {
                    return Err("X11 could not allocate an image".into());
                }
                if (*image).bpp != 32
                    || (*image).stride != (w * 4) as i32
                    || ((*image).red, (*image).green, (*image).blue) != (0xff0000, 0xff00, 0xff)
                {
                    (self.c.x.XDestroyImage)(image);
                    return Err("This X11 display does not show 24-bit color.".into());
                }
                (*image).order = 0; // BGRA bytes encode 0xAARRGGBB least significant byte first.
                (*image).data = pixels.as_mut_ptr().cast();
                // Only the changed rectangles cross to the server.
                for (x, y, rw, rh) in rects {
                    (self.c.x.XPutImage)(
                        self.c.display,
                        self.id,
                        self.gc,
                        image,
                        x as i32,
                        y as i32,
                        x as i32,
                        y as i32,
                        rw,
                        rh,
                    );
                }
                (*image).data = null_mut();
                (self.c.x.XDestroyImage)(image);
                (self.c.x.XFlush)(self.c.display);
            }
            Ok(())
        }

        fn cursor(&self, icon: CursorIcon) {
            self.cursor_shape(match icon {
                CursorIcon::Default => 68, // XC_left_ptr
                CursorIcon::Text => 152,
                CursorIcon::Pointer => 60,
                CursorIcon::ResizeEW => 108,
                CursorIcon::ResizeNS => 116,
                CursorIcon::Grab => 58,
                CursorIcon::Grabbing => 52,
                CursorIcon::NotAllowed => 88,
                CursorIcon::Crosshair => 34,
            });
        }

        /// Shows a shape of the cursor font, drawn by the person's cursor theme.
        fn cursor_shape(&self, shape: u32) {
            unsafe {
                let cursor = (self.c.x.XCreateFontCursor)(self.c.display, shape);
                if cursor != 0 {
                    (self.c.x.XDefineCursor)(self.c.display, self.id, cursor);
                    (self.c.x.XFreeCursor)(self.c.display, cursor);
                }
            }
        }

        /// What the layout makes of a key event.
        fn press(&self, mut input: Input) -> Press {
            let mut bytes = [0u8; 64];
            let mut symbol = 0;
            let n = unsafe {
                (self.c.x.XLookupString)(
                    &mut input,
                    bytes.as_mut_ptr().cast(),
                    bytes.len() as i32,
                    &mut symbol,
                    null_mut(),
                )
            };
            // Core XLookupString can return Latin-1 or no bytes for a Unicode keysym.
            let text = usize::try_from(n)
                .ok()
                .and_then(|n| std::str::from_utf8(bytes.get(..n)?).ok())
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .or_else(|| self.character(symbol as u32).map(String::from));
            Press {
                symbol: symbol as u32,
                code: input.detail,
                state: input.state,
                release: input.header.kind == KEY_RELEASE,
                time: input.time as u32,
                text,
            }
        }

        fn character(&self, symbol: u32) -> Option<char> {
            self.c.symbols.as_ref()?.character(symbol)
        }

        fn key(&self, host: &mut Host, press: &Press) {
            let modifiers = translate_modifiers(press.state);
            let unicode = |symbol| self.character(symbol);
            let key = x11_key(press.symbol, press.code, modifiers, unicode);
            let keypad = is_keypad_keysym(press.symbol);
            if press.release {
                host.dispatch(Event::KeyUp { key, modifiers });
            } else if !host.dispatch(Event::KeyDown {
                key,
                modifiers,
                keypad,
            }) {
                let mut scalar = [0; 4];
                let text = match (&press.text, key) {
                    (Some(text), _) => text,
                    (None, Key::Character(c)) => &*c.encode_utf8(&mut scalar),
                    _ => return,
                };
                if let Some(text) = committed_text(modifiers, text) {
                    host.dispatch(Event::TextInput(text));
                }
            }
        }

        fn perform(&self, host: &mut Host, acts: Vec<Act>) {
            for act in acts {
                match act {
                    Act::Event(event) => {
                        host.dispatch(event);
                    }
                    Act::Key(press) => self.key(host, &press),
                }
            }
        }
    }

    const KEY_PRESS: i32 = 2;
    const KEY_RELEASE: i32 = 3;
    const BUTTON_PRESS: i32 = 4;
    const BUTTON_RELEASE: i32 = 5;
    const MOTION: i32 = 6;
    const FOCUS_IN: i32 = 9;
    const FOCUS_OUT: i32 = 10;
    const EXPOSE: i32 = 12;
    const DESTROY: i32 = 17;
    const UNMAP: i32 = 18;
    const MAP: i32 = 19;
    const CONFIGURE: i32 = 22;
    const LEAVE_NOTIFY: i32 = 8;
    const PROPERTY_NOTIFY: i32 = 28;
    const SELECTION_NOTIFY: i32 = 31;
    const CLIENT_MESSAGE: i32 = 33;
    /// The window of this program that had the keyboard last, 0 when it is gone.
    static TYPED_IN: AtomicU64 = AtomicU64::new(0);

    /// What a dialog of the desktop is told about the window it belongs to, so that it stays in
    /// front of it (`parent_window` of the portals). Empty without a window.
    pub(in crate::platform) fn parent_window() -> String {
        match TYPED_IN.load(Relaxed) {
            0 => String::new(),
            id => format!("x11:{id:x}"),
        }
    }

    /// How long after a change of the size or the scale the other one belongs to it.
    const FRESH: Duration = Duration::from_secs(2);

    /// The size a window had before the changes that came just now.
    #[derive(Default)]
    struct Settled(Option<((u32, u32), Instant)>);

    impl Settled {
        /// It was `old` large and has another size since `now`.
        fn changed(&mut self, old: (u32, u32), now: Instant) {
            if self.0.is_none_or(|(_, at)| now - at > FRESH) {
                self.0 = Some((old, now));
            }
        }

        /// The size to scale at `now`, when it is `current` large. Plasma resizes a panel for a
        /// new scale before it tells the scale, sometimes back again to the smallest size of the
        /// old scale, and sometimes not at all.
        fn take(&mut self, current: (u32, u32), now: Instant) -> (u32, u32) {
            match self.0.take() {
                Some((size, at)) if now - at <= FRESH => size,
                _ => current,
            }
        }
    }

    /// Whether a focus event only says that the pointer stands on the window while the focus moves
    /// between others (`NotifyPointer`). A panel that never had the focus gets a pair of them when
    /// its menu closes, and would count as left from then on.
    fn passes_by(event: &XEvent) -> bool {
        const POINTER: i32 = 5;
        // SAFETY: the kind says which event it is.
        unsafe { matches!(event.kind, FOCUS_IN | FOCUS_OUT) && event.focus.detail == POINTER }
    }

    /// Tells the widgets whether typing goes to their window. A window that leaves the screen under
    /// the pointer hears that it has the focus because the pointer is there, just before it leaves
    /// or just after. So leaving counts as losing the focus, and none comes until it is back.
    ///
    /// A click on a window behind another brings it the focus. Other systems say that before the
    /// click. Desktops with X11 do so because of the click, most often between press and release,
    /// and the click was lost. So the press ([`BUTTON_PRESS`]) counts as getting the focus.
    ///
    /// A panel that takes no focus is never given one. It takes clicks from the start, and again
    /// when it is back on the screen.
    fn follow_focus(host: &mut Host, keyboard: &mut Keyboard, kind: i32) {
        let back = kind == MAP && keyboard.off_screen;
        match kind {
            UNMAP => keyboard.off_screen = true,
            MAP => keyboard.off_screen = false,
            _ => {}
        }
        match kind {
            FOCUS_IN if !keyboard.off_screen && !keyboard.focused => {
                keyboard.focused = true;
                host.dispatch(Event::FocusGained);
            }
            MAP if back && keyboard.never => _ = host.dispatch(Event::FocusGained),
            BUTTON_PRESS if !keyboard.never => {
                // A new host starts unblurred. Its first FocusIn can still arrive
                // between down and up and would cancel the pending click.
                keyboard.focused = true;
                if host.input.blurred {
                    host.dispatch(Event::FocusGained);
                }
            }
            FOCUS_OUT | UNMAP => {
                keyboard.focused = false;
                if !host.input.blurred {
                    host.dispatch(Event::FocusLost);
                }
            }
            _ => {}
        }
    }

    /// What decides whether typing goes to a window.
    #[derive(Default)]
    struct Keyboard {
        /// Taken off the screen, as most desktops do with a minimized or hidden window.
        off_screen: bool,
        /// A press or the desktop has already told the widgets they have focus.
        focused: bool,
        /// A panel that takes no focus.
        never: bool,
    }

    /// X server timestamp (milliseconds) widened to 64 bits.
    #[allow(clippy::unnecessary_cast)]
    fn server_ms(time: c_ulong) -> u64 {
        time as u64
    }

    /// What an unhandled left press on a custom title bar asks for.
    enum TitleBar {
        /// The window moves once the pointer does.
        Press,
        /// A double click.
        ToggleMaximize,
    }

    fn position(input: &Input) -> Point {
        x11_scale::point(input.x as f32, input.y as f32)
    }

    /// Dispatches a button event.
    fn button(
        host: &mut Host,
        input: Input,
        last: &mut Option<(u32, Point, MouseButton, u8)>,
    ) -> Option<TitleBar> {
        let pos = position(&input);
        let modifiers = translate_modifiers(input.state);
        host.set_pointer(server_ms(input.time), PointerKind::Mouse);
        let pressed = input.header.kind == BUTTON_PRESS;
        let button = match input.detail {
            1 => MouseButton::Left,
            2 => MouseButton::Middle,
            3 => MouseButton::Right,
            4..=7 if pressed => {
                let (delta_x, delta_y) = match input.detail {
                    4 => (0., -WHEEL_STEP),
                    5 => (0., WHEEL_STEP),
                    6 => (-WHEEL_STEP, 0.),
                    _ => (WHEEL_STEP, 0.),
                };
                host.dispatch(Event::Scroll {
                    pos,
                    modifiers,
                    delta_x,
                    delta_y,
                });
                return None;
            }
            // The side buttons of a mouse.
            8 | 9 if !pressed => {
                let forward = input.detail == 9;
                host.dispatch(Event::Navigate { pos, forward });
                return None;
            }
            _ => return None,
        };
        if pressed {
            let count = detect_multiclick(last, input.time as u32, pos, button);
            let mut handled = host.dispatch(Event::PointerDown {
                pos,
                button,
                modifiers,
            });
            if count > 1 {
                handled |= host.dispatch(Event::MultiClick {
                    pos,
                    button,
                    modifiers,
                    count,
                });
            }
            if button == MouseButton::Right {
                host.dispatch(Event::ContextMenu { pos });
            }
            if !handled && button == MouseButton::Left && host.is_title_bar(pos) {
                match count {
                    1 => return Some(TitleBar::Press),
                    2 => return Some(TitleBar::ToggleMaximize),
                    _ => {}
                }
            }
        } else {
            host.dispatch(Event::PointerUp {
                pos,
                button,
                modifiers,
            });
        }
        None
    }

    /// Since when the desktop shows an old picture of the window. GNOME does so while it moves one
    /// and ends it when the size has changed. Ubuntu's tiling also begins when the size stays the
    /// same, as for a window that opens as large as the half of the screen it had before. Then the
    /// end never comes, and the window looks dead.
    #[derive(Default)]
    struct Frozen(Option<Instant>);

    impl Frozen {
        /// GNOME moves a window for a quarter of a second.
        const LONG: Duration = Duration::from_millis(600);

        fn told(&mut self, held: bool, now: Instant) {
            self.0 = held.then_some(now);
        }

        /// How long to wait before the window counts as forgotten.
        fn left(&self, now: Instant) -> Option<Duration> {
            Some(Self::LONG.saturating_sub(now.saturating_duration_since(self.0?)))
        }

        /// Whether the desktop forgot the window. Says so once.
        fn forgotten(&mut self, now: Instant) -> bool {
            self.left(now).is_some_and(|left| left.is_zero()) && self.0.take().is_some()
        }
    }

    /// One open window: its native half, its host and its per-window input state.
    struct Slot {
        id: WindowId,
        window: Window,
        host: Host,
        a11y: Option<crate::platform::atspi::AtspiAdapter>,
        /// The adapter while it is still connecting on its own thread.
        a11y_pending: Option<Receiver<crate::platform::atspi::AtspiAdapter>>,
        /// What `atspi::told` was when the adapter was last asked for.
        a11y_told: u32,
        last: Option<(u32, Point, MouseButton, u8)>,
        cursor: CursorIcon,
        closing: bool,
        exposed: Vec<Expose>,
        grasp: Grasp,
        /// The server has not asked for a picture since the window appeared.
        awaited: bool,
        /// Where the window stands on the screen, until it moves.
        origin: Option<Point>,
        /// How many pixels it has.
        pixels: (u32, u32),
        /// How it is drawn on a monitor that shows it smaller, see [`sharp`].
        fit: Option<sharp::Fit>,
        enlarged: Option<sharp::Enlarged>,
        /// How many pixels it had before its size changed just now.
        settled: Settled,
        /// The size the window manager last told without giving it.
        told: Option<(u32, u32)>,
        /// When the scale of the desktop last changed.
        rescaled: Option<Instant>,
        resizable: bool,
        maximized: bool,
        fullscreen: bool,
        minimized: bool,
        /// The edge under the pointer. Its cursor replaces the one of the content.
        edge: Option<Edge>,
        /// Where on the screen the title bar was pressed. Moving starts from there.
        grip: Option<(i32, i32)>,
        /// The finger that moves or resizes the window.
        held: Option<fingers::Held>,
        drag: drop::Drag,
        /// See [`X11WindowExecutor::set_close_guard`].
        guarded: bool,
        /// See [`X11WindowExecutor::set_hide_on_close`].
        hide_on_close: bool,
        /// Hidden instead of closed: whether it was maximized and where it stood.
        hidden: Option<(bool, Point)>,
        /// Whether typing goes to it.
        keyboard: Keyboard,
        frozen: Frozen,
    }

    impl Slot {
        /// The edge to resize by at `pos`. The window manager's frame has its own.
        fn edge_at(&self, pos: Point) -> Option<Edge> {
            let frameless =
                self.host.chrome().is_custom() || matches!(self.host.kind(), WindowKind::Panel(_));
            (frameless && self.resizable && !self.maximized && !self.fullscreen)
                .then(|| Edge::at(pos, self.host.size()))
                .flatten()
        }

        /// The person asked to close the window.
        fn close_asked(&mut self) {
            if self.hide_on_close {
                if self.hidden.is_none() {
                    self.hidden = Some((self.maximized, self.window.origin()));
                    self.window.withdraw();
                }
            } else if self.guarded {
                self.host
                    .dispatch(Event::MenuAction(CLOSE_REQUESTED.into()));
            } else {
                self.closing = true;
            }
        }

        /// The window is on the screen and wants its picture.
        fn seen(&mut self, part: Expose) {
            if std::mem::take(&mut self.awaited) {
                let c = &self.window.c;
                // SAFETY: a plain call on a live connection and window.
                unsafe { (c.x.XSetWindowBackground)(c.display, self.window.id, 0) };
            }
            self.exposed.push(part);
        }

        /// A hidden window is drawn too when somebody watches it from elsewhere.
        fn wants_frame(&self) -> bool {
            (self.keyboard.off_screen || !self.awaited) && self.host.wants_frame()
        }

        /// Brings the window to the front, also a hidden one.
        fn show(&mut self) {
            let back = self.hidden.take();
            if let (Some((true, _)), c) = (back, &self.window.c) {
                // The window manager forgot the state of a window that left the screen.
                self.window.set_property(c.state, 4, &c.maximized);
            }
            self.window.raise();
            if let (Some((false, at)), c) = (back, &self.window.c) {
                if self.host.chrome().is_custom() {
                    // SAFETY: plain call on a live connection and window.
                    unsafe {
                        (c.x.XMoveWindow)(c.display, self.window.id, at.x as i32, at.y as i32);
                    }
                }
            }
            // SAFETY: as above.
            unsafe { (self.window.c.x.XFlush)(self.window.c.display) };
        }

        /// GNOME announces the size for a new scale to a window without its frame and does not
        /// give it. Asking for that size changes nothing, since it takes it for done, so ask for
        /// another one before.
        fn take_told_size(&mut self) {
            // The announcement can come before the news of the scale and wait here for it.
            if self.rescaled.is_none_or(|at| at.elapsed() > FRESH) {
                return;
            }
            let Some(told) = self.told.take() else { return };
            if self.window.real_size().is_none_or(|real| real == told) {
                return;
            }
            self.rescaled = None;
            let c = &self.window.c;
            for more in [1, 0] {
                // SAFETY: a plain call on a live connection and window.
                unsafe {
                    (c.x.XResizeWindow)(c.display, self.window.id, told.0 + more, told.1 + more);
                }
            }
        }

        /// Asks for a size one pixel lower and back when the desktop forgot the window, see
        /// [`Frozen`].
        fn thaw(&mut self) {
            if !self.frozen.forgotten(Instant::now()) {
                return;
            }
            let Some((width, height)) = self.window.real_size() else {
                return;
            };
            let c = &self.window.c;
            for less in [1, 0] {
                // SAFETY: a plain call on a live connection and window.
                unsafe {
                    (c.x.XResizeWindow)(c.display, self.window.id, width, (height - less).max(1));
                }
            }
        }

        /// Draws with the pixels of the monitor below the window, or with those of X11.
        fn suit(&mut self, screens: &[sharp::Screen]) -> Result<(), String> {
            if screens.is_empty() && self.fit.is_none() {
                return Ok(());
            }
            let window = &self.window;
            let at = *self.origin.get_or_insert_with(|| window.origin());
            let fit = sharp::fit(screens, (at.x as i32, at.y as i32), self.pixels);
            if fit == self.fit {
                return Ok(());
            }
            self.enlarged = None;
            let before = self.fit.map_or(1., |f| f.shrink);
            self.fit = fit;
            let (w, h) = fit.map_or(self.pixels, |f| f.size);
            let shrink = fit.map_or(1., |f| f.shrink);
            if shrink != before {
                self.host.set_scale(x11_scale::scale() / shrink)?;
            }
            self.host.resize(w, h)?;
            self.host.invalidate();
            Ok(())
        }

        /// Brings what changed to the window.
        fn present(&mut self) -> Result<(), String> {
            if self.fit.is_none() {
                return self.window.present(&mut self.host, &mut self.exposed, None);
            }
            let few = self.host.size_in_pixels();
            let many = self.pixels;
            if !self.enlarged.as_ref().is_some_and(|e| e.fits(few, many)) {
                self.enlarged = Some(sharp::Enlarged::new(few, many));
                self.host.invalidate();
            }
            let enlarged = self.enlarged.as_mut();
            self.window
                .present(&mut self.host, &mut self.exposed, enlarged)
        }

        /// The person changed the scale of the desktop.
        fn rescale(&mut self, scale: f32) -> Result<(), String> {
            if let Some(fit) = self.fit.take() {
                // As X11 has it, until the monitors are known again.
                self.enlarged = None;
                self.host.set_scale(self.host.scale() * fit.shrink)?;
                self.host.resize(self.pixels.0, self.pixels.1)?;
            }
            self.window.set_sizes();
            self.rescaled = Some(Instant::now());
            // A Wayland desktop has resized its windows by now, and any desktop decides how
            // large a maximized one is. Doing it here too would scale them twice. What it did with
            // a panel differs too much to build on.
            let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
            let (w, h) = self.settled.take(self.pixels, Instant::now());
            if self.maximized || self.fullscreen || (wayland && !self.host.is_panel()) {
                return self.host.set_scale_in_place(scale);
            }
            self.host.resize(w, h)?;
            self.host.set_scale(scale)?;
            let c = &self.window.c;
            let id = self.window.id;
            let (width, height) = self.host.size_in_pixels();
            if self.host.is_panel() {
                // SAFETY: plain call on a live connection and window.
                unsafe { (c.x.XResizeWindow)(c.display, id, width, height) };
            } else {
                // Unlike at startup, the old origin may put the enlarged window off screen.
                let (left, top, w, h) = c.desktop();
                let (width, height) = (width.min(w), height.min(h));
                let at = self.window.origin();
                let x = (at.x as i32).clamp(left, left + (w - width) as i32);
                let y = (at.y as i32).clamp(top, top + (h - height) as i32);
                self.host.resize(width, height)?;
                // SAFETY: plain call on a live connection and window.
                unsafe { (c.x.XMoveResizeWindow)(c.display, id, x, y, width, height) };
            }
            Ok(())
        }

        /// Where typing goes, with the caret on the screen.
        fn target(&mut self) -> Target {
            match self.host.caret() {
                None => Target::Nowhere,
                Some((_, true)) => Target::Secret,
                Some((caret, false)) => {
                    let window = &self.window;
                    let origin = *self.origin.get_or_insert_with(|| window.origin());
                    let whole = self.fit.map_or(1., |f| f.shrink);
                    Target::Field([
                        (origin.x + caret.x * whole) as i32,
                        (origin.y + caret.y * whole) as i32,
                        (caret.width * whole).max(1.) as i32,
                        (caret.height * whole).max(1.) as i32,
                    ])
                }
            }
        }

        /// Takes over the accessibility adapter once its connection is up.
        fn adopt_accessibility(&mut self, wake: &Arc<WakePipe>) {
            use crate::platform::atspi::{AtspiAdapter, told};
            // The person started a screen reader after the program.
            if self.a11y.is_none() && self.a11y_pending.is_none() && self.a11y_told != told() {
                self.a11y_told = told();
                let ready = Arc::clone(wake);
                let title = self.host.a11y_title();
                self.a11y_pending = Some(AtspiAdapter::connect_in_background(&title, move || {
                    ready.poke();
                }));
            }
            let Some(pending) = self.a11y_pending.as_ref() else {
                return;
            };
            match pending.try_recv() {
                Ok(mut adapter) => {
                    adapter.set_title(&self.host.a11y_title());
                    adapter.set_window_origin(self.window.origin());
                    self.a11y = Some(adapter);
                    self.a11y_pending = None;
                    // Publishes the tree on this pass.
                    self.host.dirty = true;
                }
                Err(TryRecvError::Disconnected) => self.a11y_pending = None,
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    fn apart(a: (i32, i32), b: (i32, i32)) -> i32 {
        (a.0 - b.0).abs().max((a.1 - b.1).abs())
    }

    /// What to ask for when the person presses maximize on a window that is maximized in these
    /// directions: `_NET_WM_STATE_ADD` for both, or `_NET_WM_STATE_REMOVE` when it is in both.
    fn maximizing(is: [bool; 2]) -> c_long {
        c_long::from(is != [true; 2])
    }

    /// Where a window pressed at `press` is held while the pointer is at `now`, and how far it must
    /// go first to have that place under the pointer. `near` is for Mutter: it only moves a window
    /// when the pointer is within 64 pixels of the place, and the pointer goes on while the request
    /// is on its way. After a quick pull the window therefore catches up by itself and follows from
    /// `now` on. Others take any place, and Plasma would forget the size a snapped window had.
    fn hold(
        press: (i32, i32),
        now: (i32, i32),
        near: impl FnOnce() -> bool,
    ) -> ((i32, i32), Option<(i32, i32)>) {
        if apart(press, now) <= 24 || !near() {
            return (press, None);
        }
        (now, Some((now.0 - press.0, now.1 - press.1)))
    }

    impl Slot {
        /// A finger on the window: it holds the window by its frame, or is for the widgets.
        fn touch(&mut self, finger: fingers::Finger) {
            if let Some(held) = self.held.filter(|held| held.id == finger.id) {
                return self.pull(held, finger);
            }
            let pos = x11_scale::point(finger.at.0, finger.at.1);
            self.host
                .set_pointer(server_ms(finger.time), PointerKind::Touch);
            if finger.phase == TouchPhase::Started {
                follow_focus(&mut self.host, &mut self.keyboard, BUTTON_PRESS);
            }
            if finger.phase == TouchPhase::Started && self.held.is_none() {
                let edge = self.edge_at(pos);
                if edge.is_some() || self.host.is_window_at(pos) {
                    let Point { x, y } = self.window.origin();
                    self.held = Some(fingers::Held {
                        id: finger.id,
                        from: finger.root,
                        origin: (x as i32, y as i32),
                        size: (self.pixels.0 as i32, self.pixels.1 as i32),
                        edge,
                        moved: false,
                    });
                    let button = MouseButton::Left;
                    let count = detect_multiclick(&mut self.last, finger.time as u32, pos, button);
                    if edge.is_none() && count == 2 {
                        self.window.toggle_maximized();
                    }
                    return;
                }
            }
            self.host.dispatch(Event::Touch {
                id: finger.id.into(),
                phase: finger.phase,
                pos,
            });
        }

        /// Lets the window follow the finger that holds it.
        fn pull(&mut self, mut held: fingers::Held, finger: fingers::Finger) {
            let far = x11_scale::pixels(crate::input::finger_slop(false));
            held.moved |= apart(held.from, finger.root) > far;
            self.held = (finger.phase != TouchPhase::Ended).then_some(held);
            // The window manager gives a maximized one its place.
            if !held.moved || self.maximized || self.fullscreen {
                return;
            }
            let min = self.window.limits.min.unwrap_or_default();
            let pixels = |points: f32| x11_scale::pixels(points).max(1);
            let min = (pixels(min.width), pixels(min.height));
            let ((x, y), (width, height)) = held.place(finger.root, min);
            let (c, id) = (&self.window.c, self.window.id);
            // SAFETY: plain calls on a live connection.
            unsafe {
                if held.edge.is_some() {
                    (c.x.XMoveResizeWindow)(c.display, id, x, y, width as u32, height as u32);
                } else {
                    (c.x.XMoveWindow)(c.display, id, x, y);
                }
            }
        }

        /// Handles what concerns the window rather than its content: its edges, its title bar in
        /// motion, closing and things dragged onto it. Returns whether the event ends here.
        fn frame_event(&mut self, event: &XEvent) -> bool {
            // SAFETY: each member is read only for the kind of event that has it.
            unsafe {
                match event.kind {
                    MOTION => {
                        let input = event.input;
                        // Button 1 is down.
                        let held = input.state & (1 << 8) != 0;
                        if !held {
                            self.grip = None;
                        }
                        if let Some((x, y)) = self.grip {
                            let now = (input.root_x, input.root_y);
                            if apart((x, y), now) > x11_scale::pixels(3.) {
                                self.grip = None;
                                let mutter = || self.window.c.is_mutter();
                                let (at, behind) = hold((x, y), now, mutter);
                                // The window manager gives a maximized one its place.
                                if let Some((dx, dy)) = behind.filter(|_| !self.maximized) {
                                    let c = &self.window.c;
                                    (c.x.XMoveWindow)(
                                        c.display,
                                        self.window.id,
                                        now.0 - input.x + dx,
                                        now.1 - input.y + dy,
                                    );
                                }
                                self.window.follow_pointer(at, 8);
                            }
                            return true;
                        }
                        // A drag that began inside goes on over the edge.
                        let any = input.state & 0x1f00 != 0;
                        let edge = (!any).then(|| self.edge_at(position(&input))).flatten();
                        if edge != self.edge {
                            self.edge = edge;
                            match edge {
                                Some(edge) => {
                                    self.host.dispatch(Event::PointerMove(OUTSIDE));
                                    self.window.cursor_shape(edge.cursor());
                                }
                                None => self.window.cursor(self.cursor),
                            }
                        }
                        edge.is_some()
                    }
                    BUTTON_PRESS if event.input.detail == 1 => {
                        let input = event.input;
                        let Some(edge) = self.edge_at(position(&input)) else {
                            return false;
                        };
                        self.window
                            .follow_pointer((input.root_x, input.root_y), edge as c_long);
                        true
                    }
                    BUTTON_RELEASE => {
                        self.grip = None;
                        false
                    }
                    LEAVE_NOTIFY => {
                        // A button held down keeps the pointer with this window.
                        if event.crossing.state & 0x1f00 == 0 {
                            self.edge = None;
                            self.window.cursor(self.cursor);
                            self.host.dispatch(Event::PointerMove(OUTSIDE));
                        }
                        true
                    }
                    PROPERTY_NOTIFY => {
                        if event.property.atom == self.window.c.state {
                            (self.maximized, self.fullscreen, self.minimized) =
                                self.window.read_state();
                            // The button that maximizes shows the way back then.
                            let told = self.host.handle();
                            if let Some(handle) =
                                told.filter(|h| h.is_maximized() != self.maximized)
                            {
                                handle.set_maximized(self.maximized);
                                self.host.invalidate();
                            }
                        } else if event.property.atom == self.window.c.shown {
                            let c = &self.window.c;
                            let held = c.longs(self.window.id, c.shown) == [0];
                            self.frozen.told(held, Instant::now());
                        } else {
                            let host = &mut self.host;
                            self.drag.part(&self.window, event.property.atom, |event| {
                                host.dispatch(event)
                            });
                        }
                        true
                    }
                    SELECTION_NOTIFY => {
                        let host = &mut self.host;
                        self.drag
                            .answer(&self.window, &event.selection, |event| host.dispatch(event))
                    }
                    CLIENT_MESSAGE => {
                        let message = event.client;
                        let c = &self.window.c;
                        if message.message_type != c.protocols || message.format != 32 {
                            let host = &mut self.host;
                            return self
                                .drag
                                .message(&self.window, &message, |event| host.dispatch(event));
                        }
                        let what = message.data[0] as Xid;
                        if what == c.delete {
                            self.close_asked();
                        } else if what == c.ping {
                            // The window manager asks whether the program still answers.
                            self.window.pong(message.data);
                        }
                        true
                    }
                    _ => false,
                }
            }
        }
    }

    type Deferred = Box<dyn FnOnce(&mut X11WindowExecutor) + Send>;

    static DEFERRED: std::sync::Mutex<Vec<Deferred>> = std::sync::Mutex::new(Vec::new());
    /// The running loop's wake pipe. Holding it here keeps its descriptor from being closed
    /// and reused while another thread writes to it.
    static WAKE: std::sync::Mutex<Option<Arc<WakePipe>>> = std::sync::Mutex::new(None);

    /// Owns every window of an X11 event loop and runs commands against them. Obtain one
    /// inside the loop through [`X11WindowExecutor::defer`].
    pub struct X11WindowExecutor {
        conn: Rc<Conn>,
        slots: Vec<Slot>,
        /// The monitors, if one shows windows smaller than X11 has them.
        screens: Vec<sharp::Screen>,
        wake: Arc<WakePipe>,
        typing: Typing,
        /// The X window that typing goes to.
        typist: Xid,
    }

    impl X11WindowExecutor {
        fn connect() -> Result<Self, String> {
            let conn = Conn::open()?;
            let wake = Arc::new(WakePipe::new()?);
            if let Ok(mut published) = WAKE.lock() {
                *published = Some(Arc::clone(&wake));
            }
            let poke = Arc::clone(&wake);
            let mut typing = Typing::new(Arc::new(move || poke.poke()));
            typing.connect(0);
            let poke = Arc::clone(&wake);
            crate::platform::atspi::watch(move || poke.poke());
            Ok(Self {
                screens: sharp::screens(&conn),
                conn,
                slots: Vec::new(),
                wake,
                typing,
                typist: 0,
            })
        }

        /// Schedules `callback` on the event-loop thread after the current event batch. Call
        /// from any thread while the loop runs.
        pub fn defer<F: FnOnce(&mut Self) + Send + 'static>(callback: F) {
            if let Ok(mut queue) = DEFERRED.lock() {
                queue.push(Box::new(callback));
            }
            if let Ok(wake) = WAKE.lock() {
                if let Some(pipe) = wake.as_ref() {
                    pipe.poke();
                }
            }
        }

        /// IDs of the open windows, in opening order.
        pub fn ids(&self) -> Vec<WindowId> {
            let open = self.slots.iter().filter(|s| !s.closing);
            open.map(|s| s.id).collect()
        }

        /// Opens a window showing `content`.
        pub fn open_content(
            &mut self,
            settings: WindowSettings,
            content: WindowContent,
        ) -> Result<WindowId, WindowError> {
            if settings.width == 0
                || settings.height == 0
                || settings.width > u16::MAX.into()
                || settings.height > u16::MAX.into()
            {
                return Err(WindowError::CreationFailed(
                    "Invalid X11 window dimensions".into(),
                ));
            }
            let id = settings.id.unwrap_or_else(WindowId::next);
            let resizable = settings.resizable;
            let never = matches!(&settings.kind, WindowKind::Panel(style) if !style.focusable);
            let shown = self.conn.fit(
                (settings.width as f32, settings.height as f32),
                matches!(settings.kind, WindowKind::Panel(_)),
            );
            let window =
                Window::open(&self.conn, &settings).map_err(WindowError::CreationFailed)?;
            let mut host =
                Host::with_content(settings, content).map_err(WindowError::CreationFailed)?;
            // A screen can be too small for the size asked for, and then no later event says so.
            host.set_scale(x11_scale::scale())
                .and_then(|()| host.resize(shown.0, shown.1))
                .map_err(WindowError::CreationFailed)?;
            host.update_motion(self.conn.reduced_motion());
            if let Some(handle) = host.handle() {
                let wake = Arc::clone(&self.wake);
                handle.bind_native(Arc::new(move || wake.poke()));
            }
            let ready = Arc::clone(&self.wake);
            let a11y_told = crate::platform::atspi::told();
            let a11y_pending = crate::platform::atspi::AtspiAdapter::connect_in_background(
                &host.a11y_title(),
                move || ready.poke(),
            );
            self.slots.push(Slot {
                id,
                window,
                a11y: None,
                a11y_pending: Some(a11y_pending),
                a11y_told,
                host,
                last: None,
                cursor: CursorIcon::Default,
                closing: false,
                exposed: Vec::new(),
                awaited: true,
                grasp: Grasp::default(),
                origin: None,
                pixels: shown,
                fit: None,
                enlarged: None,
                resizable,
                settled: Settled::default(),
                told: None,
                rescaled: None,
                maximized: false,
                fullscreen: false,
                minimized: false,
                frozen: Frozen::default(),
                edge: None,
                grip: None,
                held: None,
                drag: drop::Drag::default(),
                guarded: false,
                hide_on_close: false,
                hidden: None,
                keyboard: Keyboard {
                    never,
                    ..Keyboard::default()
                },
            });
            Ok(id)
        }

        /// Asks before a user close ends this window: it receives [`Event::MenuAction`] with
        /// [`CLOSE_REQUESTED`] and decides itself. Hide-on-close takes precedence. Explicit
        /// [`WindowAction::Close`] still closes.
        pub fn set_close_guard(&mut self, id: WindowId, enabled: bool) -> Result<(), WindowError> {
            self.slot(id)?.guarded = enabled;
            Ok(())
        }

        /// Keeps a window alive when the person closes it: it leaves the screen and the task bar
        /// and still receives wakes. [`WindowAction::Focus`] brings it back, and so does turning
        /// this off. An explicit [`WindowAction::Close`] still closes.
        pub fn set_hide_on_close(
            &mut self,
            id: WindowId,
            enabled: bool,
        ) -> Result<(), WindowError> {
            let slot = self.slot(id)?;
            slot.hide_on_close = enabled;
            if !enabled && slot.hidden.is_some() {
                slot.show();
            }
            Ok(())
        }

        fn slot(&mut self, id: WindowId) -> Result<&mut Slot, WindowError> {
            self.slots
                .iter_mut()
                .find(|s| s.id == id && !s.closing)
                .ok_or(WindowError::UnknownWindow(id.0))
        }

        fn run_deferred(&mut self) {
            let callbacks = match DEFERRED.lock() {
                Ok(mut queue) => std::mem::take(&mut *queue),
                Err(_) => return,
            };
            for callback in callbacks {
                callback(self);
            }
        }

        /// Handles what the input method said. Returns whether it changed anything.
        fn hear(&mut self) -> bool {
            let mut acts = Vec::new();
            self.typing.pump(&mut acts);
            let heard = !acts.is_empty();
            self.perform(acts);
            heard
        }

        /// Tells the input method where the caret is.
        fn aim(&mut self) {
            let typist = self.typist;
            let slot = self.slots.iter_mut().find(|s| s.window.id == typist);
            let target = slot.map_or(Target::Nowhere, Slot::target);
            let mut acts = Vec::new();
            self.typing.aim(target, &mut acts);
            self.perform(acts);
        }

        fn perform(&mut self, acts: Vec<Act>) {
            let typist = self.typist;
            if let Some(slot) = self.slots.iter_mut().find(|s| s.window.id == typist) {
                slot.window.perform(&mut slot.host, acts);
            }
        }

        /// A press can arrive before the desktop transfers focus. The composition
        /// still belongs to the window that received the keys.
        fn settle_typing(&mut self) {
            let mut acts = Vec::new();
            self.typing.leave(&mut acts);
            self.perform(acts);
        }

        /// Hands what a finger did to its window.
        fn touch(&mut self, finger: fingers::Finger) {
            let Some(index) = self.slots.iter().position(|s| s.window.id == finger.window) else {
                return;
            };
            if finger.phase == TouchPhase::Started {
                self.settle_typing();
            }
            self.slots[index].touch(finger);
        }

        /// Routes one X event to the window it belongs to.
        fn route(&mut self, event: &XEvent) -> Result<(), String> {
            // Every event type shares the header prefix.
            let target = unsafe { event.header.window };
            // XSettings belongs to the display, so update all windows before routing by ID.
            let settings_changed = unsafe {
                match event.kind {
                    CLIENT_MESSAGE => {
                        event.client.message_type == self.conn.manager_atom
                            && event.client.format == 32
                            && event.client.data[1] as Xid == self.conn.settings_selection
                    }
                    PROPERTY_NOTIFY
                        if target == self.conn.root
                            && event.property.atom == self.conn.resources =>
                    {
                        true
                    }
                    PROPERTY_NOTIFY | DESTROY => {
                        target == self.conn.manager.get()
                            && (event.kind == DESTROY
                                || event.property.atom == self.conn.settings_property)
                    }
                    _ => false,
                }
            };
            if settings_changed {
                let reduced = self.conn.reduced_motion();
                let before = x11_scale::scale();
                let scale = x11_scale::refresh();
                for slot in &mut self.slots {
                    slot.host.update_motion(reduced);
                    if scale != before {
                        slot.rescale(scale)?;
                        slot.host.dispatch(Event::ScreensChanged);
                    }
                }
                if scale != before {
                    self.screens = sharp::screens(&self.conn);
                }
                return Ok(());
            }
            // Desktops write it again for every screen and panel that comes, goes or moves.
            // SAFETY: the kind says which event it is.
            let moved = unsafe {
                event.kind == PROPERTY_NOTIFY
                    && target == self.conn.root
                    && event.property.atom == self.conn.work_area
            };
            let monitors = self.conn.monitors.as_ref();
            let changed = monitors.is_some_and(|m| m.heard(event));
            if changed {
                self.screens = sharp::screens(&self.conn);
            }
            if moved || changed {
                for slot in &mut self.slots {
                    slot.host.dispatch(Event::ScreensChanged);
                }
                return Ok(());
            }
            let Some(index) = self.slots.iter().position(|s| s.window.id == target) else {
                return Ok(());
            };
            if passes_by(event) {
                return Ok(());
            }
            let kind = unsafe { event.kind };
            if kind == BUTTON_PRESS && unsafe { event.input.detail } <= 3 {
                self.settle_typing();
            }
            let slot = &mut self.slots[index];
            let mut acts = Vec::new();
            match kind {
                KEY_PRESS | KEY_RELEASE => {
                    self.typist = target;
                    self.typing.aim(slot.target(), &mut acts);
                    let press = slot.window.press(unsafe { event.input });
                    self.typing.key(press, &mut acts);
                }
                FOCUS_IN => {
                    self.typist = target;
                    // The input method may have been started since.
                    self.typing.connect(0);
                }
                // A panel can disappear while another window is composing text.
                FOCUS_OUT | UNMAP if target == self.typist => {
                    self.typing.leave(&mut acts);
                    self.typing.aim(Target::Nowhere, &mut acts);
                }
                CONFIGURE => {
                    slot.origin = None;
                    if let Some(berth) = &slot.window.berth {
                        // SAFETY: the member of this kind of event.
                        let now = unsafe { (event.configure.x, event.configure.y) };
                        berth.placed(slot.window.id, now);
                    }
                }
                _ => {}
            }
            slot.window.perform(&mut slot.host, acts);
            if slot.frame_event(event) {
                return Ok(());
            }
            if kind == EXPOSE {
                // SAFETY: the member of this kind of event.
                slot.seen(unsafe { event.expose });
                return Ok(());
            }
            if kind == UNMAP {
                slot.awaited = true;
                slot.window.bare();
            }
            let Slot {
                window,
                host,
                last,
                closing,
                a11y,
                grip,
                keyboard,
                settled,
                told,
                pixels,
                fit,
                grasp,
                ..
            } = slot;
            unsafe {
                match event.kind {
                    CONFIGURE => {
                        let e = event.configure;
                        if e.width > 0 && e.height > 0 {
                            let (w, h) = clamp_surface(e.width as u32, e.height as u32);
                            let old = std::mem::replace(pixels, (w, h));
                            if old != (w, h) {
                                settled.changed(old, Instant::now());
                            }
                            // Otherwise its place decides as well, see `Slot::suit`.
                            if fit.is_none() {
                                host.resize(w, h)?;
                            }
                            *told = (e.header.sent != 0).then_some((w, h));
                        }
                        if let Some(adapter) = a11y {
                            adapter.set_window_origin(window.origin());
                        }
                    }
                    FOCUS_IN | FOCUS_OUT | MAP | UNMAP => {
                        if matches!(event.kind, FOCUS_OUT | UNMAP) {
                            *last = None;
                        }
                        follow_focus(host, keyboard, event.kind);
                        // A window that only comes on the screen, such as a panel, has not got it.
                        if event.kind == FOCUS_IN && !host.input.blurred {
                            TYPED_IN.store(window.id, Relaxed);
                        }
                    }
                    MOTION => {
                        host.set_pointer(server_ms(event.input.time), PointerKind::Mouse);
                        let pos = position(&event.input);
                        if let Some(up) = grasp.note(MOTION, event.input.state, 0, pos) {
                            host.dispatch(up);
                        }
                        host.dispatch(Event::PointerMove(position(&event.input)));
                    }
                    BUTTON_PRESS | BUTTON_RELEASE => {
                        let input = event.input;
                        // The wheel goes to the window under the pointer and moves no focus.
                        if event.kind == BUTTON_PRESS && input.detail <= 3 {
                            follow_focus(host, keyboard, BUTTON_PRESS);
                        }
                        if host.is_panel() {
                            grasp.note(event.kind, input.state, input.detail, position(&input));
                        }
                        match button(host, input, last) {
                            Some(TitleBar::Press) => *grip = Some((input.root_x, input.root_y)),
                            Some(TitleBar::ToggleMaximize) => window.toggle_maximized(),
                            None => {}
                        }
                    }
                    DESTROY => {
                        window.id = 0;
                        *closing = true;
                    }
                    _ => {}
                }
            }
            Ok(())
        }

        /// Runs per-window work after the events: wakes, updates, ticks, cursor and painting.
        /// Returns whether a window was painted.
        fn service(&mut self) -> Result<bool, String> {
            let mut painted = false;
            for slot in &mut self.slots {
                slot.host
                    .set_unseen(slot.keyboard.off_screen || slot.minimized);
                slot.host.pump_wakes();
                slot.adopt_accessibility(&self.wake);
                let updates = slot.host.take_updates();
                if let (Some(title), Some(adapter)) = (&updates.title, slot.a11y.as_mut()) {
                    adapter.set_title(title);
                }
                if !updates.is_empty() && slot.window.apply(updates) {
                    slot.close_asked();
                }
                if slot.host.next_tick().is_some_and(|left| left.is_zero()) {
                    slot.host.tick();
                }
                // The program zoomed: as many pixels as before, for fewer or more points.
                let scale = x11_scale::scale();
                if slot.host.scale() != scale {
                    slot.window.set_sizes();
                    slot.host.set_scale_in_place(scale)?;
                }
                if slot.cursor != slot.host.input.cursor {
                    slot.cursor = slot.host.input.cursor;
                    if slot.edge.is_none() {
                        slot.window.cursor(slot.cursor);
                    }
                }
                if let Some(adapter) = slot.a11y.as_mut() {
                    let typed_in = TYPED_IN.load(Relaxed) == slot.window.id;
                    if slot.host.sync_accessibility(adapter, typed_in).is_err() {
                        slot.a11y = None;
                    }
                }
                if !slot.closing {
                    slot.suit(&self.screens)?;
                }
                if (slot.wants_frame() || !slot.exposed.is_empty()) && !slot.closing {
                    slot.present()?;
                    painted = true;
                }
            }
            self.close_finished();
            Ok(painted)
        }

        fn close_finished(&mut self) {
            let (closing, open): (Vec<_>, Vec<_>) = std::mem::take(&mut self.slots)
                .into_iter()
                .partition(|s| s.closing);
            self.slots = open;
            for mut slot in closing {
                if let Some(handle) = slot.host.handle() {
                    handle.close();
                }
                if !slot.host.input.blurred {
                    slot.host.dispatch(Event::FocusLost);
                }
            }
        }

        fn run(&mut self) -> Result<(), String> {
            let mut fds = vec![
                PollFd {
                    fd: unsafe { (self.conn.x.XConnectionNumber)(self.conn.display) },
                    events: 1, // POLLIN
                    revents: 0,
                },
                PollFd {
                    fd: self.wake.read,
                    events: 1,
                    revents: 0,
                },
            ];
            while !self.slots.is_empty() {
                self.run_deferred();
                let mut stirred = false;
                // Bound batches so sustained pointer traffic cannot starve frames.
                for _ in 0..64 {
                    let mut event = XEvent { pad: [0; 24] };
                    // XNextEvent initializes the union member selected by kind.
                    unsafe {
                        if (self.conn.x.XPending)(self.conn.display) == 0 {
                            break;
                        }
                        (self.conn.x.XNextEvent)(self.conn.display, &mut event);
                    }
                    let conn = &self.conn;
                    let fingers = conn.fingers.as_ref();
                    match fingers.and_then(|f| f.read(conn.display, &mut event)) {
                        Some(finger) => self.touch(finger),
                        None => self.route(&event)?,
                    }
                    stirred = true;
                }
                self.slots.iter_mut().for_each(Slot::take_told_size);
                self.slots.iter_mut().for_each(Slot::thaw);
                stirred |= self.hear();
                // A new frame can move the caret too, as when a font finishes loading.
                stirred |= self.service()?;
                // The caret is where this layout put it.
                if stirred && self.typing.wants_target() {
                    self.aim();
                }
                if self.slots.iter().any(Slot::wants_frame) {
                    continue;
                }

                // Drawing can enqueue events in Xlib's userspace queue.
                if unsafe { (self.conn.x.XPending)(self.conn.display) } > 0 {
                    continue;
                }
                let timeout = self
                    .slots
                    .iter()
                    .filter_map(|s| s.host.next_tick())
                    .chain(self.typing.deadline())
                    .chain(
                        self.slots
                            .iter()
                            .filter_map(|s| s.frozen.left(Instant::now())),
                    )
                    .map(|left| left.as_nanos().div_ceil(1_000_000) as i32)
                    .min()
                    .unwrap_or(-1);
                if self.slots.is_empty() {
                    break;
                }
                fds.truncate(2);
                fds.extend(self.typing.poll_fd().map(|(fd, write)| PollFd {
                    fd,
                    events: if write { 5 } else { 1 },
                    revents: 0,
                }));
                fds.extend(
                    self.slots
                        .iter()
                        .filter_map(|slot| slot.a11y.as_ref())
                        .map(|a| PollFd {
                            fd: a.raw_fd(),
                            events: if a.wants_write() { 5 } else { 1 },
                            revents: 0,
                        }),
                );
                if unsafe {
                    poll(
                        fds.as_mut_ptr().cast::<c_void>(),
                        fds.len() as c_ulong,
                        timeout,
                    )
                } < 0
                {
                    let error = std::io::Error::last_os_error();
                    if error.kind() != std::io::ErrorKind::Interrupted {
                        return Err(format!("X11 poll: {error}"));
                    }
                }
                // Drain before the next `pump_wakes` so a poke racing with the drain is
                // never lost: queued work is always taken after the pipe is emptied.
                if fds[1].revents != 0 {
                    self.wake.drain();
                    fds[1].revents = 0;
                }
            }
            Ok(())
        }
    }

    impl Drop for X11WindowExecutor {
        fn drop(&mut self) {
            if let Ok(mut published) = WAKE.lock() {
                *published = None;
            }
            // An error ends the loop with windows still open; their senders must learn that.
            for slot in &self.slots {
                if let Some(handle) = slot.host.handle() {
                    handle.close();
                }
            }
        }
    }

    impl WindowCommandExecutor for X11WindowExecutor {
        fn create(&mut self, settings: WindowSettings) -> Result<WindowId, WindowError> {
            let scene = Scene::empty(settings.theme.palette.bg);
            self.open_content(settings, WindowContent::Scene(scene))
        }

        fn screenshot(&mut self, id: WindowId) -> Result<Pixmap, WindowError> {
            Ok(self.slot(id)?.host.frame())
        }

        fn apply(&mut self, id: WindowId, action: WindowAction) -> Result<(), WindowError> {
            let slot = self.slot(id)?;
            let (c, win) = (Rc::clone(&slot.window.c), slot.window.id);
            let flush = || unsafe { (c.x.XFlush)(c.display) };
            match action {
                WindowAction::Close => slot.closing = true,
                WindowAction::Resize(size) => {
                    slot.window.limits.follow(size);
                    slot.window.set_sizes();
                    // SAFETY: a plain call on a live connection and window.
                    unsafe {
                        (c.x.XResizeWindow)(
                            c.display,
                            win,
                            x11_scale::pixels(size.width).max(1) as u32,
                            x11_scale::pixels(size.height).max(1) as u32,
                        );
                    }
                    flush();
                }
                WindowAction::SetTitle(title) => {
                    slot.window.set_title(&title);
                    slot.host.set_title(&title);
                    if let Some(adapter) = slot.a11y.as_mut() {
                        adapter.set_title(&title);
                    }
                    flush();
                }
                WindowAction::Focus => slot.show(),
                WindowAction::RequestRedraw => slot.host.dirty = true,
                WindowAction::SetFullscreen(on) => {
                    let fullscreen = slot.window.atom(c"_NET_WM_STATE_FULLSCREEN");
                    slot.window.client_message(
                        c.root,
                        c"_NET_WM_STATE",
                        [i64::from(on) as c_long, fullscreen as c_long, 0, 1, 0],
                    );
                }
                WindowAction::SetChrome(chrome) => {
                    slot.window.frame(chrome.is_custom());
                    slot.host.set_chrome(chrome);
                    flush();
                }
                WindowAction::Minimize => unsafe {
                    (c.x.XIconifyWindow)(c.display, win, c.screen);
                },
                WindowAction::Maximize => {
                    let vertical = slot.window.atom(c"_NET_WM_STATE_MAXIMIZED_VERT");
                    let horizontal = slot.window.atom(c"_NET_WM_STATE_MAXIMIZED_HORZ");
                    // _NET_WM_STATE_ADD = 1.
                    slot.window.client_message(
                        c.root,
                        c"_NET_WM_STATE",
                        [1, vertical as c_long, horizontal as c_long, 1, 0],
                    );
                }
                WindowAction::MoveTo(point) => {
                    let at = (x11_scale::pixels(point.x), x11_scale::pixels(point.y));
                    match &slot.window.berth {
                        Some(berth) => berth.go(win, at),
                        // SAFETY: a plain call on a live connection and window.
                        None => unsafe {
                            (c.x.XMoveWindow)(c.display, win, at.0, at.1);
                            flush();
                        },
                    }
                }
                WindowAction::SetClickThrough(through) => {
                    let WindowKind::Panel(mut style) = slot.host.kind() else {
                        return Err(WindowError::CreationFailed(
                            "Only panel windows can be click-through".into(),
                        ));
                    };
                    style.click_through = through;
                    slot.host.set_kind(WindowKind::Panel(style));
                    slot.window.set_click_through(through);
                }
            }
            Ok(())
        }
    }

    /// Opens X11 windows and runs their event loop until the last one closes. Requires the
    /// X11 runtime and a display. Windows may be normal or overlay panels.
    pub fn run_windows(
        windows: impl IntoIterator<Item = (WindowSettings, WindowContent)>,
    ) -> Result<(), String> {
        let mut windows = windows.into_iter().peekable();
        if windows.peek().is_none() {
            return Ok(());
        }
        let mut executor = X11WindowExecutor::connect()?;
        for (settings, content) in windows {
            executor
                .open_content(settings, content)
                .map_err(|e| e.to_string())?;
        }
        executor.run()
    }

    /// Opens an X11 window, blocking until closed. Requires the X11 runtime and a display.
    pub fn run_window<W: Widget + 'static>(config: WindowConfig, widget: W) -> Result<(), String> {
        run_windows([(
            WindowSettings::from(config),
            WindowContent::Widget(Box::new(widget)),
        )])
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        unsafe extern "C" {
            fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
        }

        /// Ubuntu, tiled to the left with the size it had already: the window took clicks and
        /// showed its old picture until another size came.
        #[test]
        fn a_window_the_desktop_forgot_is_freed_once() {
            let start = Instant::now();
            let after = |ms| start + Duration::from_millis(ms);
            let mut frozen = Frozen::default();
            assert_eq!(frozen.left(start), None, "nothing to wait for");
            frozen.told(true, start);
            frozen.told(false, after(250));
            assert!(
                !frozen.forgotten(after(5000)),
                "an ordinary change of the size"
            );

            frozen.told(true, start);
            assert!(!frozen.forgotten(after(300)), "it may still be moving");
            assert_eq!(frozen.left(after(300)), Some(Duration::from_millis(300)));
            assert!(frozen.forgotten(after(600)));
            assert!(!frozen.forgotten(after(5000)), "asked once is enough");
            assert_eq!(frozen.left(after(5000)), None);
        }

        #[test]
        fn a_panel_is_cut_to_what_it_draws() {
            let rows = [
                [0, 200, 200, 0, 255],
                [0, 200, 255, 0, 255],
                [0, 0, 127, 0, 0],
                [255; 5],
            ];
            let pixels: Vec<u8> = rows.iter().flatten().flat_map(|a| [0, 0, 0, *a]).collect();
            assert_eq!(
                opaque_areas(&pixels, 5),
                [[1, 0, 2, 2], [4, 0, 1, 2], [0, 3, 5, 1]]
            );
        }

        /// On sway the jar stuck to the pointer after a quick drag.
        #[test]
        fn a_panel_is_let_go_when_the_release_got_lost() {
            let (from, to) = (Point::new(9., 9.), Point::new(40., 9.));
            let mut held = Grasp::default();
            for (kind, state, pos) in [(BUTTON_PRESS, 0, from), (MOTION, 1 << 8, to)] {
                assert!(held.note(kind, state, 1, pos).is_none());
            }
            // Back over the panel with no button down: it stays where it was dragged to.
            let up = held.note(MOTION, 0, 0, Point::new(3., 3.));
            assert!(matches!(up, Some(Event::PointerUp { pos, .. }) if pos == to));
            assert!(held.note(MOTION, 0, 0, from).is_none());
            // One that arrived is not made up again.
            held.note(BUTTON_PRESS, 0, 1, from);
            held.note(BUTTON_RELEASE, 1 << 8, 1, from);
            assert!(held.note(MOTION, 0, 0, from).is_none());
        }

        /// The overlay was a bar across the screen on i3, a tile on sway and a framed box on Hyprland.
        #[test]
        fn an_overlay_stays_where_it_is_put_on_tiling_desktops() {
            use PanelHint::{Dialog, Dock, Free, FreeDock, Utility};
            for (manager, overlay, menu) in [
                ("GNOME Shell", Dock, Utility),
                ("KWin", Dock, Utility),
                ("", Dock, Utility),
                ("i3", Free, Utility),
                ("wlroots wm", Free, Utility),
                // Its own spelling, and one without the smile.
                ("Hyprland :D", FreeDock, Dialog),
                ("Hyprland", FreeDock, Dialog),
            ] {
                assert_eq!(PanelHint::of(false, manager), overlay, "{manager}");
                assert_eq!(PanelHint::of(true, manager), menu, "{manager}");
            }
            // As a utility it stayed in place on Hyprland, and no press ever reached it.
            let hyprland = PanelHint::of(false, "Hyprland :D");
            assert!(hyprland.unmanaged());
            assert_eq!(hyprland.window_type(), c"_NET_WM_WINDOW_TYPE_DOCK");
            // Its menu had no keyboard: Escape and a press elsewhere left it open.
            let menu = PanelHint::of(true, "Hyprland :D");
            assert!(!menu.unmanaged());
            assert_eq!(menu.window_type(), c"_NET_WM_WINDOW_TYPE_DIALOG");
        }

        #[test]
        fn a_window_that_left_the_screen_under_the_pointer_has_no_keyboard() {
            let config = WindowConfig::desktop("Example", 320, 120, crate::Theme::default_dark());
            let mut host = Host::new(config, crate::TextBox::new()).expect("host");
            let mut keyboard = Keyboard::default();
            for (events, blurred) in [
                // Minimized, then back.
                ([FOCUS_OUT, FOCUS_IN, UNMAP].as_slice(), true),
                (&[MAP, FOCUS_IN], false),
                // Hidden, then back.
                (&[UNMAP, FOCUS_OUT, FOCUS_IN], true),
                (&[MAP, FOCUS_IN], false),
                (&[FOCUS_OUT], true),
            ] {
                for kind in events {
                    follow_focus(&mut host, &mut keyboard, *kind);
                }
                assert_eq!(host.input.blurred, blurred, "{events:?}");
            }
        }

        /// Whoever came from another program had to click twice whenever the desktop was slower with
        /// the focus than the finger.
        #[test]
        fn a_click_that_brings_a_window_to_the_front_counts() {
            /// Counts whole clicks as a button does: a change of the focus ends a press.
            struct Clicks(Rc<std::cell::Cell<usize>>, bool);
            impl crate::Widget for Clicks {
                fn id(&self) -> crate::WidgetId {
                    crate::WidgetId::from_raw(1)
                }
                fn measure(&self, c: crate::Constraints, _: &crate::UiContext<'_>) -> crate::Size {
                    c.constrain(crate::Size::ZERO)
                }
                fn layout(
                    &mut self,
                    bounds: crate::Rect,
                    _: &crate::UiContext<'_>,
                ) -> crate::LayoutNode {
                    let role = crate::WidgetRole::Container;
                    crate::LayoutNode::new(self.id(), "Clicks", role, bounds)
                }
                fn paint(&self, _: &mut crate::Canvas<'_>, _: &crate::UiContext<'_>) {}
                fn handle_event(
                    &mut self,
                    event: &Event,
                    _: &crate::UiContext<'_>,
                ) -> crate::EventResponse {
                    match event {
                        Event::PointerDown { .. } => self.1 = true,
                        Event::PointerUp { .. } if self.1 => self.0.set(self.0.get() + 1),
                        Event::FocusGained | Event::FocusLost => self.1 = false,
                        _ => {}
                    }
                    crate::EventResponse::IGNORED
                }
            }
            let config = WindowConfig::desktop("Example", 320, 120, crate::Theme::default_dark());
            let clicks = Rc::default();
            let mut host = Host::new(config, Clicks(Rc::clone(&clicks), false)).expect("host");
            host.frame();
            let mut keyboard = Keyboard::default();
            let mut last = None;
            let press = |kind| {
                let mut event = XEvent { pad: [0; 24] };
                event.input.header.kind = kind;
                event.input.detail = 1;
                (event.input.x, event.input.y) = (20, 20);
                // SAFETY: the member of these kinds of event.
                unsafe { event.input }
            };
            // On the first click after launch there was no earlier FocusOut.
            follow_focus(&mut host, &mut keyboard, BUTTON_PRESS);
            button(&mut host, press(BUTTON_PRESS), &mut last);
            follow_focus(&mut host, &mut keyboard, FOCUS_IN);
            button(&mut host, press(BUTTON_RELEASE), &mut last);
            assert_eq!(clicks.replace(0), 1, "first press on a new window");

            // The focus comes between press and release, before the press, or after the release.
            for (nth, order) in [
                [BUTTON_PRESS, FOCUS_IN, BUTTON_RELEASE],
                [FOCUS_IN, BUTTON_PRESS, BUTTON_RELEASE],
                [BUTTON_PRESS, BUTTON_RELEASE, FOCUS_IN],
            ]
            .into_iter()
            .enumerate()
            {
                follow_focus(&mut host, &mut keyboard, FOCUS_OUT);
                for kind in order {
                    if kind != BUTTON_RELEASE {
                        follow_focus(&mut host, &mut keyboard, kind);
                    }
                    if kind != FOCUS_IN {
                        button(&mut host, press(kind), &mut last);
                    }
                }
                assert_eq!(clicks.get(), nth + 1, "{order:?}");
                assert!(!host.input.blurred && keyboard.focused, "{order:?}");
            }
            // A panel such as the jar takes no focus: a press on it means none, and it works again
            // after it was away.
            keyboard.never = true;
            follow_focus(&mut host, &mut keyboard, UNMAP);
            follow_focus(&mut host, &mut keyboard, BUTTON_PRESS);
            assert!(host.input.blurred && !keyboard.focused);
            follow_focus(&mut host, &mut keyboard, MAP);
            button(&mut host, press(BUTTON_PRESS), &mut last);
            button(&mut host, press(BUTTON_RELEASE), &mut last);
            assert_eq!(clicks.get(), 4);
        }

        #[test]
        fn a_window_can_get_as_small_after_a_change_of_the_scale() {
            let settings = WindowSettings {
                min_size: Some(crate::Size::new(820., 480.)),
                ..WindowSettings::default()
            };
            let limits = Limits::of(&settings);
            let at = |scale: f32| limits.hints(|points| (points * scale) as i32);
            assert_eq!((at(2.).min_width, at(2.).min_height), (1640, 960));
            assert_eq!((at(1.).min_width, at(1.).min_height), (820, 480));
            assert_eq!(at(1.).flags, 1 << 4, "it has no largest size");
        }

        /// The jar made way by getting smaller. The desktop kept its size and only moved it, over the
        /// edge of the screen.
        #[test]
        fn the_program_can_shrink_a_window_the_person_cannot() {
            let sizes = |resizable, kind| {
                let mut limits = Limits::of(&WindowSettings {
                    width: 173,
                    height: 153,
                    resizable,
                    kind,
                    ..WindowSettings::default()
                });
                limits.follow(crate::Size::new(130., 115.));
                let hints = limits.hints(|points| points as i32);
                (hints.min_width, hints.min_height, hints.max_width)
            };
            let panel = WindowKind::Panel(PanelStyle::overlay());
            assert_eq!(sizes(false, panel), (130, 115, 0));
            assert_eq!(sizes(false, WindowKind::Normal), (130, 115, 130));
            assert_eq!(sizes(true, WindowKind::Normal), (0, 0, 0));
        }

        /// Plasma opens a window that is taller than the screen maximized in height. Turning both ways
        /// around made it as wide as the screen and only half as high.
        #[test]
        fn a_window_maximized_in_one_direction_is_maximized_in_both() {
            assert_eq!(maximizing([true, false]), 1);
            assert_eq!(maximizing([false, true]), 1);
            assert_eq!(maximizing([false, false]), 1);
            assert_eq!(maximizing([true, true]), 0, "it goes back to its size");
        }

        #[test]
        fn a_quick_pull_at_the_title_bar_moves_the_window_too() {
            assert_eq!(
                hold((700, 60), (706, 61), || true),
                ((700, 60), None),
                "where it was pressed"
            );
            assert_eq!(
                hold((700, 60), (820, 54), || true),
                ((820, 54), Some((120, -6))),
                "under the pointer, with the window as far along"
            );
            assert_eq!(
                hold((700, 60), (820, 54), || false),
                ((700, 60), None),
                "Plasma moves it by itself, and a snapped one gets its size back"
            );
        }

        #[test]
        fn a_panel_is_scaled_from_the_size_it_had_before_the_desktop_scaled_it() {
            let (small, large) = ((230, 204), (345, 306));
            let start = Instant::now();
            let at = |ms| start + Duration::from_millis(ms);
            // The sizes Plasma gives before it tells the scale, and what the panel had before.
            for (given, had) in [
                (vec![(small, large)], small),
                (vec![(large, small)], large),
                (vec![(large, small), (small, large)], large),
                (vec![], large),
            ] {
                let mut settled = Settled::default();
                for (i, (old, _)) in given.iter().enumerate() {
                    settled.changed(*old, at(i as u64 * 10));
                }
                let now = given.last().map_or(large, |(_, new)| *new);
                assert_eq!(settled.take(now, at(400)), had, "{given:?}");
            }
            // The person opened the panel a while ago: that has nothing to do with the scale.
            let mut settled = Settled::default();
            settled.changed(small, at(0));
            assert_eq!(settled.take(large, at(9_000)), large);
        }

        #[test]
        fn a_panel_under_the_pointer_stays_alive_when_its_menu_closes() {
            let event = |kind, detail| XEvent {
                focus: Focus {
                    header: Header {
                        kind,
                        serial: 0,
                        sent: 0,
                        display: null_mut(),
                        window: 1,
                    },
                    mode: 0,
                    detail,
                },
            };
            // What the server tells the panel (5, by the pointer) and the window (3) then.
            assert!(passes_by(&event(FOCUS_IN, 5)) && passes_by(&event(FOCUS_OUT, 5)));
            assert!(!passes_by(&event(FOCUS_IN, 3)) && !passes_by(&event(FOCUS_OUT, 3)));
        }

        #[test]
        fn the_wake_pipe_stays_out_of_child_processes() {
            let pipe = WakePipe::new().expect("pipe");
            for fd in [pipe.read, pipe.write] {
                // F_GETFD = 1, FD_CLOEXEC = 1.
                assert_eq!(unsafe { fcntl(fd, 1) } & 1, 1);
            }
        }

        #[test]
        fn letters_of_older_symbol_sets_are_known() {
            // Only a computer without a desktop has no such library.
            let Some(symbols) = KeySymbols::load() else {
                return;
            };
            // Cyrillic, Greek, Polish, and Shift, which types nothing.
            for (symbol, c) in [
                (0x6d3, Some('с')),
                (0x7e1, Some('α')),
                (0x1b1, Some('ą')),
                (0xffe1, None),
            ] {
                assert_eq!(symbols.character(symbol), c, "{symbol:x}");
            }
        }

        /// Runs only where there is a display.
        #[test]
        fn a_window_told_to_close_is_not_listed_and_can_be_opened_again() {
            if std::env::var_os("DISPLAY").is_none() {
                return;
            }
            let mut windows = X11WindowExecutor::connect().expect("display");
            let id = WindowId::next();
            let open = |windows: &mut X11WindowExecutor| {
                let settings = WindowSettings {
                    id: Some(id),
                    ..WindowSettings::default()
                };
                let content = WindowContent::Widget(Box::new(crate::TextBox::new()));
                windows.open_content(settings, content).expect("window")
            };
            open(&mut windows);
            assert_eq!(windows.ids(), [id]);
            windows.apply(id, WindowAction::Close).expect("close");
            assert!(windows.ids().is_empty());
            assert!(windows.set_hide_on_close(id, true).is_err());
            open(&mut windows);
            windows.close_finished();
            assert_eq!(windows.ids(), [id], "only the first one is gone");
        }

        #[test]
        fn a_background_restart_leaves_the_keyboard_where_it_is() {
            if std::env::var_os("DISPLAY").is_none() {
                return;
            }
            let mut windows = X11WindowExecutor::connect().expect("display");
            let handle = crate::platform::WindowHandle::new();
            handle.open_without_focus();
            let settings = WindowSettings {
                handle: Some(handle),
                ..WindowSettings::default()
            };
            let content = WindowContent::Widget(Box::new(crate::TextBox::new()));
            windows.open_content(settings, content).expect("window");
            let window = &windows.slots[0].window;
            let time = window.atom(c"_NET_WM_USER_TIME");
            assert_eq!(window.c.longs(window.id, time), [0]);
        }

        #[test]
        fn hiding_another_window_keeps_the_accent_being_typed() {
            if std::env::var_os("DISPLAY").is_none() {
                return;
            }
            let Some(typing) = Typing::with_compose() else {
                return;
            };
            let mut windows = X11WindowExecutor::connect().expect("display");
            for _ in 0..2 {
                let content = WindowContent::Widget(Box::new(crate::TextBox::new()));
                windows
                    .open_content(WindowSettings::default(), content)
                    .expect("window");
            }
            windows.typing = typing;
            windows.typist = windows.slots[0].window.id;
            let mut acts = Vec::new();
            windows.typing.aim(Target::Field([0, 0, 1, 16]), &mut acts);
            let key = |symbol| Press {
                symbol,
                ..Press::default()
            };
            windows.typing.key(key(0xfe51), &mut acts); // dead acute
            acts.clear();
            let mut event = XEvent { pad: [0; 24] };
            event.header.kind = UNMAP;
            event.header.window = windows.slots[1].window.id;
            windows.route(&event).expect("hide");
            windows.typing.key(key(0x65), &mut acts);
            assert!(
                matches!(
                    acts.first(),
                    Some(Act::Event(Event::Ime(crate::ImeEvent::Commit { text, .. }))) if text == "é"
                ),
                "{acts:?}"
            );
        }

        #[test]
        fn pressing_in_a_second_window_commits_in_the_first_before_focus_changes() {
            if std::env::var_os("DISPLAY").is_none() {
                return;
            }
            for touch in [false, true] {
                let mut windows = X11WindowExecutor::connect().expect("display");
                let fields = [
                    crate::shared(crate::TextBox::new()),
                    crate::shared(crate::TextBox::new()),
                ];
                for field in &fields {
                    let content = WindowContent::Widget(Box::new(field.clone()));
                    windows
                        .open_content(WindowSettings::default(), content)
                        .expect("window");
                }
                windows.typist = windows.slots[0].window.id;
                let acts = windows.typing.preedit("한");
                windows.perform(acts);
                if touch {
                    windows.touch(fingers::Finger {
                        window: windows.slots[1].window.id,
                        id: 1,
                        phase: TouchPhase::Started,
                        time: 1,
                        at: (40., 40.),
                        root: (40, 40),
                    });
                } else {
                    let mut event = XEvent { pad: [0; 24] };
                    event.input.header.kind = BUTTON_PRESS;
                    event.input.header.window = windows.slots[1].window.id;
                    event.input.detail = 1;
                    event.input.x = 40;
                    event.input.y = 40;
                    windows.route(&event).expect("click");
                }
                assert_eq!(fields[1].borrow().value(), "");
                assert_eq!(fields[0].borrow().value(), "한");
            }
        }

        /// Runs only where there is a display. The second start of an app asks for the maximized
        /// window it had. Plasma had made it as high as the screen by then, and the request turned
        /// that around: the window came back half as high.
        #[test]
        fn a_window_that_was_maximized_opens_that_way() {
            if std::env::var_os("DISPLAY").is_none() {
                return;
            }
            let mut windows = X11WindowExecutor::connect().expect("display");
            let handle = crate::platform::WindowHandle::new();
            handle.request_control(WindowControl::ToggleMaximize);
            let settings = WindowSettings {
                handle: Some(handle.clone()),
                ..WindowSettings::default()
            };
            let content = WindowContent::Widget(Box::new(crate::TextBox::new()));
            windows.open_content(settings, content).expect("window");
            let window = &windows.slots[0].window;
            let state = window.c.longs(window.id, window.c.state);
            assert!(window.c.maximized.iter().all(|way| state.contains(way)));
            assert!(handle.take_updates().is_empty(), "nothing asks once more");
        }

        /// Runs only where there is a display. A drag over the edge of the window was told that
        /// the pointer had left, which moved what it dragged to the corner.
        #[test]
        fn a_hover_ends_when_the_pointer_leaves_but_a_drag_goes_on() {
            if std::env::var_os("DISPLAY").is_none() {
                return;
            }
            let mut windows = X11WindowExecutor::connect().expect("display");
            let content = WindowContent::Widget(Box::new(crate::TextBox::new()));
            windows
                .open_content(WindowSettings::default(), content)
                .expect("window");
            let slot = &mut windows.slots[0];
            for (state, ends) in [(0, true), (1 << 8, false), (1 << 10, false), (1, true)] {
                slot.host.input.cursor = CursorIcon::Text;
                let mut event = XEvent { pad: [0; 24] };
                event.crossing.state = state;
                event.crossing.header.kind = LEAVE_NOTIFY;
                slot.frame_event(&event);
                let ended = slot.host.input.cursor == CursorIcon::Default;
                assert_eq!(ended, ends, "state {state:x}");
            }
        }

        #[test]
        fn a_failed_connect_publishes_no_wake_pipe() {
            // Only meaningful where no display can be opened, as on a headless builder.
            if std::env::var_os("DISPLAY").is_some() {
                return;
            }
            assert!(X11WindowExecutor::connect().is_err());
            assert!(WAKE.lock().is_ok_and(|wake| wake.is_none()));
        }
    }
}
