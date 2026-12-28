//! What stays usable on a phone when a person reads with large text.
#![allow(clippy::expect_used)]
#[path = "common/finger.rs"]
mod finger;
use finger::Finger;
use rusty_gui::{platform::portable::PortableHost, *};

fn phone<W: Widget>(widget: W, width: f32, scale: f32) -> Finger<W> {
    let theme = Theme::default_light().with_text_scale(scale);
    let mut app = PortableHost::new(widget, theme);
    app.resize(width, 700., 3., true);
    app.frame();
    let at = (0., 0.);
    Finger { app, now: 0., at }
}
fn drawn<W: Widget>(widget: W) -> Vec<String> {
    let words = phone(widget, 366., 1.5).words();
    words.into_iter().map(|w| w.0).collect()
}

#[test]
fn a_month_is_there_at_every_text_size_with_days_a_finger_hits() {
    for scale in [1., 1.5, 2., 3.] {
        for width in [320., 366., 430.] {
            let mut h = phone(Calendar::new(), width, scale).app.host;
            let tree = h.layout();
            let days = tree.children.iter().flat_map(|n| {
                let mut all = vec![n];
                all.extend(n.children.iter());
                all
            });
            let days: Vec<_> = days.filter(|n| n.interactive).collect();
            assert!(days.len() >= 30, "{width} at {scale}: {}", days.len());
            for day in &days {
                assert!(
                    day.bounds.width >= 43.9,
                    "{width} at {scale}: {:?}",
                    day.bounds
                );
            }
            assert!(h.audit().is_empty(), "{width} at {scale}: {:?}", h.audit());
        }
    }
}

#[test]
fn a_choice_with_too_little_room_is_written_smaller_before_it_is_cut() {
    let options = ["Silk", "Liquid", "Threads", "Dust"].map(|s| SegmentOption::new(s, s));
    // Room for the longest word at the smallest size, but not at its own, in any font.
    let theme = Theme::default_light().with_text_scale(1.5);
    let (t, edges) = (theme.type_scale, 4. * theme.spacing.s3);
    let word = |size| font::measure_text("Threads", size, FontWeight::Medium).width;
    let width = 2. * (word(t.label) + word(t.copy_lg)) + edges;
    let words = phone(SegmentedControl::new(options.to_vec()), width, 1.5).words();
    assert!(words.iter().any(|w| w.0 == "Threads"), "{words:?}");
}

#[test]
fn seven_words_to_choose_from_are_whole_on_every_phone() {
    let names = [
        "Travel",
        "Body",
        "Home",
        "Time",
        "Free time",
        "Work",
        "Board",
    ];
    let options = names.map(|n| SegmentOption::new(n, n)).to_vec();
    for width in (288..=440).step_by(3) {
        let words = phone(SegmentedControl::new(options.clone()), width as f32, 1.).words();
        for name in names {
            assert!(words.iter().any(|w| w.0 == name), "{width}: {words:?}");
        }
    }
}

#[test]
fn a_hint_that_is_too_long_says_that_it_goes_on() {
    let hint = "What would you like to work on in this project today?";
    let words = drawn(PromptInput::new().with_placeholder(hint));
    assert!(
        words
            .iter()
            .any(|w| w.starts_with("What would") && w.ends_with('…')),
        "{words:?}"
    );
}

#[test]
fn a_reader_can_advance_past_the_visible_forecast_hours() {
    let panel = WeatherPanel::new((0..24).map(|i| Forecast::new("Bay", i, 12, Sky::Clear)));
    let mut h = phone(panel, 320., 2.).app.host;
    let id = h.widget.id();
    let tree = h.accessibility_tree();
    for action in [AccessActionKind::Increment, AccessActionKind::Decrement] {
        assert!(tree.find(id).is_some_and(|n| n.supports(action)));
    }
    for hour in 1..24 {
        assert!(
            h.perform_accessibility_action(id, &AccessAction::Increment)
                .handled
        );
        assert_eq!(h.widget.take_changed(), Some(hour));
    }
    h.perform_accessibility_action(id, &AccessAction::Decrement);
    assert_eq!(h.widget.take_changed(), Some(22));
}

