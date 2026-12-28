//! A film, a document, and files that come and go: chosen, dropped, shown and saved.
use super::*;
use rusty_gui::{
    files::{FileError, PartError, PickedFile, SaveFile, Transfer, TransferOptions},
    media::Player,
};
use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll, Waker},
};

#[path = "../pdf_view/notes.rs"]
mod notes;
#[path = "../media_player/sample.rs"]
#[allow(dead_code)]
pub(crate) mod sample;

const DOCUMENT: &[u8] = include_bytes!("../pdf_view/lagoon.pdf");

enum Work {
    Idle,
    Choosing(files::Reply<Vec<PickedFile>>),
    Saving(
        Transfer,
        Pin<Box<dyn Future<Output = Result<(), FileError>>>>,
    ),
}

pub(crate) struct Media {
    pub(super) player: MediaPlayer,
    pub(super) paper: PdfView,
    pub(super) zone: DropZone,
    pub(super) state: Badge,
    pub(super) progress: ProgressBar,
    pub(super) save: Button,
    pub(super) cancel: Button,
    /// Whether the film plays. A picture of the gallery has one that stands still.
    pub(crate) plays: bool,
    opened: bool,
    file: Option<PickedFile>,
    work: Work,
    /// The film has the whole window.
    pub(super) whole: bool,
}
impl Media {
    pub(super) fn new() -> Self {
        Self {
            player: MediaPlayer::new("A day at the lagoon", sample::Still::new(false, false)),
            paper: notes::annotated(DOCUMENT),
            zone: DropZone::new("Film, sound or PDF").with_browse(true),
            state: Badge::new(""),
            progress: ProgressBar::new(0., 1.).with_label("Saving"),
            save: Button::new("Save a copy"),
            cancel: Button::new("Cancel"),
            plays: false,
            opened: false,
            file: None,
            work: Work::Idle,
            whole: false,
        }
    }
    /// Begins with the player of the system, on the first visit of the page.
    pub(super) fn begin(&mut self) {
        self.opened = true;
        // Only the gallery part that opens this page needs to download the film.
        let file = sample::film();
        if self.plays {
            self.player = MediaPlayer::open("A day at the lagoon", &file).with_full_screen();
        }
        self.file = Some(file);
        self.rest("A sample");
    }
    fn rest(&mut self, said: &str) {
        self.work = Work::Idle;
        self.save.set_disabled(false);
        self.cancel.set_disabled(true);
        let Some(file) = &self.file else { return };
        let kilobytes = file.size().div_ceil(1024);
        self.state = Badge::new(format!("{said}   ·   {}   ·   {kilobytes} KB", file.name()))
            .with_live(LivePoliteness::Polite);
    }
    fn take(&mut self, files: Vec<PickedFile>) {
        let Some(file) = files.into_iter().next() else {
            return self.rest("Nothing chosen");
        };
        let name = file.name().to_owned();
        if file.media_type() == "application/pdf" {
            self.paper = PdfView::open(&file);
        } else if self.plays {
            let player = MediaPlayer::new(name, Player::open(&file));
            self.player = if file.media_type().starts_with("audio/") {
                player.sound_only()
            } else {
                player.with_full_screen()
            };
        }
        self.whole = false;
        self.file = Some(file);
        self.progress.set_value(0.);
        self.rest("Chosen");
    }
    fn begin_saving(&mut self) {
        let Some(file) = self.file.clone() else {
            return;
        };
        let transfer = Transfer::new();
        let follow = transfer.clone();
        let work = async move {
            let to = SaveFile::in_downloads(file.name(), Some(file.size())).await?;
            // The parts come from the file here. An app asks its server for them instead.
            let part = |at, len| {
                let read = file.read(at, len);
                async move { read.await.map_err(PartError::from) }
            };
            let options = TransferOptions::default().with_part(64 * 1024);
            follow.receive(&to, file.size(), options, part).await?;
            to.finish().await.map(|_| ())
        };
        self.state = Badge::new("Saving…");
        self.save.set_disabled(true);
        self.cancel.set_disabled(false);
        self.work = Work::Saving(transfer, Box::pin(work));
    }
    pub(super) fn wants_tick(&self) -> bool {
        self.player.wants_tick() || self.paper.wants_tick() || !matches!(self.work, Work::Idle)
    }
    /// Whether the page was opened and its document is not there yet.
    pub(super) fn is_reading(&self) -> bool {
        self.opened && self.paper.wants_tick()
    }
    /// After every event. Whether there is something to wait for.
    pub(super) fn go_on(&mut self) -> bool {
        while let Some(event) = self.player.take_event() {
            if let MediaPlayerEvent::FullScreen(on) = event {
                self.whole = on;
            }
        }
        while self.paper.take_event().is_some() {}
        while let Some((key, _)) = self.paper.take_mark_action() {
            self.state = Badge::new(match key {
                0 => "Field guide",
                2 => "Check the tide table",
                _ => "Add a diagram",
            });
        }
        if let Some(files) = self.zone.take_dropped() {
            self.take(files.into_files());
        }
        if self.zone.take_browse_requested() {
            self.work = Work::Choosing(FileDialog::new().choose_files());
        }
        if self.save.was_clicked() {
            self.begin_saving();
        }
        let cancelled = self.cancel.was_clicked();
        match &mut self.work {
            Work::Idle => return false,
            Work::Choosing(reply) => match reply.take() {
                None => {}
                Some(Ok(files)) => self.take(files),
                Some(Err(why)) => self.rest(&why.to_string()),
            },
            Work::Saving(transfer, work) => {
                if cancelled {
                    transfer.cancel();
                }
                let done = work.as_mut().poll(&mut Context::from_waker(Waker::noop()));
                self.progress.set_value(transfer.progress().fraction());
                match done {
                    Poll::Pending => {}
                    Poll::Ready(Ok(())) => self.rest("Saved in your downloads"),
                    Poll::Ready(Err(why)) => self.rest(&why.to_string()),
                }
            }
        }
        !matches!(self.work, Work::Idle)
    }
}

pub(super) fn page() -> Page {
    [
        vec![
            panel("Player", vec![full(linked!(media.player))]),
            panel(
                "Files",
                vec![
                    full(linked!(media.zone)),
                    flow(vec![linked!(media.state)]),
                    full(linked!(media.progress)),
                    flow(vec![linked!(media.save), linked!(media.cancel)]),
                ],
            ),
        ],
        vec![panel("PDF", vec![full(linked!(media.paper))])],
    ]
}
