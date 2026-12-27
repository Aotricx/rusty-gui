//! Pair system appearances and mark favorites independently of selection.
use super::responsive;
use rusty_gui::prelude::*;
pub(crate) fn main() -> Result<(), Box<dyn std::error::Error>> {
    responsive::show("Appearance", (640, 360), |theme, phone| {
        let mut tiles = Vec::new();
        let mut grid = Grid::new(if phone { 1 } else { 2 }).with_gap(theme.spacing.s4);
        let mut selected = 0;
        for (i, preset) in BUILTIN_PRESETS.iter().enumerate().take(5) {
            let sample = |mode| {
                ThemeSelection {
                    preset_index: i,
                    mode,
                    ..Default::default()
                }
                .build_theme()
                .palette
            };
            let mut tile = ThemeTile::new(preset.id, preset.name, sample(ThemeMode::Light))
                .with_alternate(sample(ThemeMode::Dark));
            tile.set_flags(i == selected, i == 2);
            let tile = shared(tile);
            grid = grid.push(tile.clone());
            tiles.push((tile, i == 2));
        }
        WindowRoot::new(Scrollable::new(
            Container::new(grid).with_padding(Insets::all(theme.spacing.s2)),
        ))
        .on_event(move |_, _| {
            for (i, (tile, favorite)) in tiles.iter_mut().enumerate() {
                match tile.borrow_mut().take_action() {
                    Some(ThemeTileAction::Select(_)) => selected = i,
                    Some(ThemeTileAction::Favorite(_, value)) => *favorite = value,
                    None => {}
                }
            }
            for (i, (tile, favorite)) in tiles.iter().enumerate() {
                tile.borrow_mut().set_flags(i == selected, *favorite);
            }
        })
    })
}