#[test]
fn clocks_keep_city_and_offset_readable_with_large_text() {
    let zone = civil::TimeZone::fixed(20_700);
    let clock = WorldClock::new([LocalClock::new("North Tor", &zone, 1_800_007_800)]);
    let words = phone(clock, 320., 2.).words();
    for part in ["North Tor", "+05:45", "Call hours"] {
        assert!(words.iter().any(|w| w.0.contains(part)), "{words:?}");
    }
}

#[test]
fn every_garden_column_keeps_a_weekday_at_large_text() {
    let garden = HabitGarden::new([HabitWeek::new("Read", [10; 7], 15).with_first_weekday(1)]);
    let words = phone(garden, 320., 2.).words();
    let days: String = words
        .iter()
        .filter_map(|w| w.0.chars().next().filter(char::is_ascii_uppercase))
        .collect();
    assert!(days.contains("MTWTFSS"), "{words:?}");
}

#[test]
fn the_forecast_shows_both_extremes_and_rain_at_large_text() {
    let panel = WeatherPanel::new([Forecast::new("Bay", 14, 12, Sky::Rain)
        .with_range(-15., 22.)
        .with_feels_like(9.)
        .with_rain_chance(80)])
    .with_unit(TemperatureUnit::Celsius);
    let words = phone(panel, 320., 2.).words();
    for part in ["-15°C", "22°C", "80%", "9°C"] {
        assert!(words.iter().any(|w| w.0.contains(part)), "{words:?}");
    }
}

#[test]
fn the_focused_cue_and_kept_time_stay_readable_together() {
    let clip = RangeSlider::new(0., 120., 24., 92.)
        .with_kept_length(true)
        .with_named_markers([(56., "Wind in the reeds")]);
    let mut finger = phone(clip, 296., 2.);
    for key in ["Tab", "PageUp"] {
        finger.app.buffer(key.len()).copy_from_slice(key.as_bytes());
        finger.app.event(7, 0., 0., 0., 0., 0);
    }
    assert_eq!(finger.app.host.widget.range(), (56., 92.));
    finger.app.frame();
    let words = finger.words();
    for part in ["36 kept", "Wind in the reeds"] {
        assert!(words.iter().any(|w| w.0.contains(part)), "{words:?}");
    }
}

#[test]
fn a_basket_item_without_a_photo_uses_the_whole_row() {
    let basket = Basket::new([BasketItem::new("mug", "Enamel mug", 1200)]);
    let mut phone = phone(basket, 320., 1.);
    let left = phone.app.host.layout().bounds.x;
    let words = phone.words();
    assert!(
        words
            .iter()
            .any(|w| w.0 == "Enamel mug" && (w.1 - left).abs() < 1.),
        "{words:?}"
    );
}

#[test]
fn a_basket_keeps_the_whole_order_deadline_above_the_next_item() {
    let deadline = "Order before 9:45 tomorrow morning";
    let basket = Basket::new([
        BasketItem::new("tent", "Ridge tent for two", 18900)
            .with_picture(std::sync::Arc::new(scene::ImageData::from_solid(
                4,
                3,
                Color::WHITE,
            )))
            .with_text("Moss, light ground sheet")
            .with_note(deadline),
        BasketItem::new("tea", "Tea", 200),
    ]);
    let phone = phone(basket, 320., 2.);
    let words = phone.words();
    let tea = phone.place("Tea").expect("next item");
    let before = words
        .iter()
        .filter(|w| w.2 < tea)
        .map(|w| w.0.trim())
        .collect::<Vec<_>>();
    let drawn = before.join(" ");
    for text in ["Ridge tent for two", "Moss, light ground sheet", deadline] {
        assert!(drawn.contains(text), "{words:?}");
    }
}

#[test]
fn a_sold_out_combination_still_explains_the_alternatives() {
    let picker = VariantPicker::new([
        VariantGroup::of("Color", ["Moss", "Clay"]),
        VariantGroup::of("Size", ["1 person", "2 people"]),
    ])
    .with_stock(|at| at != [0, 0]);
    let words = phone(picker, 320., 2.).words();
    let drawn = words
        .iter()
        .map(|w| w.0.trim())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        drawn.contains("Moss, 1 person is sold out. Take instead:"),
        "{words:?}"
    );
}

