//! Working models with sample readings.
use super::Make;
use rusty_gui::prelude::*;

fn trace() -> Seismograph {
    let mut pen = Seismograph::new((0..128).map(|j| {
        let x = j as f32;
        (x * 1.7).sin() * (x * 0.29).cos() * 85. / (1. + (x - 57.).abs() * 0.09)
    }));
    pen.set_value(54);
    pen
}
macro_rules! models {
    ($($name:literal => $model:expr),+ $(,)?) => {
        pub const SAMPLES: &[(&str, Make)] = &[
            $(($name, |size, state| Box::new($model.with_size(size).with_state(state)))),+
        ];
    };
}
models! {
    "orrery" => Orrery::new(72),
    "engine" => FourStroke::new(435),
    "wind" => WindTurbine::new(9),
    "quake" => trace(),
    "focus" => Microscope::new(50),
    "dive" => DiveTank::new(163),
    "gears" => Clockwork::new(72),
    "crane" => BridgeCrane::new(7),
    "atom" => ElectronShells::new(8),
    "prism" => GlassPrism::new(54),
}
