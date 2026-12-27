use super::*;

#[test]
fn first_steps_follow_visits_in_any_order_until_finished() {
    let (mut host, _) = start("welcome", Theme::default_light(), true);
    press(&mut host, "Calendar");
    press(&mut host, "Home");
    assert!(there(&mut host, "Check your calendar, Done"));
    press(&mut host, "Open Chat");
    press(&mut host, "Home");
    press(&mut host, "Open Files");
    press(&mut host, "Home");
    assert!(there(&mut host, "Browse shared files, Done"));
    press(&mut host, "Finish");
    assert!(there(&mut host, "Write a mail"));
    assert!(!there(&mut host, "Finish"));
}

#[test]
fn skipping_first_steps_restores_the_usual_home_actions() {
    let (mut host, _) = wide("welcome");
    press(&mut host, "Skip");
    press(&mut host, "Calendar");
    press(&mut host, "Home");
    assert!(!there(&mut host, "Open Chat"));
    assert!(there(&mut host, "Plan an event"));
}

#[test]
fn home_opens_only_ready_extension_panels_and_returns_to_the_list() {
    for compact in [false, true] {
        let (mut host, _) = start("home-extensions", Theme::default_light(), compact);
        assert!(!there(&mut host, "Quick polls"));
        press(&mut host, "Tide clock");
        assert!(there(&mut host, "Add reminder"));
        press(&mut host, "Back");
        assert!(there(&mut host, "From extensions"));
        if compact {
            press(&mut host, "More");
        }
        press(&mut host, "Extensions");
        press(&mut host, "Tide clock");
        press(&mut host, "Turn off");
        if compact {
            press(&mut host, "Back");
        }
        press(&mut host, "Home");
        app::arrive(&mut host, "home-extensions");
        assert!(there(&mut host, "No extension panels available."));
        assert!(!there(&mut host, "Tide clock"));
        assert!(host.audit().is_empty());
    }
}

#[test]
fn home_picks_up_a_recovered_extension_and_its_latest_poll() {
    let (mut host, _) = wide("extensions");
    press(&mut host, "Quick polls");
    press(&mut host, "Try again");
    press(&mut host, "Home");
    app::arrive(&mut host, "home-extensions");
    press(&mut host, "Quick polls");
    press(&mut host, "Question");
    host.type_text("Which afternoon?");
    press(&mut host, "Create poll");
    press(&mut host, "Back");
    app::arrive(&mut host, "home-extensions");
    assert!(
        host.accessibility_tree()
            .find_by_name("Quick polls")
            .unwrap()
            .description
            .as_deref()
            .unwrap_or_default()
            .contains("Which afternoon?")
    );
}

#[test]
fn a_panel_returns_to_home_when_its_restart_finishes() {
    let (mut host, _) = wide("extensions");
    press(&mut host, "Tide clock");
    press(&mut host, "Restart");
    press(&mut host, "Home");
    host.dispatch(&Event::Scroll {
        pos: Point::new(host.width as f32 / 2., host.height as f32 / 2.),
        delta_y: 10000.,
        delta_x: 0.,
        modifiers: Modifiers::default(),
    });
    host.layout();
    assert!(there(&mut host, "No extension panels available."));
    host.step_tick(1600.);
    app::arrive(&mut host, "home-extensions");
    assert!(there(&mut host, "Tide clock"));
}
