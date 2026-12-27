use rusty_gui::prelude::*;

#[allow(clippy::type_complexity)]
pub const SAMPLES: &[(&str, fn() -> Box<dyn Widget>)] = &[("weather", || {
    Box::new(WeatherPanel::new([
        Forecast::new("Aster Vale", 17, 18, Sky::Clear),
        Forecast::new("Aster Vale", 18, 14, Sky::Rain),
        Forecast::new("Aster Vale", 22, 10, Sky::Clear),
    ]))
})];
