//! Tools for making things, each with something on it to begin with.
use super::stage::{Parts, Screen, Stage};
use rusty_gui::prelude::*;
#[path = "craft/scenes.rs"]
pub mod scenes;
#[path = "craft/film.rs"]
pub mod studio;
use scenes::{LONG, loud, picture, strip};

/// Four shots, two titles and two sounds.
pub fn film() -> VideoTimeline {
    let shot = |id: &str, name: &str, film: usize, from: f64, start: f64, length: f64| {
        TimelineClip::new(id, name, start, length)
            .with_source(from, f64::from(LONG))
            .with_pictures(strip(film))
            .with_color(film)
    };
    let sound = |id: &str, name: &str, seed: usize, start: f64, length: f64, whole: f32| {
        TimelineClip::new(id, name, start, length)
            .with_source(0., f64::from(whole))
            .with_peaks(loud(seed, whole))
    };
    let mut film = VideoTimeline::new([
        TimelineTrack::new(
            "Titles",
            TrackKind::Words,
            [
                TimelineClip::new("t1", "Going north", 0.8, 3.2),
                TimelineClip::new("t2", "Stay a while", 15.5, 3.5),
            ],
        ),
        TimelineTrack::new(
            "Film",
            TrackKind::Picture,
            [
                shot("a", "Evening boat", 0, 1., 0., 5.2),
                shot("b", "Over the bridge", 1, 2., 5.2, 4.8),
                shot("c", "Balloons", 2, 0., 10., 4.6),
                shot("d", "Northern lights", 3, 0., 14.6, 6.4),
            ],
        ),
        TimelineTrack::new(
            "Music",
            TrackKind::Sound,
            [sound("m", "Low Tide", 3, 0., 21., 24.)],
        ),
        TimelineTrack::new(
            "Sounds",
            TrackKind::Sound,
            [
                sound("s1", "Waves", 8, 0.4, 4.2, 6.),
                sound("s2", "Train", 5, 5.6, 3.8, 5.),
            ],
        ),
    ]);
    film.choose(Some("b"));
    film.set_position(7.4);
    film
}
/// An hour of film: nine hundred cuts and as many sounds.
pub fn hour() -> VideoTimeline {
    let names = ["Boat", "Bridge", "Balloons", "Lights", "Town"];
    let cut = |i: usize| {
        let film = i * 7 % 5;
        TimelineClip::new(format!("c{i}"), names[film], i as f64 * 4., 4.)
            .with_source(f64::from((i % 7) as u32), f64::from(LONG))
            .with_pictures(strip(film))
            .with_color(film)
    };
    let peaks = std::sync::Arc::new(loud(4, 60.));
    let sound = |i: usize| {
        TimelineClip::new(format!("s{i}"), "Music", i as f64 * 60., 58.)
            .with_source(0., 60.)
            .with_peaks(peaks.clone())
    };
    VideoTimeline::new([
        TimelineTrack::new("Film", TrackKind::Picture, (0..900).map(cut)),
        TimelineTrack::new("Music", TrackKind::Sound, (0..60).map(sound)),
    ])
}

/// One widget, and how long it has run.
pub struct Run<W>(pub W, pub f32);
impl<W: Widget> Parts for Run<W> {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.0]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.0]
    }
}
/// Meters that move as if the desk played.
fn mix_plays(run: &mut Run<MixerDesk>, ms: f32) -> bool {
    run.1 += ms;
    let s = run.1 / 1000.;
    let desk = &mut run.0;
    let count = desk.channels().len();
    let mut all: Vec<[f32; 2]> = Vec::new();
    let mut sum = [0_f32; 2];
    for i in 0..count {
        let n = i as f32;
        let beat = 1. - (s * (1. + (i % 3) as f32 * 0.5) + n * 0.17).fract();
        let v = (0.16 + 0.5 * beat.powi(3)) * (0.75 + 0.25 * (s * 0.9 + n).sin());
        let gains = desk.gains(i);
        all.push([v * gains[0], v * gains[1] * 0.94]);
        for (sum, g) in sum.iter_mut().zip(gains) {
            *sum += (v * g).powi(2);
        }
    }
    all.push(sum.map(|v| v.sqrt() * 0.8));
    desk.set_levels(&all);
    true
}
pub fn desk() -> MixerDesk {
    MixerDesk::new([
        MixerChannel::new("Voice").with_level(-2.),
        MixerChannel::new("Piano").with_level(-6.5).with_pan(-0.35),
        MixerChannel::new("Guitar").with_level(-9.).with_pan(0.4),
        MixerChannel::new("Strings").with_level(-14.).with_pan(-0.6),
        MixerChannel::new("Bass").with_level(-5.),
        MixerChannel::new("Drums").with_level(-3.),
        MixerChannel::new("Choir")
            .with_level(-18.)
            .with_pan(0.7)
            .with_mute(true),
    ])
}
pub fn mix() -> Stage<Run<MixerDesk>> {
    let mut run = Run(desk(), 0.);
    for _ in 0..6 {
        mix_plays(&mut run, 90.);
    }
    Stage::new(run, mix_plays, |_| true)
}

