//! Tools for making things: what a person does with each of them, and a film studio made from them.
#[allow(dead_code)]
#[path = "../examples/gallery/craft.rs"]
mod craft;
mod kit;
#[allow(dead_code)]
#[path = "../examples/gallery/stage.rs"]
mod stage;
use craft::{SAMPLES, studio::Studio};
use kit::*;
use rusty_gui::{AccessAction, LayoutNode, input::PointerInfo, prelude::*, scene::ImageData};
use stage::Screen;
use std::{sync::Arc, time::Instant};

const SHIFT: Modifiers = Modifiers {
    shift: true,
    ctrl: false,
    alt: false,
    meta: false,
};

fn starts<'a>(n: &'a LayoutNode, name: &str) -> Option<&'a LayoutNode> {
    let said = n.semantics.as_ref().and_then(|s| s.name.as_deref());
    if said.unwrap_or(&n.label).starts_with(name) {
        return Some(n);
    }
    n.children.iter().find_map(|c| starts(c, name))
}
/// The control of a tool that has the name of the whole tool.
fn inner<T: Widget>(h: &mut Host<T>, name: &str) -> LayoutNode {
    let root = h.layout();
    let own = root.children.iter().find_map(|n| find(n, name));
    own.expect("a control").clone()
}
/// Presses something that may lie farther down on its page.
fn act<T: Widget>(h: &mut Host<T>, name: &str) {
    let root = h.layout();
    let id = find(&root, name).unwrap_or_else(|| panic!("no {name}")).id;
    h.perform_accessibility_action(id, &AccessAction::Press);
    h.layout();
}
/// Where something lies whose name begins like this.
fn on<T: Widget>(h: &mut Host<T>, name: &str) -> Rect {
    let root = h.layout();
    let Some(node) = find(&root, name).or_else(|| starts(&root, name)) else {
        panic!("nothing is called {name}")
    };
    node.bounds
}
fn tap<T: Widget>(h: &mut Host<T>, name: &str) {
    let at = on(h, name).center();
    click(h, at);
    h.layout();
}
fn press<T: Widget>(h: &mut Host<T>, k: Key) {
    h.dispatch(&key(k));
    h.layout();
}
fn pull<T: Widget>(h: &mut Host<T>, name: &str, x: f32, y: f32) {
    let from = on(h, name).center();
    drag(h, from, Point::new(from.x + x, from.y + y));
    h.layout();
}
fn say<T: Widget>(h: &mut Host<T>, text: &str) {
    h.dispatch(&Event::TextInput(text.into()));
    h.layout();
}
fn count(n: &LayoutNode) -> usize {
    1 + n.children.iter().map(count).sum::<usize>()
}

#[test]
fn every_tool_and_page_passes_the_probe_in_every_setting() {
    std::thread::scope(|s| {
        for samples in SAMPLES.chunks(4) {
            s.spawn(move || {
                for (_, make) in samples {
                    audit(360, 1100, make);
                    audit(1000, 900, make);
                }
            });
        }
    });
}

// -------------------------------------------------------------- VideoTimeline

