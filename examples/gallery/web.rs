//! Only the split gallery waits for the browser to confirm a tab. The current
//! samples stay usable until the requested part is ready, even on a lost link.
use super::*;

#[derive(Default)]
pub(super) struct NavigationState {
    current: Option<String>,
    requested: Option<String>,
    pub(super) changed: bool,
}

impl GalleryApp {
    pub(crate) fn start_navigation(&mut self) {
        if option_env!("GALLERY_PART").is_some() && !self.inline {
            self.web.current = Some(self.tabs.selected().unwrap_or_default().to_owned());
            self.web.changed = true;
        }
    }

    pub(super) fn request_page(&mut self) {
        let Some(current) = &self.web.current else {
            return;
        };
        if self.tabs.take_changed() {
            self.web.requested = self.tabs.selected().map(str::to_owned);
            self.tabs.set_selected(current);
        } else if GLANCE && self.samples.shelf.take_changed() {
            if let Some(old) = self.shelf {
                self.web.requested = self
                    .samples
                    .shelf
                    .selected()
                    .map(|id| format!("glance-{id}"));
                self.samples.shelf.set_selected(glance::SHELVES[old].0);
            }
        }
    }

    // The portable save buffer carries only changes. Sample edits never
    // leave their instance, and nothing is written to browser storage.
    pub(crate) fn changes(&mut self) -> String {
        if self.web.current.is_none() || (!self.web.changed && self.web.requested.is_none()) {
            return String::new();
        }
        self.web.changed = false;
        let s = self.samples.selector.selection();
        format!(
            "{}|{}|{:?}|{:?}|{:?}|{}|{}|{}",
            self.web.requested.take().unwrap_or_default(),
            BUILTIN_PRESETS[s.preset_index].id,
            s.mode,
            s.corners,
            s.density,
            s.reduced_motion,
            s.lively_motion,
            s.custom_accent.as_deref().unwrap_or_default()
        )
    }

    pub(crate) fn apply_choices(&mut self, choices: &str) {
        let mut fields = choices.split('|');
        let Some(preset) = fields.next() else { return };
        let Some(index) = BUILTIN_PRESETS.iter().position(|p| p.id == preset) else {
            return;
        };
        let mut s = self.samples.selector.selection().clone();
        if index != s.preset_index {
            s.corners = BUILTIN_PRESETS[index].default_corners;
            s.custom_accent = None;
            s.preset_index = index;
        }
        s.mode = if fields.next() == Some("Dark") {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        // A change from the site names only the preset and mode.
        if let Some(corners) = fields.next() {
            s.corners = match corners {
                "Square" => CornerStyle::Square,
                "Sharp" => CornerStyle::Sharp,
                "Round" => CornerStyle::Round,
                "Circle" => CornerStyle::Circle,
                _ => CornerStyle::Soft,
            };
            s.density = if fields.next() == Some("Compact") {
                Density::Compact
            } else {
                Density::Comfortable
            };
            s.reduced_motion = fields.next() == Some("true");
            s.lively_motion = fields.next() == Some("true");
            s.custom_accent = fields.next().filter(|v| !v.is_empty()).map(str::to_owned);
        }
        let samples = &mut self.samples;
        samples.selector = std::mem::take(&mut samples.selector).with_selection(s);
        let s = samples.selector.selection().clone();
        let seed = s
            .custom_accent
            .as_deref()
            .unwrap_or(BUILTIN_PRESETS[index].accent_hex);
        if let Some(color) = Color::from_hex(seed) {
            samples.picker.set_value(color);
            samples.picker.take_changed();
        }
        self.restyle(s);
        self.web.changed = true;
    }

    pub(crate) fn visit(&mut self, route: &str) {
        if self.web.current.is_none() || !holds(sections::part(route)) {
            return;
        }
        let shelf = glance::shelf(route);
        let section = if shelf.is_some() { "glance" } else { route };
        if !self.tabs.set_selected(section) {
            return;
        }
        self.web.current = Some(section.to_owned());
        self.leave_page();
        self.focus = Some(self.tabs.id());
        if section == "glance" {
            self.samples
                .shelf
                .set_selected(glance::SHELVES[shelf.unwrap_or_default()].0);
            if shelf.is_some() {
                self.focus = Some(self.samples.shelf.id());
            }
        }
    }
}
