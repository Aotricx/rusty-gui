//! Datasets used in both the gallery and the stand-alone examples.
use rusty_gui::prelude::*;
type Sample = (&'static str, fn() -> Box<dyn Widget>);
pub(crate) const SAMPLES: &[Sample] = &[("records", || Box::new(orders("", 32)))];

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