fn shots() -> VideoTimeline {
    let clip = |id: &str, start: f64| {
        TimelineClip::new(id, id.to_uppercase(), start, 4.).with_source(2., 10.)
    };
    VideoTimeline::new([TimelineTrack::new(
        "Film",
        TrackKind::Picture,
        [clip("a", 0.), clip("b", 4.), clip("c", 10.)],
    )])
}
fn clips(t: &VideoTimeline) -> Vec<(String, f64, f64, f64)> {
    let all = t.tracks()[0].clips().iter();
    all.map(|c| (c.id().to_owned(), c.start(), c.length(), c.from()))
        .collect()
}
#[test]
fn a_clip_is_cut_in_two_and_the_second_half_goes_on_where_the_first_ends() {
    let mut h = still(shots(), 900, 400);
    h.widget.set_position(5.);
    tap(&mut h, "Split at the line");
    let all = clips(&h.widget);
    assert_eq!(all[1], ("b".into(), 4., 1., 2.));
    assert_eq!(all[2], ("b-2".into(), 5., 3., 3.));
    assert_eq!(h.widget.tracks()[0].clips()[2].origin(), "b");
    tap(&mut h, "Undo");
    assert_eq!(clips(&h.widget).len(), 3);
}
#[test]
fn a_clip_is_trimmed_no_longer_than_its_recording_and_never_over_its_neighbor() {
    let mut h = still(shots(), 900, 400);
    h.widget.choose(Some("c"));
    // The recording has ten seconds, two are before the clip.
    pull(&mut h, "End of C", 600., 0.);
    let c = clips(&h.widget)[2].clone();
    assert!((c.2 - 8.).abs() < 0.05, "{c:?}");
    pull(&mut h, "Start of C", -600., 0.);
    let c = clips(&h.widget)[2].clone();
    assert!((c.1 - 8.).abs() < 0.05 && c.3.abs() < 0.05, "{c:?}");
    h.widget.choose(Some("a"));
    pull(&mut h, "End of A", 300., 0.);
    let a = clips(&h.widget)[0].clone();
    assert!(
        a.1 + a.2 <= 4.001,
        "it stops where the next one begins: {a:?}"
    );
}
#[test]
fn a_clip_is_moved_with_the_mouse_and_with_the_keyboard_alone() {
    let mut h = still(shots(), 900, 400);
    pull(&mut h, "C, ", 80., 0.);
    let moved = clips(&h.widget)[2].1;
    assert!(moved > 10.5, "{moved}");
    let mut changes = std::iter::from_fn(|| h.widget.take_change());
    assert!(changes.any(|c| c == TimelineChange::Edited));
    h.dispatch(&chord(Key::ArrowRight, SHIFT));
    assert!(clips(&h.widget)[2].1 > moved);
    press(&mut h, Key::Delete);
    assert_eq!(clips(&h.widget).len(), 2);
}
/// The whole hour is worked on in less time than a frame takes to be noticed.
#[test]
fn an_hour_of_film_only_costs_what_is_in_sight() {
    let mut h = still(craft::hour(), 1000, 400);
    let whole = h.layout();
    assert!(count(&whole) < 500, "{} nodes", count(&whole));
    for _ in 0..14 {
        tap(&mut h, "Zoom in");
    }
    let near = count(&h.layout());
    assert!(near < 60, "{near} nodes for a few seconds");
    let from = Instant::now();
    for i in 0..10 {
        h.widget.set_position(f64::from(i) * 300.);
        h.layout();
    }
    assert!(from.elapsed().as_secs() < 3, "{:?}", from.elapsed());
}

// ------------------------------------------------------------------ MixerDesk

#[test]
fn a_channel_is_heard_as_its_fader_mute_and_solo_say() {
    let mut h = still(
        MixerDesk::new(["Voice", "Piano"].map(MixerChannel::new)),
        500,
        500,
    );
    assert_eq!(h.widget.gains(0), h.widget.gains(1));
    tap(&mut h, "Mute Voice");
    assert_eq!(h.widget.gains(0), [0.; 2]);
    tap(&mut h, "Mute Voice");
    tap(&mut h, "Solo Voice");
    assert_eq!(h.widget.gains(1), [0.; 2]);
    let loud = h.widget.gains(0)[0];
    pull(&mut h, "Level of Voice", 0., 60.);
    assert!(h.widget.gains(0)[0] < loud, "down is quieter");
    assert_eq!(h.widget.take_change(), Some(0));
    let level = h.widget.channels()[0].level();
    press(&mut h, Key::ArrowUp);
    assert!(h.widget.channels()[0].level() > level);
}

// ------------------------------------------------------------------ PianoRoll

