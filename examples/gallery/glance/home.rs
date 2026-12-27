use super::Make;
use rusty_gui::prelude::*;

fn thermostat(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let mut card = Thermostat::new("Living room", 22.5)
        .with_now(19.5)
        .with_activity(ClimateActivity::Heating)
        .with_humidity(46)
        .with_fan(false)
        .with_plan(
            [
                ClimatePeriod::new(390, 21., "Morning"),
                ClimatePeriod::new(540, 18.5, "Away"),
                ClimatePeriod::new(1020, 22.5, "Evening"),
                ClimatePeriod::new(1350, 17., "Night"),
            ],
            1105,
        )
        .with_size(size);
    if !state.is_live() {
        card = card.with_activity(ClimateActivity::Idle);
    }
    Box::new(card.with_state(state))
}

fn cooling(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let live = state.is_live();
    let card = Thermostat::new("Studio", 71.)
        .with_range(60., 86., 1.)
        .with_now(77.)
        .with_mode(ClimateMode::Cool)
        .with_activity(ClimateActivity::Cooling)
        .with_humidity(58)
        .with_fan(true)
        .with_plan(
            [
                ClimatePeriod::new(420, 71., "Day"),
                ClimatePeriod::new(1260, 76., "Night"),
            ],
            840,
        )
        .with_size(size);
    // Beside the live ones: switched off, which shows what is measured.
    if live {
        Box::new(card)
    } else {
        Box::new(card.with_mode(ClimateMode::Off))
    }
}

fn lamp(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let on = state.is_live();
    let scenes = [
        ("Dinner", 35., 2400.),
        ("Reading", 75., 3000.),
        ("Work", 100., 5000.),
    ];
    let scenes = scenes.map(|(name, level, k)| LightScene::new(name, level).with_kelvin(k));
    Box::new(
        RoomLight::new("Dining table", 75.)
            .with_kelvin(3000., [2200., 6500.])
            .with_scenes(scenes)
            .with_on(on)
            .with_size(size),
    )
}

/// Subject and card.
pub const SAMPLES: &[(&str, Make)] = &[
    ("thermostat", thermostat),
    ("cooling", cooling),
    ("light", lamp),
];
