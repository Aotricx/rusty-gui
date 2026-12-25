//! A film of twelve seconds, made for this example, and one that stands still for pictures.
use rusty_gui::{
    files::PickedFile,
    image::ImageData,
    media::{Playback, PlayerCommand, PlayerStage, PlayerStatus},
};
use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

/// VP9 and Opus, which browsers, GStreamer and, once rewrapped, macOS play.
pub fn film() -> PickedFile {
    let bytes: &[u8] = include_bytes!("lagoon.webm");
    PickedFile::from_bytes("lagoon.webm", bytes)
}

/// Shows one picture of the film without a decoder.
pub struct Still {
    status: PlayerStatus,
    picture: Option<Arc<ImageData>>,
}
impl Still {
    pub fn new(sound: bool, failed: bool) -> Self {
        static READ: OnceLock<Option<Arc<ImageData>>> = OnceLock::new();
        let picture = READ.get_or_init(|| {
            let jpeg = include_bytes!("lagoon.jpg");
            rusty_gui::image::decode(jpeg).ok().map(Arc::new)
        });
        let picture = picture.clone();
        let picture = picture.filter(|_| !sound && !failed);
        Self {
            status: PlayerStatus {
                stage: if failed {
                    PlayerStage::Failed("This computer has no decoder for VP8.".into())
                } else {
                    PlayerStage::Paused
                },
                waiting: false,
                at: Duration::from_secs(4),
                length: Some(Duration::from_secs(12)),
                size: picture.as_ref().map(|p| (p.width(), p.height())),
                silent: false,
            },
            picture,
        }
    }
}
impl Playback for Still {
    fn command(&mut self, command: PlayerCommand) {
        if let PlayerCommand::Seek(to) = command {
            self.status.at = to;
        }
    }
    fn status(&mut self) -> PlayerStatus {
        self.status.clone()
    }
    fn picture(&mut self) -> Option<Arc<ImageData>> {
        self.picture.clone()
    }
}