#[test]
fn notes_are_written_moved_and_heard_in_time() {
    let roll = PianoRoll::new([RollNote::new(60, 0., 1.), RollNote::new(64, 1., 1.)]);
    let mut h = still(roll.with_tempo(60.), 800, 500);
    tap(&mut h, "Add note");
    assert_eq!(h.widget.notes().count(), 3);
    tap(&mut h, "Undo");
    assert_eq!(h.widget.notes().count(), 2);
    pull(&mut h, "E4, ", 0., -40.);
    assert!(h.widget.notes().any(|n| n.pitch > 64), "higher on the page");
    let before: Vec<_> = h.widget.notes().copied().collect();
    h.dispatch(&chord(Key::ArrowDown, SHIFT));
    let after: Vec<_> = h.widget.notes().copied().collect();
    assert_ne!(before, after, "the keyboard moves it as well");
    h.widget.set_position(0.);
    h.widget.set_playing(true);
    let mut heard = Vec::new();
    for _ in 0..12 {
        wait(&mut h, 160.);
        heard.extend(h.widget.take_started().iter().map(|n| n.start));
    }
    assert_eq!(heard, [0., 1.], "each once, in its order");
}
#[test]
fn a_thousand_notes_only_cost_what_is_in_sight() {
    let notes = (0..1000).map(|i| RollNote::new(48 + (i % 24) as u8, f64::from(i) * 0.5, 0.5));
    let mut h = still(PianoRoll::new(notes), 900, 600);
    let nodes = count(&h.layout());
    assert!(nodes < 160, "{nodes} nodes");
}

// ------------------------------------------------------------------ the photo

fn photo() -> Arc<ImageData> {
    craft::scenes::picture(1, 3., 1.)
}
#[test]
fn a_photo_is_cropped_and_the_original_comes_back() {
    let mut stage = PhotoStage::new(photo());
    stage.set_mode(PhotoMode::Crop);
    let mut h = still(stage, 800, 600);
    pull(&mut h, "Left edge", 90., 0.);
    let frame = h.widget.crop().frame;
    assert!(frame.x > 0.05, "{frame:?}");
    assert!(h.widget.result(None).width() < photo().width());
    tap(&mut h, "Start again");
    assert_eq!(h.widget.crop(), PhotoCrop::default());
    tap(&mut h, "Turn right");
    let turned = h.widget.result(None);
    assert_eq!(
        (turned.width(), turned.height()),
        (photo().height(), photo().width())
    );
}
#[test]
fn a_look_is_a_filter_anybody_can_use() {
    let mean = |p: &ImageData| {
        let sum: u64 = p.rgba().chunks_exact(4).map(|p| u64::from(p[0])).sum();
        sum / u64::from(p.width() * p.height())
    };
    let plain = photo();
    assert_eq!(PhotoLook::default().apply(&plain).rgba(), plain.rgba());
    let light = PhotoLook::default().with(PhotoSetting::Exposure, 0.5);
    assert!(mean(&light.apply(&plain)) > mean(&plain) + 10);
    // The strip changes the look by its ruler and by a key.
    let mut h = still(AdjustStrip::photo(&PhotoLook::default()), 700, 200);
    tap(&mut h, "Contrast");
    let ruler = Point::new(350., 150.);
    drag(&mut h, ruler, Point::new(300., 150.));
    let chosen = h.widget.chosen();
    assert_eq!(h.widget.take_change(), Some(chosen));
    assert!(h.widget.photo_look().get(PhotoSetting::Contrast) > 0.);
}
#[test]
fn a_color_wheel_tints_the_shadows_and_goes_back_to_none() {
    let mut h = still(GradingWheels::new(Grade::default()), 800, 400);
    pull(&mut h, "Shadows", 40., 0.);
    let grade = h.widget.grade();
    assert!(grade.shadows.amount > 0.1 && grade.middle.amount == 0.);
    assert_eq!(h.widget.take_change(), Some(grade));
    let picture = PhotoLook::default().with_grade(grade).apply(&photo());
    assert_ne!(picture.rgba(), photo().rgba());
    tap(&mut h, "Reset Shadows");
    assert_eq!(h.widget.grade(), Grade::default());
}

// ---------------------------------------------------------------- CurveEditor

