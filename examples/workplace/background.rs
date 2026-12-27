//! The page content is painted over a faint copy of one of the gallery pictures.
use super::{data::*, parts::*, pictures};
use rusty_gui::{AccessAction, prelude::*, scene::ImageData};
use std::sync::{Arc, OnceLock};

const NAMES: [&str; 4] = ["Ship model", "After dark", "Tides", "At dawn"];
fn picture(scene: usize) -> Arc<ImageData> {
    static ART: [OnceLock<Arc<ImageData>>; NAMES.len()] = [const { OnceLock::new() }; NAMES.len()];
    ART[scene].get_or_init(|| pictures::picture(scene)).clone()
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Layers {
    pub enabled: bool,
    scene: usize,
    strength: f32,
    shade: bool,
    pub fade: bool,
}
pub fn sample() -> Layers {
    Layers {
        enabled: false,
        scene: 2,
        strength: 10.,
        shade: true,
        fade: true,
    }
}
impl Data {
    fn set_background(&mut self, layers: Layers) {
        if self.background != layers {
            self.background = layers;
            self.changed();
        }
    }
}
pub struct Background {
    desk: Desk,
    columns: Shared<PageColumns>,
    preview: Slot,
    shown: Option<usize>,
    enabled: Shared<Switch>,
    scene: Shared<PickList>,
    strength: Shared<Slider>,
    shade: Shared<Switch>,
    fade: Shared<Switch>,
    reset: Shared<Button>,
}
impl Background {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let preview = slot(Space::fill());
        let enabled = shared(Switch::new("Use picture").with_trailing());
        let scene = shared(PickList::new(NAMES).with_label("Picture"));
        let strength = shared(
            Slider::new(2., 14., 10.)
                .with_label("Picture strength")
                .with_step(1.),
        );
        let shade = shared(Switch::new("Add a soft tint").with_trailing());
        let fade = shared(Switch::new("Fade between pictures").with_trailing());
        let reset = shared(Button::new("Reset background"));
        let body = Column::new()
            .with_gap(s.s3)
            .push_sized(
                preview.clone(),
                rest().with_height(Length::Fixed(s.s8 * 5.)),
            )
            .push_sized(enabled.clone(), rest())
            .push_sized(FormRow::new("Picture", scene.clone()), rest())
            .push_sized(FormRow::new("Picture strength", strength.clone()), rest())
            .push_sized(shade.clone(), rest())
            .push_sized(fade.clone(), rest())
            .push_sized(Rule::horizontal(), rest())
            .push(reset.clone());
        let columns = beyond(PageColumn::new(
            "Background",
            Scrollable::new(page(body, 620.)),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                preview,
                shown: None,
                enabled,
                scene,
                strength,
                shade,
                fade,
                reset,
            },
            columns,
        )
    }
    fn show(&mut self, scene: usize) {
        if self.shown != Some(scene) {
            put(
                &self.preview,
                Image::new(picture(scene))
                    .with_fit(ContentFit::Cover)
                    .with_alt(NAMES[scene]),
            );
            self.shown = Some(scene);
        }
    }
}
impl Screen for Background {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, _: &Target) {
        let scene = self.desk.store.borrow().background.scene;
        self.show(scene);
    }
    fn react(&mut self, _: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        let layers = if self.reset.borrow_mut().was_clicked() {
            sample()
        } else {
            Layers {
                enabled: self.enabled.borrow().is_checked(),
                scene: self.scene.borrow().selected().unwrap_or_default(),
                strength: self.strength.borrow().value(),
                shade: self.shade.borrow().is_checked(),
                fade: self.fade.borrow().is_checked(),
            }
        };
        self.desk.store.borrow_mut().set_background(layers);
    }
    fn refresh(&mut self) {
        let layers = self.desk.store.borrow().background;
        self.enabled.borrow_mut().set_checked(layers.enabled);
        if !self.scene.borrow().is_open() {
            self.scene.borrow_mut().set_selected(layers.scene);
        }
        self.strength.borrow_mut().set_value(layers.strength);
        self.shade.borrow_mut().set_checked(layers.shade);
        self.fade.borrow_mut().set_checked(layers.fade);
        if self.shown.is_some() {
            self.show(layers.scene);
        }
    }
}

/// Decorate the existing pages without adding another hit target or focus stop.
pub fn behind(desk: &Desk, pages: Shared<Pages>) -> Shared<impl Widget + 'static> {
    shared(Backdrop {
        store: desk.store.clone(),
        pages,
        bounds: Rect::ZERO,
        previous: None,
        current: None,
        progress: 1.,
    })
}
struct Backdrop {
    store: Store,
    pages: Shared<Pages>,
    bounds: Rect,
    previous: Option<usize>,
    current: Option<usize>,
    progress: f32,
}
impl Widget for Backdrop {
    fn id(&self) -> WidgetId {
        self.pages.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.pages.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let layers = self.store.borrow().background;
        let scene = layers.enabled.then_some(layers.scene);
        if self.current != scene {
            self.previous = self.current;
            self.current = scene;
            self.progress = 0.;
        }
        if !layers.fade || ctx.theme.motion.reduced || ctx.theme.motion.normal_ms <= 0. {
            self.progress = 1.;
        }
        self.pages.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let layers = self.store.borrow().background;
        let r = self.bounds;
        for (index, amount) in [
            (self.previous, 1. - self.progress),
            (self.current, self.progress),
        ] {
            if let Some(scene) = index {
                if amount <= 0. {
                    continue;
                }
                let art = picture(scene);
                let size = Size::new(art.width() as f32, art.height() as f32);
                c.draw_shared_image(
                    &art,
                    ContentFit::Cover.bounds(size, r),
                    r,
                    CornerRadii::all(0.),
                    amount * layers.strength / 100.,
                );
            }
        }
        if layers.shade && (self.current.is_some() || self.progress < 1.) {
            c.fill_rect(r, ctx.theme.palette.bg.with_alpha(0.35));
        }
        self.pages.paint(c, ctx);
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut response = self.pages.handle_event(event, ctx);
        if let Event::Tick { dt_ms } = event {
            if self.progress < 1. {
                self.progress =
                    (self.progress + dt_ms / ctx.theme.motion.normal_ms.max(1.)).min(1.);
                response.needs_repaint = true;
                response.request_tick |= self.progress < 1.;
            }
        }
        response
    }
    fn wants_tick(&self) -> bool {
        self.progress < 1. || self.pages.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        if self.progress < 1. {
            None
        } else {
            self.pages.tick_interval_ms()
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.pages.ime_cursor_rect(ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.pages.handle_accessibility_action(id, action, ctx)
    }
}
