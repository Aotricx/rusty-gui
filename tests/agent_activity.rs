//! Following a run in the AI workbench.
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::prelude::*;
use support::*;

fn exercise<W: Widget>(make: impl Fn() -> W, name: &str, opened: impl Fn(&W) -> bool) {
    audit_all(name, &make);
    for compact in [false, true] {
        let mut theme = Theme::default_light();
        theme.motion.reduced = true;
        let mut h = host_at(make(), theme, if compact { 320 } else { 720 }, compact);
        assert!(!opened(&h.widget));
        click_on(&mut h, name);
        assert!(opened(&h.widget));
        let findings = h.audit();
        assert!(findings.is_empty(), "{findings:#?}");
        keys(&mut h, &[Key::Enter]);
        assert!(!opened(&h.widget));
        assistive_press(&mut h, name);
        assert!(opened(&h.widget));
        assert_still(&mut h);
    }
}

#[test]
fn plan_revision_keeps_the_reader_in_control() {
    let make = || {
        let mut plan = Plan::new("Survey").with_open(false);
        plan.revise(
            vec![
                PlanStep::new("Collect", ActivityState::Done),
                PlanStep::new("Resample", ActivityState::Working),
            ],
            "Wind changed",
        );
        plan
    };
    exercise(make, "Survey", Plan::is_open);
    let mut h = reduced(make());
    h.widget.set_open(true);
    fit(&mut h);
    node(&mut h, "Plan changed");
    assert_eq!(h.widget.progress_label(), "1 of 2");
    h.widget.revise(vec![], "No sites left");
    assert_eq!(h.widget.completed(), 0);
    assert!(h.widget.is_open());
    fit(&mut h);
    assert!(h.audit().is_empty());
}
