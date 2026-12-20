//! Public run snapshots, valid actions and deterministic demo timing.
use AgentRunAction::*;
use AgentRunStatus::*;
use rusty_gui::prelude::*;

fn sample(status: AgentRunStatus) -> AgentRun {
    AgentRun::new("check", "Check artifacts")
        .with_status(status)
        .with_steps(vec![
            AgentRunStep::new("Read files")
                .with_status(Completed)
                .with_elapsed_ms(1_000),
            AgentRunStep::new("Compare")
                .with_detail("Review metadata")
                .with_status(status)
                .with_elapsed_ms(2_000),
            AgentRunStep::new("Report"),
        ])
        .with_elapsed_ms(3_000)
        .with_reasoning("Compare the file headers.")
        .with_parent("Build")
}

#[test]
fn commands_are_validated_before_changing_any_state() {
    for state in [Queued, Running, Paused, Completed, Failed, Stopped] {
        assert!(!state.label().is_empty());
        assert_eq!(
            state.is_terminal(),
            matches!(state, Completed | Failed | Stopped)
        );
        for action in [Pause, Resume, Stop, Retry] {
            assert!(!action.label().is_empty());
            let allowed = matches!(
                (state, action),
                (Running, Pause)
                    | (Paused, Resume)
                    | (Queued | Running | Paused, Stop)
                    | (Failed | Stopped, Retry)
            );
            assert_eq!(state.allows(action), allowed);
            let mut run = sample(state);
            let before = run.clone();
            assert_eq!(run.apply(action), allowed);
            if !allowed {
                assert_eq!(run, before);
            }
        }
    }
}

#[test]
fn pause_preserves_work_stop_cancels_pending_steps_and_retry_is_a_fresh_attempt() {
    let mut run = sample(Running);
    let initial = run.clone();
    assert_eq!(run.progress(), 1. / 3.);
    assert!(run.apply(Pause));
    assert_eq!(run.current_step().map(|s| s.status), Some(Paused));
    assert!(run.apply(Resume));
    assert_eq!(run, initial);
    assert!(run.apply(Stop));
    assert_eq!(
        run.current_step().map(|s| s.label.as_str()),
        Some("Compare")
    );
    assert_eq!(
        run.steps.iter().map(|s| s.status).collect::<Vec<_>>(),
        [Completed, Stopped, Stopped]
    );
    assert_eq!(run.elapsed_ms, 3000);
    run.result = "Aborted".into();
    assert!(run.apply(Retry));
    assert_eq!(run.status, Running);
    assert_eq!(
        run.steps.iter().map(|s| s.status).collect::<Vec<_>>(),
        [Running, Queued, Queued]
    );
    assert!(run.steps.iter().all(|s| s.elapsed_ms == 0));
    assert_eq!(run.elapsed_ms, 0);
    assert_eq!(run.progress(), 0.);
    assert!(run.result.is_empty());
    assert_eq!(run.parent, initial.parent);
    assert_eq!(run.reasoning, initial.reasoning);
    assert_eq!(run.steps[1].detail, initial.steps[1].detail);
}

#[test]
fn clock_and_progress_handle_empty_and_long_runs() {
    let mut run = rusty_gui::AgentRun::new("id", "No steps");
    assert_eq!(run.current_step(), None);
    assert_eq!(run.progress(), 0.);
    assert_eq!(run.status, Queued);
    assert_eq!(run.elapsed_label(), "00:00");
    run.elapsed_ms = 65_999;
    assert_eq!(run.elapsed_label(), "01:05");
    run.elapsed_ms = 3_602_000;
    assert_eq!(run.elapsed_label(), "1:00:02");
    assert!(run.apply(Stop));
    assert!(run.apply(Retry));
    assert!(run.apply(Pause));
    assert!(run.apply(Resume));
    run.status = Completed;
    assert_eq!(run.progress(), 1.);
}

