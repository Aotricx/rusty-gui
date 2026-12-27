//! Examples shared by the gallery, the guide and the AI workbench.
use rusty_gui::prelude::*;
#[path = "agent_run.rs"]
mod agent_run;

/// Names accepted by the standalone example.
#[allow(clippy::type_complexity)]
pub const SAMPLES: [(&str, fn() -> Box<dyn Widget>); 8] = [
    ("agent-run", agent_run::sample),
    ("revised-plan", || {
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
    }),
    ("context-map", || {
        Box::new(
            ContextMap::new(
                16000,
                vec![
                    ContextPart::new("Field instructions", 2400).pinned(),
                    ContextPart::new("Earlier messages", 5400).with_preview("Use the spring survey as a baseline. Record both gauges before comparing tides."),
                    ContextPart::new("Survey returns", 4200),
                    ContextPart::new("Current draft", 2000),
                ],
            )
            .with_reserve(5000),
        )
    }),
    ("tool-waterfall", || {
        let mut trace = ToolWaterfall::new(vec![
            ToolSpan::new("Prepare the route", 0, 5800, ToolState::Running),
            ToolSpan::new("Read the tide table", 150, 1700, ToolState::Completed).under(0),
            ToolSpan::new("Check crossings", 900, 4900, ToolState::Running).under(0),
            ToolSpan::new("East ferry", 1400, 750, ToolState::Error).under(2),
            ToolSpan::new("West ferry", 2100, 3700, ToolState::Running).under(2),
        ]);
        trace.set_wait(4, "Awaiting timetable");
        Box::new(trace)
    }),
    ("human-handoff", || {
        Box::new(super::workbench::Live::new(
            HandoffCard::new("Scout", "Choose a crossing")
                .with_progress("Checked the tide and ruled out the east ferry.")
                .with_next("Call the west ferry before sending the route."),
            |card, _| {
                if card.take_request().is_some() {
                    card.resolve(Ok(()));
                    true
                } else {
                    false
                }
            },
        ))
    }),
    ("usage-stream", || {
        Box::new(UsageStream::new(vec![
            UsageTurn::new("Read the brief", 380, 92, Some(2300)),
            UsageTurn::new("Compare six routes", 1830, 940, Some(18600)),
            UsageTurn::new("Draft the itinerary", 950, 620, Some(7900)),
            UsageTurn::new("Check departures", 230, 106, None),
        ]))
    }),
    ("voice-turns", || {
        Box::new(VoiceTurns::new(vec![
            VoiceTurn::person(0, 1800, "Which road is quickest?"),
            VoiceTurn::agent(2100, 3200, "The east road takes you across the…"),
            VoiceTurn::person(4500, 1500, "Wait, the bridge is closed.").interrupting(),
            VoiceTurn::agent(6400, 2400, "I’ll check the ferry instead."),
        ]))
    }),
    ("agent-join", || {
        let done = |id, name, task| {
            HandoffAgent::new(id, name)
                .with_task(task)
                .with_state(ActivityState::Done)
        };
        let given =
            |from, to, what| Handoff::new(from, to, what).with_state(HandoffState::Accepted);
        Box::new(
            HandoffGraph::new(
                vec![
                    done("lead", "Planner", "Split the route"),
                    done("land", "Roads", "Route ready"),
                    HandoffAgent::new("sea", "Ferries")
                        .with_state(ActivityState::NeedsInput)
                        .with_task("Confirm sailing"),
                    HandoffAgent::new("join", "Editor")
                        .with_state(ActivityState::Queued)
                        .with_task("Join the legs"),
                ],
                vec![
                    given("lead", "land", "Road"),
                    given("lead", "sea", "Sea"),
                    given("land", "join", "Route"),
                    Handoff::new("sea", "join", "Timetable").with_state(HandoffState::Waiting),
                ],
            )
            .with_title("Crossing guide")
            .with_join("join", ["land", "sea"]),
        )
    }),
];
