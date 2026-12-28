//! One compiled expression per example, shared by the static site and the portable host.
#[cfg(not(target_arch = "wasm32"))]
use crate::gallery::media::sample as media;
use rusty_gui::prelude::*;
#[cfg(target_arch = "wasm32")]
#[path = "../media_player/sample.rs"]
#[allow(dead_code)]
mod media;
mod samples;
pub use samples::samples;

pub struct Sample {
    pub name: &'static str,
    pub code: &'static str,
    pub words: &'static str,
    pub shelf: Option<&'static str>,
    pub disabled: Option<fn() -> Box<dyn Widget>>,
    pub make: fn(GlanceSize, GlanceState) -> Box<dyn Widget>,
}

pub type Preview = WindowRoot<Container<Box<dyn Widget>>>;

impl Sample {
    pub fn preview(&self, size: GlanceSize, state: GlanceState, disabled: bool) -> Preview {
        // The film belongs to the gallery. A headless host has no video decoder.
        let widget: Box<dyn Widget> = if self.name == "MediaPlayer" {
            #[cfg(target_arch = "wasm32")]
            let player = rusty_gui::media::Player::open(&media::film());
            #[cfg(not(target_arch = "wasm32"))]
            let player = media::Still::new(false, false);
            Box::new(MediaPlayer::new("Lagoon", player))
        } else {
            match self.disabled {
                Some(make) if disabled => make(),
                _ => (self.make)(size, state),
            }
        };
        let mut frame = Container::new(widget);
        frame.spec.align_x = Alignment::Center;
        frame.spec.align_y = Alignment::Center;
        if matches!(
            self.name,
            "ApplicationHost" | "AnimatedImage" | "TextResponse" | "StreamingText"
        ) {
            frame = frame.with_fill();
        }
        if self.shelf.is_some() {
            let ideal = size.ideal_size();
            frame.spec.max_width = Some(ideal.width);
            frame.spec.max_height = Some(ideal.height);
        }
        WindowRoot::new(frame).with_margin(
            if matches!(self.name, "WindowRoot" | "DateRangePicker" | "Calendar") {
                0.
            } else {
                Theme::default_light().spacing.s3
            },
        )
    }
}
