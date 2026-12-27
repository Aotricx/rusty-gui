use super::*;

/// How the light of a picture is spread: from black on the left to white on the right, for red,
/// green, blue and all of it. A corner lights up when a part of the picture is lost in black or
/// white.
///
/// ```
/// use rusty_gui::prelude::*;
/// use rusty_gui::scene::ImageData;
/// let night = ImageData::from_solid(8, 8, Color::BLACK);
/// let tones = ToneHistogram::new(&night);
/// assert_eq!(tones.lost(), [1., 0.]);
/// ```
pub struct ToneHistogram {
    id: WidgetId,
    /// Red, green, blue and light in 64 steps, 1 at the highest.
    from: Vec<[f32; 4]>,
    to: Vec<[f32; 4]>,
    way: Animated<f32>,
    lost: [f32; 2],
    name: String,
    high: Option<f32>,
    place: Rect,
}
const BINS: usize = 64;
impl ToneHistogram {
    /// The tones of a picture.
    #[must_use]
    pub fn new(picture: &ImageData) -> Self {
        let mut tones = Self {
            id: WidgetId::next(),
            from: vec![[0.; 4]; BINS],
            to: vec![[0.; 4]; BINS],
            way: Animated::new(1., Pace::Fast, Easing::EaseOutCubic),
            lost: [0.; 2],
            name: "Tones".into(),
            high: None,
            place: Rect::ZERO,
        };
        tones.count(picture);
        tones.from.clone_from(&tones.to);
        tones
    }
    /// Its name in another language.
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
    /// How high it is.
    #[must_use]
    pub fn with_height(mut self, height: f32) -> Self {
        self.high = Some(height.max(0.));
        self
    }
    /// The tones of another picture, or of the same after a change.
    pub fn set_picture(&mut self, picture: &ImageData) {
        self.from = self.now();
        self.count(picture);
        self.way.snap_to(0.);
    }
    /// Which part of the picture is lost in black and in white, from 0 to 1.
    #[must_use]
    pub fn lost(&self) -> [f32; 2] {
        self.lost
    }
    fn now(&self) -> Vec<[f32; 4]> {
        let k = self.way.value();
        let both = self.from.iter().zip(&self.to);
        both.map(|(a, b)| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k))
            .collect()
    }
    fn count(&mut self, picture: &ImageData) {
        // A part of a large picture says the same.
        let pixels = picture.rgba().chunks_exact(4);
        let step = (pixels.len() / 200_000).max(1);
        let mut all = vec![[0_u32; 4]; BINS];
        let (mut count, mut lost) = (0_u32, [0_u32; 2]);
        for p in pixels.step_by(step).filter(|p| p[3] > 0) {
            let v = [p[0], p[1], p[2]].map(u32::from);
            let light = (v[0] * 27 + v[1] * 67 + v[2] * 6) / 100;
            for (n, v) in [v[0], v[1], v[2], light].into_iter().enumerate() {
                all[v as usize * BINS / 256][n] += 1;
            }
            lost[0] += u32::from(v.iter().all(|v| *v <= 1));
            lost[1] += u32::from(v.iter().all(|v| *v >= 254));
            count += 1;
        }
        // A drawn picture has few tones. Neighbors share them, so that hills show and no needles.
        for _ in 0..3 {
            let was = all.clone();
            for i in 1..BINS - 1 {
                all[i] =
                    std::array::from_fn(|n| (was[i - 1][n] + was[i][n] * 2 + was[i + 1][n]) / 4);
            }
        }
        // One flat wall must not press all the rest to the ground.
        let mut tops: Vec<u32> = all.iter().flatten().copied().collect();
        tops.sort_unstable();
        let top = tops[tops.len() - 1 - tops.len() / 40].max(1) as f32 * 1.12;
        let soft = |v: u32| (v as f32 / top).min(1.).powf(0.7);
        self.to = all.iter().map(|b| b.map(soft)).collect();
        self.lost = lost.map(|n| n as f32 / count.max(1) as f32);
    }
}
impl Widget for ToneHistogram {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let high = self.high.unwrap_or(s.s8 * 2.5);
        c.constrain(Size::new(c.max_width.min(s.s8 * 10.), high))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.place = r;
        let p = &ctx.theme.palette;
        let [low, high] = self.lost.map(|v| v * 100.);
        let semantics = Semantics::new(AccessRole::Image)
            .named(self.name.as_str())
            .described(format!("{low:.0} % black, {high:.0} % white"));
        LayoutNode::new(self.id, &self.name, WidgetRole::Container, r)
            .with_semantics(semantics)
            .with_contrast(p.text, p.surface, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, r) = (ctx.theme, self.place);
        let (p, s) = (&t.palette, t.spacing);
        well(c, r, t);
        let r = r.inset(Insets::all(1.));
        c.push_clip(r);
        for k in 1..4 {
            let x = (r.x + r.width * k as f32 / 4.).round();
            c.fill_rect(Rect::new(x, r.y, 1., r.height), p.border_subtle);
        }
        let now = self.now();
        let floor = r.bottom();
        let line = |n: usize| -> Vec<Point> {
            now.iter()
                .enumerate()
                .map(|(i, v)| {
                    let x = r.x + r.width * i as f32 / (BINS - 1) as f32;
                    Point::new(x, floor - (r.height - s.s2) * v[n])
                })
                .collect()
        };
        let colors = [p.danger, p.success, p.info];
        let order = [
            (3, p.muted, 0.35),
            (0, colors[0], 0.34),
            (1, colors[1], 0.3),
            (2, colors[2], 0.38),
        ];
        for (n, color, faint) in order {
            let top = line(n);
            let mut area = top.clone();
            area.extend([Point::new(r.right(), floor), Point::new(r.x, floor)]);
            c.fill_polygon(&area, color.with_alpha(faint));
            trace(c, &top, 1., color.with_alpha(0.9));
        }
        for (n, lost) in self.lost.into_iter().enumerate() {
            let side = s.s2;
            let y = r.y + s.s1_5;
            let x = if n == 0 {
                r.x + s.s1_5
            } else {
                r.right() - s.s1_5
            };
            let d = if n == 0 { side } else { -side };
            let mark = [
                Point::new(x, y),
                Point::new(x + d, y),
                Point::new(x, y + side),
            ];
            let ink = if lost > 0.005 { p.warning } else { p.border };
            c.fill_polygon(&mark, ink);
        }
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.way.value() < 1.
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut response = EventResponse::IGNORED;
        if let (Event::Tick { dt_ms }, true) = (e, self.wants_tick()) {
            self.way.set_target(1., &ctx.theme.motion);
            self.way.advance(*dt_ms, &ctx.theme.motion);
            response.needs_repaint = true;
            response.request_tick = self.wants_tick();
        }
        response
    }
}