#[test]
fn a_key_is_added_where_the_line_is_and_pulled_up() {
    let track = CurveTrack::new("Size", [CurveKey::new(0., 0.), CurveKey::new(10., 100.)]);
    let mut h = still(CurveEditor::new(10., [track]), 800, 400);
    h.widget.set_position(5.);
    let before = h.widget.sample(0, 5.);
    tap(&mut h, "Add key");
    assert_eq!(h.widget.tracks()[0].keys().len(), 3);
    assert!(
        (h.widget.sample(0, 5.) - before).abs() < 0.5,
        "the curve stays"
    );
    pull(&mut h, "Size at 5", 0., -50.);
    let now = h.widget.sample(0, 5.);
    assert!(
        now > before + 5.,
        "{before} {now} {:?}",
        h.widget.tracks()[0].keys()
    );
    tap(&mut h, "Remove key");
    assert_eq!(h.widget.tracks()[0].keys().len(), 2);
}

// ------------------------------------------------------------------- NodeFlow

fn steps() -> NodeFlow {
    NodeFlow::new([
        FlowNode::new("a", "Ask", Point::new(0., 0.)),
        FlowNode::new("b", "Look", Point::new(260., 0.)),
        FlowNode::new("c", "Tell", Point::new(520., 0.)),
    ])
}
#[test]
fn two_steps_are_joined_by_a_line_but_never_in_a_circle() {
    let mut h = still(steps(), 1000, 500);
    let (from, to) = (
        on(&mut h, "Out of Ask").center(),
        on(&mut h, "Into Look").center(),
    );
    drag(&mut h, from, to);
    assert_eq!(h.widget.wires(), [FlowWire::new("a", "b")]);
    let mut changes = std::iter::from_fn(|| h.widget.take_change());
    assert!(changes.any(|c| c == FlowChange::Edited));
    assert!(h.widget.connect(FlowWire::new("b", "c")));
    assert!(
        !h.widget.connect(FlowWire::new("c", "a")),
        "it would run for ever"
    );
    // A step takes its lines along when it goes.
    h.widget.choose(Some("b"));
    tap(&mut h, "Remove");
    assert!(h.widget.wires().is_empty() && h.widget.nodes().len() == 2);
}

// ------------------------------------------------------------------ SketchPad

#[test]
fn a_pen_says_how_hard_it_presses_and_a_hidden_layer_takes_no_ink() {
    let mut h = still(SketchPad::new(400., 300.), 700, 600);
    let paper = inner(&mut h, "Drawing").bounds;
    let o = paper.center();
    let pen = |p: f32| PointerInfo::now().with_pressure(p);
    h.dispatch_pointer(&down(o), pen(0.2));
    for i in 1..12 {
        let at = Point::new(o.x + i as f32 * 8., o.y);
        h.dispatch_pointer(&Event::PointerMove(at), pen(0.2 + i as f32 * 0.06));
    }
    h.dispatch_pointer(&up(Point::new(o.x + 90., o.y)), pen(0.));
    let layer = h.widget.layers()[0].clone();
    let stroke = layer.strokes().next().expect("a line").clone();
    let force: Vec<f32> = stroke.points.iter().filter_map(|p| p.1).collect();
    assert!(
        force.len() > 5 && force[force.len() - 2] > force[0],
        "{force:?}"
    );
    assert!(h.widget.take_change());
    let ink = |p: &ImageData| p.rgba().chunks_exact(4).filter(|p| p[0] < 120).count();
    assert!(ink(&h.widget.picture(1.)) > 50);
    tap(&mut h, "Undo");
    assert_eq!(ink(&h.widget.picture(1.)), 0);
}

// --------------------------------------------------------------- StickerMaker

#[test]
fn a_sticker_gets_its_words_and_shape_and_is_exported_with_nothing_around_it() {
    let mut h = still(StickerMaker::new(Sticker::default()), 800, 600);
    tap(&mut h, "Words above");
    for letter in ["O", "L", "D"] {
        say(&mut h, letter);
    }
    assert_eq!(h.widget.sticker().top, "OLD");
    tap(&mut h, "Heart");
    assert_eq!(h.widget.sticker().shape, StickerShape::Heart);
    tap(&mut h, "Undo");
    assert_eq!(h.widget.sticker().shape, StickerShape::Circle);
    tap(&mut h, "Undo");
    assert_eq!(h.widget.sticker().top, "", "a word is one step");
    let picture = h.widget.sticker().picture(200);
    assert_eq!(picture.rgba()[3], 0, "the corner is clear");
    let middle = (100 * 200 + 100) * 4 + 3;
    assert_eq!(picture.rgba()[middle], 255);
}