#[test]
fn a_phone_month_keeps_the_year_and_the_new_events_date() {
    let date = SimpleDate::new(2026, 4, 15).expect("valid date");
    let mut h = phone(EventMonth::new(date), 320., 2.);
    let height = h.app.fit_height(320.);
    h.app.resize(320., height, 2., true);
    h.app.frame();
    let words = h.words();
    let day = locale::current().month_day(date);
    assert!(words.iter().any(|w| w.0.ends_with(&day)), "{words:?}");
    assert!(
        words
            .iter()
            .any(|w| w.0 == locale::current().month_year(date)),
        "{words:?}"
    );
}

fn card_words(widget: impl Widget, size: GlanceSize) -> Vec<String> {
    let mut h = phone(widget, 320., 2.);
    h.app.resize(320., size.ideal_size().height, 2., true);
    h.app.frame();
    assert!(h.app.host.audit().is_empty(), "{:?}", h.app.host.audit());
    h.words().into_iter().map(|w| w.0).collect()
}

#[test]
fn care_keeps_the_duration_with_its_own_activity() {
    for size in [GlanceSize::Large, GlanceSize::Medium] {
        let day = CareDay::new(
            "Mia",
            [
                CareKind::new("Sleep", CareSign::Sleep, 6).lasting(),
                CareKind::new("Bottle", CareSign::Bottle, 0),
                CareKind::new("Diaper", CareSign::Diaper, 2),
                CareKind::new("Bath", CareSign::Drop, 3),
            ],
        )
        .with_now(585)
        .with_entries([CareEntry::at(0, 0), CareEntry::at(1, 415)])
        .with_size(size);
        let words = card_words(day, size);
        assert!(words.iter().any(|w| w == "Sleep"), "{words:?}");
        // The buttons of the large card name what they log.
        for name in ["Bottle", "Diaper", "Bath"] {
            let whole = words.iter().any(|w| w == name);
            assert!(whole || size != GlanceSize::Large, "{name}: {words:?}");
        }
        assert!(
            words.iter().any(|w| w == "9 h 45 min" || w == "9:45"),
            "{words:?}"
        );
        assert!(
            words
                .iter()
                .any(|w| w.contains("2 h 50 min") || w.contains("2:50")),
            "{words:?}"
        );
    }
}

#[test]
fn a_long_care_label_makes_room_for_the_elapsed_time() {
    let size = GlanceSize::Large;
    let day = CareDay::new(
        "Mia",
        [CareKind::new("Afternoon bottle", CareSign::Bottle, 0)],
    )
    .with_now(585)
    .with_entries([CareEntry::at(0, 440)])
    .with_size(size);
    let words = card_words(day, size);
    assert!(
        words.iter().any(|w| w.ends_with("2 h 25 min ago")),
        "{words:?}"
    );
}

#[test]
fn a_sky_card_keeps_the_time_of_the_pass_and_the_time_on_the_dial() {
    let at = 21 * 60 + 42;
    for size in [GlanceSize::Medium, GlanceSize::Large] {
        let sky = SkyTonight::new(
            1060,
            410,
            [SkyObject::new(
                SkyKind::Station,
                "Space station",
                at,
                at + 6,
            )],
        )
        .with_now(at - 24)
        .with_size(size);
        let words = card_words(sky, size);
        let minutes = if size == GlanceSize::Large {
            &[at, at - 24, 410][..]
        } else {
            &[at][..]
        };
        for &minute in minutes {
            let time = locale::current().minutes(minute);
            assert!(words.iter().any(|w| w.ends_with(&time)), "{time} {words:?}");
        }
    }
}

#[test]
fn bedtime_and_waking_times_keep_every_digit() {
    for size in [GlanceSize::Large, GlanceSize::Medium] {
        let bed = BedtimeDial::new("Weekdays", 1365, 420)
            .with_goal(480)
            .with_size(size);
        let words = card_words(bed, size);
        for minute in [1365, 420] {
            let time = locale::current().minutes(minute);
            assert!(words.iter().any(|w| w.ends_with(&time)), "{time} {words:?}");
        }
    }
}

/// What `widget` draws on a narrow phone, with the size of the letters.
fn letters<W: Widget>(widget: W, scale: f32) -> Vec<(String, f32)> {
    letters_in(widget, 320., scale)
}

