//! The media player as a person uses it, over a film that plays when the test says so.
use rusty_gui::{
    files::PickedFile,
    image::ImageData,
    media::{Captions, Playback, Player, PlayerCommand, PlayerStage, PlayerStatus},
    platform::headless::HeadlessHost,
    *,
};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

const fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

struct Film {
    status: PlayerStatus,
    picture: Option<Arc<ImageData>>,
    told: Vec<PlayerCommand>,
}
#[derive(Clone)]
struct Fake(Rc<RefCell<Film>>);
impl Fake {
    fn with(stage: PlayerStage, size: Option<(u32, u32)>) -> Self {
        let color = Theme::default_dark().palette.accent;
        Self(Rc::new(RefCell::new(Film {
            status: PlayerStatus {
                stage,
                length: Some(secs(200)),
                size,
                ..PlayerStatus::default()
            },
            picture: size.map(|(w, h)| Arc::new(ImageData::from_solid(w, h, color))),
            told: vec![],
        })))
    }
    fn film() -> Self {
        Self::with(PlayerStage::Paused, Some((320, 180)))
    }
    fn told(&self) -> Vec<PlayerCommand> {
        std::mem::take(&mut self.0.borrow_mut().told)
    }
    fn set(&self, change: impl FnOnce(&mut PlayerStatus)) {
        change(&mut self.0.borrow_mut().status);
    }
}
impl Playback for Fake {
    fn command(&mut self, command: PlayerCommand) {
        let mut film = self.0.borrow_mut();
        film.told.push(command);
        match command {
            PlayerCommand::Play => film.status.stage = PlayerStage::Playing,
            PlayerCommand::Pause => film.status.stage = PlayerStage::Paused,
            PlayerCommand::Seek(to) => film.status.at = to,
            _ => {}
        }
    }
    fn status(&mut self) -> PlayerStatus {
        self.0.borrow().status.clone()
    }
    fn picture(&mut self) -> Option<Arc<ImageData>> {
        self.0.borrow().picture.clone()
    }
}

type Host = HeadlessHost<MediaPlayer>;
fn mount(player: MediaPlayer, theme: Theme, w: u32, h: u32, compact: bool) -> Host {
    let mut h = HeadlessHost::new(player, theme, w, h, 2., compact).with_padding(Insets::ZERO);
    h.focused = Some(h.widget.id());
    h.layout();
    h
}
fn desktop(film: &Fake) -> Host {
    let player = MediaPlayer::new("Reef", film.clone()).with_full_screen();
    let mut h = mount(player, Theme::default_dark(), 640, 420, false);
    h.dispatch(&Event::Tick { dt_ms: 16. });
    film.told();
    h
}
fn find(n: &LayoutNode, label: &str) -> Option<Rect> {
    if n.label == label {
        return Some(n.bounds);
    }
    n.children.iter().find_map(|c| find(c, label))
}
fn place(h: &mut Host, label: &str) -> Rect {
    let root = h.layout();
    find(&root, label).unwrap_or_else(|| panic!("{label} is not there: {root:#?}"))
}
fn pointer(h: &mut Host, pos: Point, down: bool) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    h.dispatch(&if down {
        Event::PointerDown {
            pos,
            button,
            modifiers,
        }
    } else {
        Event::PointerUp {
            pos,
            button,
            modifiers,
        }
    });
}
fn click(h: &mut Host, label: &str) {
    let at = place(h, label).center();
    pointer(h, at, true);
    pointer(h, at, false);
}
fn key(h: &mut Host, key: Key) {
    h.dispatch(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
        keypad: false,
    });
}