pub fn tune() -> PianoRoll {
    let chords: [(f64, [u8; 2]); 4] = [
        (0., [57, 60]),
        (4., [53, 57]),
        (8., [55, 60]),
        (12., [55, 59]),
    ];
    let song = [
        (0., 0.5, 69),
        (0.5, 0.5, 67),
        (1., 1., 64),
        (2.5, 0.5, 64),
        (3., 1., 67),
        (4., 1.5, 65),
        (5.5, 0.5, 64),
        (6., 1.5, 60),
        (8., 0.5, 67),
        (8.5, 0.5, 69),
        (9., 1., 67),
        (10.5, 0.5, 64),
        (11., 1., 67),
        (12., 2., 62),
        (14.5, 0.5, 64),
        (15., 1., 65),
    ];
    let low = chords
        .into_iter()
        .flat_map(|(at, keys)| keys.map(|k| RollNote::new(k, at, 3.5).with_strength(0.45)));
    let high = song.into_iter().enumerate().map(|(i, (at, long, key))| {
        RollNote::new(key, at, long).with_strength(0.6 + 0.35 * ((i * 5 % 4) as f32 / 3.))
    });
    let mut roll = PianoRoll::new(low.chain(high))
        .with_rows(18)
        .with_scale(9, [0, 2, 3, 5, 7, 8, 10])
        .with_tempo(84.);
    roll.set_position(3.2);
    roll
}

fn photo_look() -> PhotoLook {
    PhotoLook::default()
        .with(PhotoSetting::Exposure, 0.12)
        .with(PhotoSetting::Contrast, 0.24)
        .with(PhotoSetting::Warmth, 0.36)
        .with(PhotoSetting::Shadows, 0.2)
        .with(PhotoSetting::Vignette, 0.3)
}
fn photo_in(mode: PhotoMode) -> PhotoStage {
    let mut stage = PhotoStage::new(picture(1, 5.2, 2.)).with_height(320.);
    stage.set_look(photo_look());
    stage.set_mode(mode);
    stage
}
pub fn crop() -> PhotoStage {
    let mut stage = photo_in(PhotoMode::Crop);
    stage.set_crop(PhotoCrop {
        straighten: -4.5,
        frame: Rect::new(0.12, 0.06, 0.62, 0.86),
        ..PhotoCrop::default()
    });
    stage
}
pub fn compare() -> PhotoStage {
    photo_in(PhotoMode::Compare)
}
pub fn adjust() -> AdjustStrip {
    let mut strip = AdjustStrip::photo(&photo_look());
    strip.choose(4);
    strip
}
pub fn tones() -> ToneHistogram {
    ToneHistogram::new(&picture(0, 3., 1.))
}
pub fn wheels() -> GradingWheels {
    GradingWheels::new(Grade {
        shadows: GradeTone::new(214., 0.46).with_level(-0.12),
        middle: GradeTone::default(),
        lights: GradeTone::new(38., 0.38).with_level(0.1),
    })
}