fn letters_in<W: Widget>(widget: W, width: f32, scale: f32) -> Vec<(String, f32)> {
    let app = phone(widget, width, scale).app;
    let data = app.data();
    let word = |at: usize| data[at..at + 4].try_into().expect("four bytes");
    let (mut all, mut at) = (vec![], 4);
    while at < data.len() {
        if u32::from_le_bytes(word(at)) == 3 {
            let len = u32::from_le_bytes(word(at + 88)) as usize;
            let text = String::from_utf8_lossy(&data[at + 96..at + 96 + len]).into_owned();
            all.push((text, f32::from_le_bytes(word(at + 64))));
        }
        at += u32::from_le_bytes(word(at + 4)) as usize;
    }
    all
}

#[test]
fn a_caption_that_is_whole_in_usual_text_is_whole_in_the_largest() {
    type Make = fn(&str) -> Vec<(String, f32)>;
    fn both<W: Widget>(make: impl Fn() -> W) -> Vec<(String, f32)> {
        let mut all = letters_in(make(), 320. - GROWS, 1.);
        all.push((String::new(), 0.));
        all.extend(letters(make(), LARGEST));
        all
    }
    const LARGEST: f32 = 18. / 13.;
    /// How much of its room a caption may lose to the switch or the arrow beside it, which get
    /// larger with the text.
    const GROWS: f32 = 24.;
    let controls: [(&str, Make); 7] = [
        ("button", |s| both(|| Button::new(s))),
        ("switch", |s| both(|| Switch::new(s))),
        ("select", |s| {
            both(|| {
                let mut list = PickList::new([s, "Short"]);
                list.set_selected(0);
                list
            })
        }),
        ("tabs", |s| {
            both(|| Tabs::new(vec![TabItem::new("a", s), TabItem::new("b", "Short")]))
        }),
        ("segments", |s| {
            both(|| {
                let parts = [SegmentOption::new("a", s), SegmentOption::new("b", "Short")];
                SegmentedControl::new(parts.to_vec())
            })
        }),
        ("model picker", |s| {
            both(|| {
                let mut picker = ModelPicker::new(vec![ModelRoute::new("one", "Atlas", "a", s)]);
                picker.set_selection("one", "a", "");
                picker
            })
        }),
        ("glance card", |s| {
            both(|| {
                let time = std::time::Duration::from_secs(1500);
                TimerCard::new([NamedTimer::new(s, time)])
            })
        }),
    ];
    let all = "Go on with it later today when the others are back from their long walk home";
    for (name, make) in controls {
        // The longest caption that the usual text has room for, in whatever font there is.
        let ends = all.match_indices(' ').map(|(i, _)| &all[..i]);
        let whole = |words: &[(String, f32)], s: &str| words.iter().any(|w| w.0.contains(s));
        let halves = |s: &str| {
            let mut usual = make(s);
            let at = usual.iter().position(|w| w.1 == 0.).expect("both");
            let large = usual.split_off(at);
            (usual, large)
        };
        // Tabs write a long name smaller in the usual text too. That is not what this is about.
        let own = make("Go").iter().find(|w| w.0 == "Go").map(|w| w.1);
        let longest = ends.rev().find(|s| {
            let usual = halves(s).0;
            usual.iter().any(|w| w.0.contains(s) && Some(w.1) == own)
        });
        let longest = longest.unwrap_or_else(|| panic!("{name} shows no caption"));
        let (usual, large) = halves(longest);
        assert!(whole(&large, longest), "{name}: {longest}: {large:?}");
        // More than that is cut, and not written smaller than usual.
        let size = |all: &[(String, f32)]| all.iter().find(|w| w.0.starts_with("Go")).map(|w| w.1);
        let (usual, large) = (size(&usual), size(&halves(all).1));
        assert!(large >= usual, "{name}: {large:?} under {usual:?}");
    }
}

#[test]
fn the_names_in_one_row_of_large_text_are_written_alike() {
    let names = ["Day", "Afternoon", "All weekends"];
    let sizes = |words: Vec<(String, f32)>| {
        let of = |n: &str| words.iter().find(|w| w.0.starts_with(&n[..2])).map(|w| w.1);
        names.map(of)
    };
    let tabs = Tabs::new(names.map(|n| TabItem::new(n, n)).to_vec());
    let parts = SegmentedControl::new(names.map(|n| SegmentOption::new(n, n)).to_vec());
    for all in [letters(tabs, 1.5), letters(parts, 1.5)] {
        let [a, b, c] = sizes(all.clone());
        assert!(a.is_some() && a == b && b == c, "{all:?}");
    }
}