#[test]
fn demo_waits_for_retry_then_finishes_without_automatic_replay() {
    let mut demo = AgentRunsDemo::default();
    assert_eq!(
        demo.runs()
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["Research", "Map index", "Tests", "Notes"]
    );
    assert!(demo.is_active());
    assert!(!demo.finished());
    assert!(!demo.apply("unknown", Stop));
    assert!(!demo.apply("map-index", Retry));
    assert!(demo.advance(f32::MAX));
    assert!(demo.finished());
    assert!(!demo.is_active());
    let failure = demo.runs().iter().find(|r| r.status == Failed).unwrap();
    assert_eq!(failure.id, "tests");
    assert!(!failure.result.is_empty());
    let summary = demo.summary().to_owned();
    assert!(!demo.advance(20_000.));
    assert!(demo.apply("tests", Retry));
    assert!(demo.is_active());
    assert!(demo.advance(30_000.));
    assert!(demo.finished());
    assert!(!demo.is_active());
    assert_ne!(summary, demo.summary());
    for run in demo.runs() {
        assert_eq!(run.progress(), 1.);
        assert_eq!(run.status, Completed);
        assert!(run.steps.iter().all(|s| s.status == Completed));
        assert_eq!(
            run.elapsed_ms,
            run.steps.iter().map(|s| s.elapsed_ms).sum::<u64>()
        );
        assert!(!run.result.is_empty());
    }
    let end = demo.runs().to_vec();
    assert!(!demo.advance(f32::MAX));
    assert_eq!(end, demo.runs());
}

#[test]
fn demo_carries_fractional_time_and_skips_invalid_or_invisible_frames() {
    let mut demo = AgentRunsDemo::default();
    let mut whole = demo.clone();
    for bad in [f32::NAN, -1., 0., f32::NEG_INFINITY, f32::INFINITY] {
        assert!(!demo.advance(bad));
    }
    assert_eq!(demo.runs(), whole.runs());
    assert!(!demo.advance(0.5));
    for _ in 0..399 {
        demo.advance(10.25);
    }
    assert!(whole.advance(4090.25));
    assert_eq!(demo.runs(), whole.runs());
    assert_eq!(demo.runs()[3].status, Running);
    assert_eq!(demo.runs()[0].current_step(), demo.runs()[0].steps.last());
}

#[test]
fn paused_and_stopped_runs_do_not_advance_or_keep_the_timer_alive() {
    let mut demo = AgentRunsDemo::default();
    assert!(demo.apply("research", Pause));
    assert!(demo.apply("notes", Stop));
    let before = demo.runs().to_vec();
    assert!(!demo.is_active());
    assert!(!demo.finished());
    assert!(!demo.advance(24_000.));
    assert_eq!(demo.runs(), before);
    assert!(demo.apply("research", Resume));
    assert!(demo.advance(24_000.));
    assert!(demo.finished());
    assert_eq!(demo.runs()[3].status, Stopped);
    assert!(demo.apply("notes", Retry));
    assert!(demo.advance(24_000.));
    assert_eq!(demo.runs()[3].status, Completed);
}

#[test]
fn queue_and_step_boundaries_change_exactly_once_without_counting_wait_time() {
    let mut demo = AgentRunsDemo::default();
    assert!(!demo.advance(999.));
    assert!(demo.advance(1.));
    assert_eq!(demo.runs()[0].elapsed_label(), "00:05");
    assert!(!demo.advance(999.));
    assert_eq!(demo.runs()[3].status, Queued);
    assert!(demo.advance(1.));
    let research = &demo.runs()[0];
    assert_eq!(research.progress(), 2. / 3.);
    assert_eq!(research.steps[1].status, Completed);
    assert_eq!(research.steps[2].status, Running);
    let notes = &demo.runs()[3];
    assert_eq!(notes.status, Running);
    assert_eq!(notes.elapsed_ms, 0);
    assert_eq!(notes.steps[0].status, Running);
    assert!(demo.advance(3_000.));
    assert_eq!(demo.runs()[0].status, Completed);
    assert_eq!(demo.runs()[3].elapsed_ms, 3_000);
    assert_eq!(demo.runs()[3].steps[0].status, Completed);
    assert_eq!(demo.runs()[3].steps[1].status, Running);
}
