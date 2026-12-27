//! Examples shared by the gallery, the guide and the AI workbench.
use rusty_gui::prelude::*;

/// Names accepted by the standalone example.
#[allow(clippy::type_complexity)]
pub const SAMPLES: [(&str, fn() -> Box<dyn Widget>); 1] = [("revised-plan", || {
    let queued = |title: &str| PlanStep::new(title, ActivityState::Queued);
    let mut plan = Plan::new("Map the inlet").with_steps(vec![
        PlanStep::new("Collect tide records", ActivityState::Done),
        PlanStep::new("Compare the gauges", ActivityState::Done),
        queued("Estimate the missing reading"),
        queued("Draw current paths"),
        queued("Send for review"),
    ]);
    plan.revise(
        vec![
            queued("Collect tide records"),
            queued("Compare the gauges"),
            PlanStep::new("Check the north buoy", ActivityState::Working),
            queued("Repeat at low tide"),
            queued("Draw current paths"),
            queued("Send for review"),
        ],
        "The gauges disagree. Take a second reading before drawing the map.",
    );
    Box::new(plan)
})];