/// How a sticker comes into the picture and leaves it.
pub fn moves() -> CurveEditor {
    let key = CurveKey::new;
    let tracks = [
        CurveTrack::new(
            "Across",
            [key(0., -20.), key(1.6, 62.), key(4.4, 66.), key(6., 120.)],
        )
        .with_range(-20., 120.)
        .with_color(0),
        CurveTrack::new(
            "Down",
            [key(0., 80.), key(1.6, 34.), key(4.4, 36.), key(6., 12.)],
        )
        .with_range(0., 100.)
        .with_color(1),
        CurveTrack::new(
            "Size",
            [key(0., 20.), key(1.9, 100.), key(4.2, 92.), key(6., 40.)],
        )
        .with_range(0., 130.)
        .with_color(2),
    ];
    let mut editor = CurveEditor::new(6., tracks)
        .with_height(300.)
        .with_grid(0.1);
    editor.set_position(2.6);
    editor.choose_key(Some(1));
    editor
}
/// What happens when somebody orders something.
pub fn flow() -> NodeFlow {
    let node = |id: &str, title: &str, x: f32, y: f32, icon: IconName, color: usize| {
        FlowNode::new(id, title, Point::new(x, y))
            .with_icon(icon)
            .with_color(color)
    };
    let mut flow = NodeFlow::new([
        node("order", "New order", 0., 90., IconName::Inbox, 0)
            .with_text("From the shop")
            .with_inputs::<&str>([])
            .with_outputs(["Order"]),
        node("stock", "In stock?", 240., 70., IconName::Search, 1)
            .with_text("Looks on the shelf")
            .with_inputs(["Order"])
            .with_outputs(["Yes", "No"]),
        node("pack", "Pack it", 490., 0., IconName::Check, 2)
            .with_text("A slip is printed")
            .with_inputs(["Order"])
            .with_outputs(["Done"]),
        node("buy", "Order more", 490., 180., IconName::Refresh, 3)
            .with_text("Asks the supplier")
            .with_inputs(["Order"])
            .with_outputs(["Day"]),
        node("mail", "Write to them", 750., 80., IconName::Send, 4)
            .with_text("When it will arrive")
            .with_inputs(["Sent", "Later"])
            .with_outputs::<&str>([]),
    ])
    .with_wires([
        FlowWire::new("order", "stock"),
        FlowWire::new("stock", "pack"),
        FlowWire::new("stock", "buy").with_ends(1, 0),
        FlowWire::new("pack", "mail"),
        FlowWire::new("buy", "mail").with_ends(0, 1),
    ])
    .with_height(340.)
    .with_page_scrolling(true);
    flow.choose(Some("stock"));
    flow.set_running(true);
    flow
}
/// A whale on two layers: broad color below, ink above.
pub fn drawing() -> SketchPad {
    use rusty_gui::{Oklch, svg::parse_path_data};
    let ink = |l: f32, c: f32, h: f32| Color::from_oklch(Oklch::new(l, c, h));
    let line = |brush: SketchBrush, color: Color, size: f32, path: &str| {
        let way = parse_path_data(path).flatten(0.4);
        let points = way.first().map(|w| w.points.clone()).unwrap_or_default();
        let last = points.len().max(2) as f32 - 1.;
        // The hand presses in the middle of a line.
        let force = |i: usize| {
            0.25 + 0.6
                * (i as f32 / last * std::f32::consts::PI)
                    .sin()
                    .max(0.)
                    .sqrt()
        };
        SketchStroke {
            brush,
            color,
            size,
            points: (points.iter().enumerate())
                .map(|(i, p)| (*p, Some(force(i))))
                .collect(),
        }
    };
    use SketchBrush::{Marker, Pen, Pencil};
    let (sea, deep, sun, night) = (
        ink(0.8, 0.09, 215.),
        ink(0.55, 0.12, 250.),
        ink(0.82, 0.15, 75.),
        ink(0.28, 0.05, 265.),
    );
    let color = [
        line(Marker, sun, 74., "M618 118C622 114 628 114 632 118"),
        line(
            Marker,
            sea,
            58.,
            "M196 300C260 236 380 226 470 262C520 284 560 300 596 290",
        ),
        line(Marker, sea, 58., "M190 338C270 300 400 296 500 318"),
        line(Marker, sea, 46., "M622 262C640 240 660 224 690 216"),
        line(Marker, deep, 20., "M212 384C290 412 400 410 480 376"),
        line(
            Marker,
            deep,
            26.,
            "M60 470C140 446 200 492 290 468S430 448 520 470S670 490 760 462",
        ),
        line(
            Marker,
            deep,
            26.,
            "M110 520C200 500 270 540 360 518S540 506 700 522",
        ),
    ];
    let pen = |size: f32, path: &str| line(Pen, night, size, path);
    let lines = [
        pen(
            9.,
            "M158 356C140 270 246 208 366 210C486 212 540 268 604 268C616 268 624 262 628 250",
        ),
        pen(
            8.,
            "M628 250C600 234 588 206 592 176C616 178 640 194 650 218C664 196 690 184 716 188C716 220 690 250 660 262",
        ),
        pen(
            9.,
            "M660 262C640 330 560 402 430 410C320 418 180 416 158 356",
        ),
        pen(6., "M160 352C210 372 270 372 316 350"),
        pen(
            7.,
            "M356 366C362 402 392 432 430 440C434 410 424 384 404 366",
        ),
        pen(20., "M264 313C264 314 265 315 266 315"),
        pen(5., "M248 296C256 288 270 288 278 296"),
        pen(
            6.,
            "M330 204C330 170 322 146 300 130C286 122 272 128 268 140",
        ),
        pen(
            6.,
            "M334 204C334 168 344 144 366 132C382 126 394 134 396 146",
        ),
        line(Pencil, night, 3., "M196 384C226 394 256 398 286 398"),
        line(Pencil, night, 3., "M204 372C236 382 268 384 300 382"),
        line(Pencil, night, 3., "M470 236C500 246 530 262 556 276"),
        line(Pencil, night, 3., "M450 252C480 262 508 276 530 288"),
        pen(
            5.,
            "M118 150C132 138 146 138 156 152C168 138 184 138 196 148",
        ),
        pen(
            4.,
            "M210 108C220 100 230 100 236 110C244 100 256 100 264 106",
        ),
        pen(
            6.,
            "M52 458C130 432 206 484 292 456S436 436 524 458S676 478 768 450",
        ),
    ];
    let mut pad = SketchPad::new(800., 560.)
        .with_paper(ink(0.985, 0.012, 85.))
        .with_layers([
            SketchLayer::new("Color", color),
            SketchLayer::new("Lines", lines),
        ])
        .with_height(420.)
        .with_open_layers(true);
    pad.set_brush(SketchBrush::Pen);
    pad
}
pub fn badge() -> Sticker {
    Sticker {
        shape: StickerShape::Seal,
        sign: StickerSign::Peaks,
        top: "NORTH BY RAIL".into(),
        bottom: "FILM CLUB".into(),
        ..Sticker::default()
    }
}
pub fn sticker() -> StickerMaker {
    StickerMaker::new(badge())
}
/// A vase that turns, with three bands of glaze.
pub fn pottery() -> PotteryWheel {
    let pot = Pot::new(PotStart::Vase)
        .with_glaze(0.68, 1., 2)
        .with_glaze(0.42, 0.5, 4)
        .with_glaze(0.2, 0.27, 1);
    PotteryWheel::new(pot.with_fired(true)).with_height(400.)
}
/// Wet clay, ready for a hand.
pub fn clay() -> PotteryWheel {
    PotteryWheel::new(Pot::new(PotStart::Belly)).with_height(400.)
}

