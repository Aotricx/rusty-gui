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
