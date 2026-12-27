//! What a window draws while only a scene behind it moves, slower than the display. On macOS run
//! `RUSTY_GUI_FRAME_STATS=1 ./scripts/dev.sh preview scene_pace 30 6`: thirty pictures a second,
//! for six seconds. `fps` should be the number asked for, and `interval p95` close to `p50`.
//! `RUSTY_GUI_FRAME_PACING=view` or `timer` shows the clocks of older macOS versions.
use rusty_gui::paint::GpuScene;
use rusty_gui::*;

const SCENE: GpuScene = GpuScene {
    id: "scene-pace",
    msl: "float3 scene_pixel(float2 frag, float2 size, float time) {
        float2 at = frag / size.y;
        float wave = 0.;
        for (int i = 1; i < 9; i++) wave += sin((at.x * 3. + time * .4) * float(i)) / float(i);
        float line = 1. - smoothstep(0., .04, abs(at.y - .5 - wave * .08));
        return float3(.05, .08, .12) + line * float3(.2, .5, .6);
    }",
};

struct Moving {
    id: WidgetId,
    fps: f32,
    time: f32,
    bounds: Rect,
}

impl Widget for Moving {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, constraints: Constraints, _ctx: &UiContext<'_>) -> Size {
        Size::new(constraints.max_width, constraints.max_height)
    }
    fn layout(&mut self, bounds: Rect, _ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        LayoutNode::new(self.id(), "Scene", WidgetRole::Container, bounds)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        canvas.begin_backdrop();
        if !canvas.backdrop_scene(&SCENE, self.bounds, self.time) {
            canvas.fill_rect(self.bounds, ctx.theme.palette.bg);
        }
        canvas.begin_foreground();
    }
    fn wants_tick(&self) -> bool {
        true
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        Some(1000. / self.fps)
    }
    fn handle_event(&mut self, event: &Event, _ctx: &UiContext<'_>) -> EventResponse {
        let Event::Tick { dt_ms } = event else {
            return EventResponse::IGNORED;
        };
        self.time += dt_ms / 1000.;
        EventResponse {
            needs_repaint: true,
            request_tick: true,
            ..EventResponse::IGNORED
        }
    }
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1).filter_map(|s| s.parse().ok());
    let fps = args.next().unwrap_or(30.);
    #[cfg(target_os = "macos")]
    if let Some(seconds) = args.next() {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs_f32(seconds));
            platform::macos::MacWindowExecutor::defer(|host| {
                for id in host.ids() {
                    let _ = host.apply(id, WindowAction::Close);
                }
            });
        });
    }
    let moving = Moving {
        id: WidgetId::next(),
        fps,
        time: 0.,
        bounds: Rect::ZERO,
    };
    run_window(
        WindowConfig::desktop("Scene pace", 1515, 876, Theme::default_dark()),
        moving,
    )
}
