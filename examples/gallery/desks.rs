//! Datasets used in both the gallery and the stand-alone examples.
use rusty_gui::prelude::*;
type Sample = (&'static str, fn() -> Box<dyn Widget>);
pub(crate) const SAMPLES: &[Sample] = &[
    ("sheetcalc", || Box::new(sheetcalc(""))),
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

pub fn sheetcalc(state: &str) -> FormulaSheet {
    let mut rows = vec![
        [
            "Item",
            "Quantity",
            "Unit cost",
            "Amount",
            "Budget",
            "Variance",
        ],
        ["Lighting", "8", "42", "=B2*C2", "380", "=E2-D2"],
        ["Curtains", "12", "30", "=B3*C3", "400", "=E3-D3"],
        ["Cabinets", "4", "380", "=B4*C4", "1500", "=E4-D4"],
        ["Benches", "6", "120", "=B5*C5", "810", "=E5-D5"],
        ["Glass", "2", "98", "=B6*C6", "220", "=E6-D6"],
        ["Stools", "9", "75", "=B7*C7", "700", "=E7-D7"],
        ["Hardware", "15", "15", "=B8*C8", "235", "=E8-D8"],
        ["Delivery", "1", "95", "=B9*C9", "110", "=E9-D9"],
        [
            "Total",
            "=SUM(B2:B9)",
            "",
            "=SUM(D2:D9)",
            "=SUM(E2:E9)",
            "=E10-D10",
        ],
        ["Mean", "", "=AVERAGE(C2:C9)", "=AVERAGE(D2:D9)", "", ""],
    ];
    if state == "long" {
        rows[2][0] = "Ceiling-to-floor thermal curtains for the entrance hall"
    }
    if state == "empty" {
        rows.clear()
    }
    let mut v = FormulaSheet::new(rows);
    v.set_loading(state == "loading");
    v
}
