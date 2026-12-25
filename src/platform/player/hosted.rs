//! The `<video>` of a page, or the player of a phone. The host shows its picture where the scene says,
//! so no pixel comes here.
use crate::{
    image::ImageData,
    media::{Playback, PlayerCommand, PlayerSource as Source, PlayerStage, PlayerStatus},
    platform::portable::calls::{self, Ask},
};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

// What a host does or answers. The numbers are part of `mobile/ABI.md`.
const REFUSED: &str = if cfg!(target_arch = "wasm32") {
    "This browser cannot play the file."
} else {
    "This device cannot play the file."
};
const PLAY: i32 = 1;
const PAUSE: i32 = 2;
const SEEK: i32 = 3;
const VOLUME: i32 = 4;
const RATE: i32 = 5;
const CLOSE: i32 = 6;
/// 1 ready, 2 running, 4 waiting, 8 at the end, 16 failed.
const FLAGS: i32 = 10;
const AT: i32 = 11;
/// Seconds, negative when unknown.
const LENGTH: i32 = 12;
const WIDTH: i32 = 13;
const HEIGHT: i32 = 14;
/// Another number when the scene must be shown again for a new picture. A host whose pictures move by
/// themselves, on a layer of their own, always answers the same one.
const FRAME: i32 = 15;

pub(super) struct Element {
    id: u32,
    /// Until the file is open, and what went wrong with it.
    failed: Rc<RefCell<Option<String>>>,
    /// Keeps the file.
    _source: Source,
    shown: Option<(f64, Arc<ImageData>)>,
}
impl Element {
    pub fn open(source: &Source) -> Self {
        let id = calls::number();
        let failed = Rc::new(RefCell::new(None));
        let (file, address) = match source {
            Source::Address(address) => (0, address.clone()),
            Source::File(file) => match (file.host_id(), file.path().and_then(|p| p.to_str())) {
                (Some(id), _) => (id, String::new()),
                (None, path) => (0, path.unwrap_or_default().to_owned()),
            },
        };
        let why = failed.clone();
        calls::ask(
            Ask::Media,
            id,
            f64::from(file),
            0.,
            address.as_bytes(),
            move |answer| *why.borrow_mut() = answer.err(),
        );
        Self {
            id,
            failed,
            _source: source.clone(),
            shown: None,
        }
    }
    fn call(&self, what: i32, value: f64) -> f64 {
        calls::media(self.id, what, value)
    }
    fn size(&self) -> Option<(u32, u32)> {
        let (w, h) = (self.call(WIDTH, 0.) as u32, self.call(HEIGHT, 0.) as u32);
        (w > 0 && h > 0).then_some((w, h))
    }
}
impl Drop for Element {
    fn drop(&mut self) {
        self.call(CLOSE, 0.);
    }
}
impl Playback for Element {
    fn command(&mut self, command: PlayerCommand) {
        match command {
            PlayerCommand::Play => self.call(PLAY, 0.),
            PlayerCommand::Pause => self.call(PAUSE, 0.),
            PlayerCommand::Seek(to) => self.call(SEEK, to.as_secs_f64()),
            PlayerCommand::Volume(v) => self.call(VOLUME, f64::from(v)),
            PlayerCommand::Rate(v) => self.call(RATE, f64::from(v)),
            // The host scales it.
            PlayerCommand::Shown(..) => 0.,
        };
    }
    fn titled(&mut self, title: &str) {
        calls::note(Ask::Title, self.id, 0., title.as_bytes());
    }
    fn status(&mut self) -> PlayerStatus {
        let flags = self.call(FLAGS, 0.) as u32;
        let time = |v: f64| Duration::try_from_secs_f64(v).unwrap_or_default();
        let length = self.call(LENGTH, 0.);
        let stage = if flags & 16 != 0 {
            let why = self.failed.borrow().clone();
            PlayerStage::Failed(why.unwrap_or(REFUSED.into()))
        } else if flags & 1 == 0 {
            PlayerStage::Opening
        } else if flags & 8 != 0 {
            PlayerStage::Ended
        } else if flags & 2 != 0 {
            PlayerStage::Playing
        } else {
            PlayerStage::Paused
        };
        PlayerStatus {
            stage,
            waiting: flags & 4 != 0,
            at: time(self.call(AT, 0.)),
            length: (length > 0.).then(|| time(length)),
            size: self.size(),
            silent: false,
            converted: None,
        }
    }
    fn picture(&mut self) -> Option<Arc<ImageData>> {
        let frame = self.call(FRAME, 0.);
        if self.shown.as_ref().is_none_or(|(was, _)| *was != frame) {
            // A new number tells the scene that there is something new to show.
            let (w, h) = self.size()?;
            self.shown = Some((frame, Arc::new(ImageData::hosted(w, h, self.id))));
        }
        self.shown.as_ref().map(|(_, image)| image.clone())
    }
}