// --------------------------------------------------------------- PotteryWheel

#[test]
fn clay_gets_higher_where_it_is_pressed_in_and_hard_in_the_oven() {
    let mut h = still(PotteryWheel::new(Pot::new(PotStart::Clay)), 700, 600);
    let before = h.widget.pot().clone();
    let r = inner(&mut h, "Pot on the wheel").bounds;
    let from = Point::new(r.right() - 22., r.center().y);
    h.dispatch(&down(from));
    for i in 1..=10 {
        h.dispatch(&Event::PointerMove(Point::new(
            from.x - i as f32 * 4.,
            from.y,
        )));
        wait(&mut h, 80.);
    }
    h.dispatch(&up(Point::new(from.x - 40., from.y)));
    let pressed = h.widget.pot().clone();
    assert!(pressed.height() > before.height(), "the clay goes up");
    assert!(h.widget.take_change());
    tap(&mut h, "Undo");
    assert_eq!(h.widget.pot(), &before);
    // The same without a mouse.
    let id = inner(&mut h, "Pot on the wheel").id;
    h.perform_accessibility_action(id, &AccessAction::Focus);
    for _ in 0..4 {
        press(&mut h, Key::ArrowLeft);
    }
    assert!(h.widget.pot().height() > before.height());
    tap(&mut h, "Fire it");
    assert!(h.widget.pot().is_fired());
    let hard = h.widget.pot().clone();
    press(&mut h, Key::ArrowLeft);
    drag(&mut h, from, Point::new(from.x - 60., from.y));
    assert_eq!(h.widget.pot(), &hard, "nothing bends it any more");
}
#[test]
fn the_wheel_stands_still_when_less_motion_is_asked_for() {
    let mut h = still(craft::pottery(), 700, 600);
    let before = h.render().data.clone();
    wait(&mut h, 600.);
    assert!(h.render().data == before);
}

// ------------------------------------------------------------ the film studio

/// Cuts, colors, stickers and sound meet in one picture.
fn makes_a_film(w: u32, compact: bool) {
    use rusty_gui::platform::headless::HeadlessHost;
    let mut light = theme(false);
    light.motion.reduced = true;
    let app = Screen(Studio::new(), 800.);
    let mut h = HeadlessHost::new(app, light, w, 800, 2., compact);
    h.layout();
    let look = |h: &mut Host<Screen<Studio>>| {
        let r = on(h, "Preview");
        let all = h.render();
        let at = |x: f32, y: f32| {
            let (x, y) = ((r.x + r.width * x) * 2., (r.y + r.height * y) * 2.);
            let i = (y as usize * all.width as usize + x as usize) * 4;
            [all.data[i], all.data[i + 1], all.data[i + 2]]
        };
        // The sky, and the edge of the sticker.
        [at(0.12, 0.1), at(0.63, 0.13)]
    };
    let first = look(&mut h);
    tap(&mut h, "Sticker");
    act(&mut h, "Colors 2");
    let second = look(&mut h);
    assert_eq!(first[0], second[0]);
    assert_ne!(
        first[1], second[1],
        "the sticker in the film has the new colors"
    );
    tap(&mut h, "Color");
    act(&mut h, "Exposure");
    for _ in 0..10 {
        press(&mut h, Key::ArrowRight);
    }
    let third = look(&mut h);
    assert_ne!(second[0], third[0], "the film gets lighter");
    if compact {
        tap(&mut h, "Cut");
    }
    let from = h.widget.0.position();
    tap(&mut h, "Play");
    assert!(h.widget.0.is_playing());
    wait(&mut h, 500.);
    assert!(h.widget.0.position() > from + 0.4);
    tap(&mut h, "Pause");
    let stopped = h.widget.0.position();
    wait(&mut h, 200.);
    assert_eq!(h.widget.0.position(), stopped);
    evidence(&mut h, &format!("film-{w}"));
}
#[test]
fn a_film_is_made_on_a_phone() {
    makes_a_film(390, true);
}
#[test]
fn a_film_is_made_on_a_desktop() {
    makes_a_film(1100, false);
}