/// A film with old pictures is made ready first, which can take minutes. It says how far it is.
#[test]
fn a_film_that_is_converted_says_how_far_it_is() {
    let film = Fake::with(PlayerStage::Opening, None);
    film.set(|s| (s.length, s.converted) = (None, Some(42)));
    let mut h = desktop(&film);
    let quick = "Video: Reef, opening";
    assert!(find(&h.layout(), quick).is_some(), "not for a moment only");
    h.dispatch(&Event::Tick { dt_ms: 400. });
    let words = "Video: Reef, converting, 42%";
    place(&mut h, words);
    if let Ok(dir) = std::env::var("CONVERTED_PICTURES") {
        std::fs::create_dir_all(&dir).unwrap();
        for (name, theme, w, compact) in [
            ("dark", Theme::default_dark(), 640, false),
            ("light", Theme::default_light(), 640, false),
            ("phone", Theme::default_light(), 390, true),
        ] {
            let mut h = mount(
                MediaPlayer::new("Reef", film.clone()),
                theme,
                w,
                420,
                compact,
            );
            h.dispatch(&Event::Tick { dt_ms: 400. });
            h.dispatch(&Event::Tick { dt_ms: 16. });
            h.render_to_png(format!("{dir}/converted-{name}.png"))
                .unwrap();
        }
    }
    film.set(|s| (s.stage, s.converted, s.size) = (PlayerStage::Paused, None, Some((320, 180))));
    h.dispatch(&Event::Tick { dt_ms: 16. });
    assert!(find(&h.layout(), "Video: Reef").is_some());
}

