//! Datasets used in both the gallery and the stand-alone examples.
use rusty_gui::prelude::*;
type Sample = (&'static str, fn() -> Box<dyn Widget>);
pub(crate) const SAMPLES: &[Sample] = &[
    ("inspect", || Box::new(inspect(""))),
    ("plan", || Box::new(plan(""))),
    ("records", || Box::new(orders("", 32))),
];

pub fn orders(state: &str, n: usize) -> DataGrid {
    use CellKind::*;
    let names = [
        "Walnut shelving",
        "Ceramic pendants",
        "Linen curtains",
        "Oak credenza",
        "Steel stools",
        "Rattan screens",
        "Glass bowls",
        "Wool runner",
    ];
    let mut grid = DataGrid::new(
        [
            "Item", "Owner", "Stage", "Units", "Delivery", "Progress", "Verified",
        ],
        (0..if state == "empty" { 0 } else { n }).map(|i| {
            [
                if state == "long" && i == 0 {
                    "Hand finished reclaimed walnut shelving for the east reading room".into()
                } else {
                    names[i % 8].into()
                },
                ["Ava Chen", "Marco Bell", "Jo Silva", "Zoe Kim"][i % 4].into(),
                ["Ready", "Cutting", "Review", "Packing", "Ready"][i % 5].into(),
                (7 + 13 * i % 41).to_string(),
                format!("2027-04-{:02}", i % 28 + 1),
                [100, 30, 68, 90, 100][i % 5].to_string(),
                (i % 5 == 0).to_string(),
            ]
        }),
    )
    .with_kinds([Text, Person, Status, Number, Date, Progress, Check])
    .frozen(1);
    grid.set_loading(state == "loading");
    grid
}

pub fn plan(state: &str) -> GanttPlanner {
    let mut tasks = vec![
        PlanTask::new("Studio build", 0, 15)
            .phase()
            .with_progress(52),
        PlanTask::new("Survey", 0, 3).with_progress(100),
        PlanTask::new(
            if state == "long" {
                "Detailed interior elevations and accessibility drawings for the ground floor"
            } else {
                "Drawings"
            },
            3,
            4,
        )
        .after(1)
        .with_progress(68),
        PlanTask::new("Materials", 2, 4).with_progress(40),
        PlanTask::new("Fabrication", 7, 5)
            .after(2)
            .after(3)
            .with_progress(25),
        PlanTask::new("Install", 12, 3).after(4),
        PlanTask::new("Handover", 15, 0).after(5),
    ];
    if state == "empty" {
        tasks.clear()
    }
    let mut p = GanttPlanner::new(tasks)
        .unwrap_or_else(|_| unreachable!())
        .with_calendar(
            SimpleDate::new(2027, 4, 1).unwrap_or_else(SimpleDate::today),
            5,
        );
    p.set_loading(state == "loading");
    p
}

pub fn inspect(state: &str) -> JsonInspector {
    let source = r#"{"order":"SO-417","live":true,"quantity":48,"delivery":{"city":"York","method":"Express","estimated":null},"labels":["studio","dispatch","spring"],"items":[{"name":"Chair","count":24},{"name":"Lamp","count":24}],"paid":false,"currency":"GBP","total":2840}"#;
    let mut tree = JsonInspector::parse(if state == "empty" { "{}" } else { source })
        .unwrap_or_else(|_| unreachable!());
    if state != "empty" {
        let mut updated = source.replace("48", "49");
        if state == "long" {
            updated = updated
                .replace("order", "Customer purchase order identifier for delivery")
                .replace(
                    "SO-417",
                    "Annual furniture programme for the northern design studio",
                )
        }
        let _ = tree.update(&updated);
    }
    tree.set_loading(state == "loading");
    tree
}