fn studio_at(page: usize) -> Screen<studio::Studio> {
    Screen(studio::Studio::new().at_page(page), 800.)
}

type Make = fn() -> Box<dyn Widget>;
/// All of them, for the example and the tests.
pub const SAMPLES: [(&str, Make); 20] = [
    ("pottery-clay", || Box::new(clay())),
    ("video-timeline", || Box::new(film())),
    ("mixer-desk", || Box::new(mix())),
    ("piano-roll", || Box::new(tune())),
    ("photo-crop", || Box::new(crop())),
    ("photo-compare", || Box::new(compare())),
    ("adjust-strip", || Box::new(adjust())),
    ("tone-histogram", || Box::new(tones())),
    ("grading-wheels", || Box::new(wheels())),
    ("sketch-pad", || Box::new(drawing())),
    ("node-flow", || Box::new(flow())),
    ("curve-editor", || Box::new(moves())),
    ("sticker-maker", || Box::new(sticker())),
    ("pottery-wheel", || Box::new(pottery())),
    ("video-hour", || Box::new(hour())),
    ("film-studio", || Box::new(studio_at(0))),
    ("film-color", || Box::new(studio_at(1))),
    ("film-sticker", || Box::new(studio_at(2))),
    ("film-motion", || Box::new(studio_at(3))),
    ("film-sound", || Box::new(studio_at(4))),
];
/// The first ones have a panel each in the gallery.
#[allow(dead_code)]
pub const MAIN: usize = 13;
/// These have a picture in the guide.
#[allow(dead_code)]
pub const SHOTS: usize = 14;
/// The app has a page of its own.
#[allow(dead_code)]
pub const APP: [(&str, Make); 1] = [SAMPLES[15]];