#[test]
fn every_state_fits_in_every_look_and_width() {
    let failed = PlayerStage::Failed("This computer has no decoder for VP8.".into());
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for (compact, w, h) in [
            (true, 320, 480),
            (true, 390, 300),
            (false, 300, 260),
            (false, 900, 600),
        ] {
            for (stage, size) in [
                (PlayerStage::Opening, None),
                (PlayerStage::Paused, Some((320, 180))),
                (PlayerStage::Playing, Some((180, 320))),
                (PlayerStage::Ended, None),
                (failed.clone(), None),
            ] {
                let film = Fake::with(stage.clone(), size);
                film.set(|s| {
                    s.length = Some(secs(3 * 3600));
                    s.at = secs(3661);
                });
                for full in [false, true] {
                    let mut player = MediaPlayer::new("Reef at noon", film.clone());
                    if full {
                        let words = "00:00.000 --> 9:00:00.000\nSomebody has a lot to say about turtles, and about the reef";
                        player = player
                            .with_full_screen()
                            .with_captions("English", Captions::parse(words));
                        player.show_captions(Some(0));
                    }
                    let mut host = mount(player, theme.clone(), w, h, compact);
                    host.dispatch(&Event::Tick { dt_ms: 500. });
                    let found = host.audit();
                    assert!(
                        found.is_empty(),
                        "{stage:?} {w} {compact} {full}: {found:#?}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_press_on_the_button_or_the_picture_starts_and_stops() {
    let film = Fake::film();
    let mut h = desktop(&film);
    click(&mut h, "Play");
    assert_eq!(film.told(), [PlayerCommand::Play]);
    click(&mut h, "Pause");
    assert_eq!(film.told(), [PlayerCommand::Pause]);
    pointer(&mut h, Point::new(320., 100.), true);
    pointer(&mut h, Point::new(320., 100.), false);
    assert_eq!(film.told(), [PlayerCommand::Play]);
    film.set(|s| s.stage = PlayerStage::Ended);
    h.dispatch(&Event::Tick { dt_ms: 16. });
    assert_eq!(h.widget.take_event(), Some(MediaPlayerEvent::Ended));
    click(&mut h, "Play again");
    assert_eq!(film.told(), [PlayerCommand::Play]);
}

#[test]
fn on_the_whole_screen_of_a_phone_the_controls_go_and_a_touch_brings_them_back() {
    let film = Fake::film();
    let player = MediaPlayer::new("Reef", film.clone()).with_full_screen();
    let mut h = mount(player, Theme::default_dark(), 800, 360, true);
    click(&mut h, "Full screen");
    let event = h.widget.take_event();
    assert_eq!(event, Some(MediaPlayerEvent::FullScreen(true)));
    click(&mut h, "Play");
    film.told();
    let shown = |h: &mut HeadlessHost<MediaPlayer>| find(&h.layout(), "Pause").is_some();
    h.dispatch(&Event::Tick { dt_ms: 2000. });
    assert!(shown(&mut h));
    h.dispatch(&Event::Tick { dt_ms: 2000. });
    assert!(!shown(&mut h), "nobody touched them");
    assert!(h.audit().is_empty(), "{:#?}", h.audit());
    let picture = Point::new(400., 100.);
    for back in [true, false] {
        pointer(&mut h, picture, true);
        pointer(&mut h, picture, false);
        assert_eq!(shown(&mut h), back);
    }
    let stopped = film.told().contains(&PlayerCommand::Pause);
    assert!(!stopped, "it plays on");
    h.widget.pause();
    h.dispatch(&Event::Tick { dt_ms: 16. });
    h.dispatch(&Event::Tick { dt_ms: 5000. });
    assert!(
        find(&h.layout(), "Play").is_some(),
        "a film that stands has them"
    );
}

#[test]
fn the_app_can_start_it_silent_and_at_the_speed_somebody_likes() {
    let film = Fake::film();
    let mut h = desktop(&film);
    h.widget.set_muted(true);
    h.widget.set_speed(1.5);
    let told = [PlayerCommand::Volume(0.), PlayerCommand::Rate(1.5)];
    assert_eq!(film.told(), told);
    assert!(h.widget.is_muted() && h.widget.speed() == 1.5);
}

#[test]
fn the_keyboard_does_everything() {
    let film = Fake::film();
    let mut h = desktop(&film);
    film.set(|s| s.at = secs(60));
    h.dispatch(&Event::Tick { dt_ms: 16. });
    for (k, told) in [
        (Key::Character(' '), PlayerCommand::Play),
        (Key::Character('k'), PlayerCommand::Pause),
        (Key::ArrowRight, PlayerCommand::Seek(secs(65))),
        (Key::ArrowLeft, PlayerCommand::Seek(secs(60))),
        (Key::Character('l'), PlayerCommand::Seek(secs(70))),
        (Key::Character('j'), PlayerCommand::Seek(secs(60))),
        (Key::Home, PlayerCommand::Seek(secs(0))),
        (Key::ArrowLeft, PlayerCommand::Seek(secs(0))),
        (Key::End, PlayerCommand::Seek(secs(200))),
        (Key::ArrowRight, PlayerCommand::Seek(secs(200))),
        (Key::ArrowDown, PlayerCommand::Volume(0.95)),
        (Key::ArrowUp, PlayerCommand::Volume(1.)),
        (Key::Character('m'), PlayerCommand::Volume(0.)),
        (Key::Character('m'), PlayerCommand::Volume(1.)),
        (Key::Character('>'), PlayerCommand::Rate(1.25)),
        (Key::Character('<'), PlayerCommand::Rate(1.)),
        (Key::Character('<'), PlayerCommand::Rate(0.75)),
    ] {
        key(&mut h, k);
        assert_eq!(film.told(), [told], "{k:?}");
    }
    key(&mut h, Key::Character('f'));
    assert_eq!(
        h.widget.take_event(),
        Some(MediaPlayerEvent::FullScreen(true))
    );
    key(&mut h, Key::Escape);
    assert_eq!(
        h.widget.take_event(),
        Some(MediaPlayerEvent::FullScreen(false))
    );
    assert!(film.told().is_empty());
}

#[test]
fn the_line_is_dragged_while_it_stands_still_and_goes_on_after() {
    let film = Fake::film();
    let mut h = desktop(&film);
    h.widget.play();
    film.told();
    let line = place(&mut h, "Position");
    let at = |part: f32| Point::new(line.x + 8. + (line.width - 16.) * part, line.center().y);
    pointer(&mut h, at(0.5), true);
    h.dispatch(&Event::PointerMove(at(0.75)));
    // Far outside is the end, and nothing else is pressed there.
    h.dispatch(&Event::PointerMove(Point::new(2000., 0.)));
    pointer(&mut h, Point::new(2000., 0.), false);
    let told = film.told();
    let seeks: Vec<u64> = told
        .iter()
        .filter_map(|c| match c {
            PlayerCommand::Seek(to) => Some(to.as_secs_f32().round() as u64),
            _ => None,
        })
        .collect();
    assert_eq!(
        (told[0], seeks),
        (PlayerCommand::Pause, vec![100, 150, 200])
    );
    assert_eq!(told.last(), Some(&PlayerCommand::Play));
}

#[test]
fn captions_are_turned_on_and_follow_the_film() {
    let film = Fake::film();
    let words = |text: &str| Captions::parse(&format!("00:10.000 --> 00:12.000\n{text}"));
    let player = MediaPlayer::new("Reef", film.clone())
        .with_captions("English", words("A turtle"))
        .with_captions("Deutsch", words("Eine Schildkröte"))
        .with_captions("Empty", Captions::default());
    let mut h = mount(player, Theme::default_dark(), 640, 420, false);
    let shows = |h: &mut Host, text: &str| {
        h.record_scene()
            .commands
            .iter()
            .any(|c| matches!(&c.primitive, scene::Primitive::TextRun(t) if t.text == text))
    };
    film.set(|s| s.at = secs(11));
    h.dispatch(&Event::Tick { dt_ms: 16. });
    assert!(!shows(&mut h, "A turtle"), "nobody asked for them");
    click(&mut h, "Captions, off");
    assert!(shows(&mut h, "A turtle"));
    click(&mut h, "Captions, English");
    assert!(shows(&mut h, "Eine Schildkröte"));
    film.set(|s| s.at = secs(12));
    let r = h.dispatch(&Event::Tick { dt_ms: 16. });
    assert!(r.needs_repaint && !shows(&mut h, "Eine Schildkröte"));
    key(&mut h, Key::Character('c'));
    assert_eq!(h.widget.captions_shown(), None);
}

#[test]
fn nothing_is_painted_while_nothing_changes() {
    let film = Fake::film();
    let mut h = desktop(&film);
    assert!(!h.is_tick_armed(), "a paused film wakes nobody");
    h.widget.play();
    h.dispatch(&Event::Tick { dt_ms: 16. });
    h.layout();
    assert!(h.is_tick_armed());
    assert!(!h.dispatch(&Event::Tick { dt_ms: 16. }).needs_repaint);
    // A new picture is shown at once, wherever the time is.
    film.0.borrow_mut().picture = Some(Arc::new(ImageData::from_solid(
        320,
        180,
        Theme::default_dark().palette.danger,
    )));
    assert!(h.dispatch(&Event::Tick { dt_ms: 16. }).needs_repaint);
}

#[test]
fn a_screen_reader_hears_the_title_the_position_and_what_went_wrong() {
    let film = Fake::film();
    let mut h = desktop(&film);
    film.set(|s| s.at = secs(75));
    h.dispatch(&Event::Tick { dt_ms: 16. });
    let root = h.layout();
    let slider = |name| root.children.iter().find(|n| n.label == name).unwrap();
    for (name, value) in [("Position", "1:15 of 3:20"), ("Volume", "100%")] {
        let about = slider(name).semantics.clone().unwrap();
        assert_eq!(about.role, Some(AccessRole::Slider));
        let Some(AccessValue::Number { text, .. }) = about.value else {
            panic!("{name} has no number");
        };
        assert_eq!(text.as_deref(), Some(value));
    }
    let id = slider("Position").id;
    h.perform_accessibility_action(id, &AccessAction::Increment);
    assert_eq!(film.told(), [PlayerCommand::Seek(secs(80))]);

    film.set(|s| s.stage = PlayerStage::Failed("No decoder for VP8.".into()));
    h.dispatch(&Event::Tick { dt_ms: 16. });
    let root = h.layout().semantics.unwrap();
    assert_eq!(root.name.as_deref(), Some("Reef"));
    assert_eq!(root.description.as_deref(), Some("No decoder for VP8."));
    key(&mut h, Key::Character(' '));
    assert!(film.told().is_empty());
}

#[test]
fn the_pictures_are_asked_for_in_the_size_they_are_shown() {
    let film = Fake::film();
    let mut h = mount(
        MediaPlayer::new("Reef", film.clone()),
        Theme::default_dark(),
        640,
        420,
        false,
    );
    h.dispatch(&Event::Tick { dt_ms: 16. });
    h.dispatch(&Event::Tick { dt_ms: 16. });
    let stage = place(&mut h, "Video: Reef");
    let shown = PlayerCommand::Shown((stage.width * 2.) as u32, (stage.height * 2.) as u32);
    assert_eq!(film.told(), [shown], "once");
}

#[test]
fn what_is_no_address_or_no_film_is_refused_with_words() {
    let mut player = Player::open_address("file:///etc/passwd");
    assert!(matches!(player.status().stage, PlayerStage::Failed(_)));
    // Asking does not block. With or without a player on this computer the answer is a text.
    let mut player = Player::open(&PickedFile::from_bytes("x.mp4", *b"not a film at all"));
    player.command(PlayerCommand::Play);
    assert_eq!(player.status().stage, PlayerStage::Opening);
}
