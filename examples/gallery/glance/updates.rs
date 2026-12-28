use super::Make;
use rusty_gui::prelude::*;
pub const SAMPLES: &[(&str, Make)] = &[("parcel", |size, state| {
    Box::new(
        ParcelRoute::new(ParcelScan {
            stops: ["West End", "Grove", "Riverside", "Hill", "Market"]
                .map(String::from)
                .into(),
            position: 2.45,
            time: "15:40".into(),
            stage: ParcelStage::Transit,
        })
        .with_size(size)
        .with_state(state),
    )
})];
