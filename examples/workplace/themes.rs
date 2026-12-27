//! Every theme to try: a click uses it, the star keeps it in front, and Undo goes back.
use super::{data::*, parts::*, settings::Appearance};
use rusty_gui::{
    ThemeSelection,
    prelude::*,
    theme_presets::{BUILTIN_PRESETS, ThemePreset},
};

fn key(preset: &ThemePreset, mode: ThemeMode) -> String {
    let mode = if mode == ThemeMode::Dark {
        "dark"
    } else {
        "light"
    };
    format!("{}/{mode}", preset.id)
}
/// The position of the preset, and light or dark.
fn meant(key: &str) -> Option<(usize, ThemeMode)> {
    let (id, mode) = key.split_once('/')?;
    let at = BUILTIN_PRESETS.iter().position(|p| p.id == id)?;
    let dark = mode == "dark";
    Some((
        at,
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
    ))
}

pub struct Themes {
    desk: Desk,
    look: Appearance,
    columns: Shared<PageColumns>,
    find: Shared<SearchField>,
    modes: Shared<SegmentedControl>,
    tiles: Vec<(String, Shared<ThemeTile>)>,
    grid: Slot,
    now: Option<String>,
}
impl Themes {
    pub fn new(desk: Desk, look: Appearance) -> (Self, impl Widget + 'static) {
        let s = space();
        let modes = ["All", "Dark", "Light"].map(|m| SegmentOption::new(m, m));
        let find = SearchField::new()
            .with_label("Find a theme")
            .with_placeholder("Name or color");
        let find = shared(find);
        let modes = shared(SegmentedControl::new(modes.to_vec()).with_label("Kind of theme"));
        let grid = slot(Space::fill());
        let head = Responsive::new(
            Column::new()
                .with_gap(s.s3)
                .push_sized(find.clone(), rest())
                .push_sized(modes.clone(), rest()),
            Row::new()
                .with_gap(s.s3)
                .push_sized(find.clone(), rest())
                .push_sized(modes.clone(), Sizing::fixed(s.s8 * 8., s.s8)),
        );
        // The bar for scrolling has the margin of the page, not the stars of the last column.
        let body = Column::new()
            .push_sized(page(head, 880.), rest())
            .push_sized(grid.clone(), Sizing::fill());
        let columns = beyond(PageColumn::new("Themes", body));
        let themes = Self {
            desk,
            look,
            columns: columns.clone(),
            find,
            modes,
            tiles: vec![],
            grid,
            now: None,
        };
        (themes, columns)
    }

    /// Favorites first, each group in the order of the presets.
    fn fill(&mut self) {
        let query = self.find.borrow().value().trim().to_lowercase();
        let wanted = self.modes.borrow().selected().unwrap_or("All").to_owned();
        let data = self.desk.store.borrow();
        let liked = &data.settings.favorite_themes;
        let mut found = vec![];
        for (at, preset) in BUILTIN_PRESETS.iter().enumerate() {
            let words = format!("{} {}", preset.name, preset.description).to_lowercase();
            for (mode, name) in [(ThemeMode::Dark, "Dark"), (ThemeMode::Light, "Light")] {
                if words.contains(&query) && (wanted == "All" || wanted == name) {
                    found.push((
                        at,
                        mode,
                        format!("{}, {}", preset.name, name.to_lowercase()),
                    ));
                }
            }
        }
        found.sort_by_key(|(at, mode, _)| !liked.contains(&key(&BUILTIN_PRESETS[*at], *mode)));
        self.tiles = found
            .into_iter()
            .map(|(preset_index, mode, name)| {
                let key = key(&BUILTIN_PRESETS[preset_index], mode);
                let theme = ThemeSelection {
                    mode,
                    preset_index,
                    ..ThemeSelection::default()
                };
                let mut tile = ThemeTile::new(&key, name, theme.build_theme().palette);
                tile.set_flags(self.now.as_ref() == Some(&key), liked.contains(&key));
                (key, shared(tile))
            })
            .collect();
        drop(data);
        if self.tiles.is_empty() {
            let hint = "Try another word, such as green or calm.";
            return put(&self.grid, EmptyState::new("No matching themes", hint));
        }
        let mut grid = Grid::fitting(240.).with_gap(space().s3);
        for (_, tile) in &self.tiles {
            grid = grid.push(tile.clone());
        }
        put(&self.grid, Scrollable::new(page(grid, 880.)));
    }

    /// The same tiles with new marks, so that the keyboard stays on the one that was pressed.
    fn mark(&self) {
        let data = self.desk.store.borrow();
        for (key, tile) in &self.tiles {
            let liked = data.settings.favorite_themes.contains(key);
            tile.borrow_mut()
                .set_flags(self.now.as_ref() == Some(key), liked);
        }
    }
}
impl Screen for Themes {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, _: &Target) {
        self.fill();
    }
    fn refresh(&mut self) {
        self.mark();
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        let (at, mode) = self.look.now(root);
        let now = Some(key(&BUILTIN_PRESETS[at], mode));
        if self.now != now {
            self.now = now;
            self.mark();
            root.repaint();
        }
        if self.find.borrow_mut().take_changed() | self.modes.borrow_mut().take_changed() {
            self.fill();
            root.repaint();
        }
        let action = (self.tiles.iter()).find_map(|(_, tile)| tile.borrow_mut().take_action());
        match action {
            Some(ThemeTileAction::Select(key)) => {
                let Some((to, kind)) = meant(&key).filter(|_| self.now.as_ref() != Some(&key))
                else {
                    return;
                };
                let mut data = self.desk.store.borrow_mut();
                data.wanted_look = Some((to, kind));
                let undo = data.undoable(move |data| data.wanted_look = Some((at, mode)));
                let name = BUILTIN_PRESETS[to].name;
                self.desk
                    .say(format!("{name} is your theme now"), Some(undo));
            }
            Some(ThemeTileAction::Favorite(key, liked)) => {
                let mut data = self.desk.store.borrow_mut();
                if liked {
                    data.settings.favorite_themes.insert(key);
                } else {
                    data.settings.favorite_themes.remove(&key);
                }
                data.changed();
            }
            None => {}
        }
    }
}
