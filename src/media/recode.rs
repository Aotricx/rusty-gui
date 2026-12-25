//! Pictures the player of the system has no decoder for, decoded here or by a part of the system
//! that its player leaves alone, and coded again as a kind every Apple device plays.
use super::codec::{Color, Pictures};
use super::mux::Picture;
use super::{Decoders, vp8};
#[cfg(any(target_os = "macos", target_os = "ios"))]
use crate::platform::recode as system;
use system::{About, Coded, Raw, Recoder};

/// What VP8 means when its file says nothing: BT.601.
const VP8: Color = Color {
    primaries: 6,
    transfer: 6,
    matrix: 6,
    full: false,
};

pub(super) struct Recode {
    vp8: Option<vp8::Decoder>,
    to: Recoder,
    /// The colors of what comes out.
    pub color: Option<Color>,
}
impl Recode {
    pub fn new(p: &Picture, can: Decoders) -> Option<Self> {
        let is_vp8 = matches!(p.codec, Pictures::Vp8);
        let color = p.color.or(is_vp8.then_some(VP8));
        let about = About {
            scale: p.scale,
            color: color.map(|c| [c.primaries, c.transfer, c.matrix]),
            full: color.is_some_and(|c| c.full),
        };
        let to = match &p.codec {
            Pictures::Vp8 if can.vp8 => Recoder::new(about)?,
            Pictures::Av1(config) if can.av1_recoded => Recoder::av1(config, p.size, about)?,
            _ => return None,
        };
        Some(Self {
            vp8: is_vp8.then(vp8::Decoder::new),
            to,
            color,
        })
    }
    /// Takes the next packet. Answers `false` when it is of no use to go on.
    pub fn put(&mut self, data: &[u8], time: i64) -> bool {
        let Some(vp8) = &mut self.vp8 else {
            return self.to.decode(data, time);
        };
        // A packet without a picture is one for later pictures, or it is damaged.
        vp8.decode(data).is_none_or(|picture| {
            let planes = picture.planes.each_ref();
            let raw = Raw {
                size: picture.size,
                planes: planes.map(|p| (&p.data[..], p.stride)),
            };
            self.to.draw(&raw, time)
        })
    }
    pub fn take(&mut self) -> Vec<Coded> {
        self.to.take()
    }
    /// Waits for what is still on its way.
    pub fn finish(&mut self) {
        self.to.finish();
    }
    /// See [`Recoder::entry`].
    pub fn entry(&self) -> Option<system::Entry> {
        self.to.entry()
    }
}

/// Elsewhere the player of the system decodes them, or nothing does.
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
mod system {
    #[allow(dead_code)]
    pub struct Raw<'a> {
        pub size: (usize, usize),
        pub planes: [(&'a [u8], usize); 3],
    }
    pub struct Coded {
        pub data: Vec<u8>,
        pub time: i64,
        pub alone: bool,
    }
    #[allow(dead_code)]
    pub struct About {
        pub scale: u32,
        pub color: Option<[u8; 3]>,
        pub full: bool,
    }
    pub struct Entry {
        pub name: [u8; 4],
        pub size: (u32, u32),
        pub config: ([u8; 4], Vec<u8>),
    }
    /// There is none.
    pub enum Recoder {}
    impl Recoder {
        pub fn new(_: About) -> Option<Self> {
            None
        }
        pub fn av1(_: &[u8], _: (u32, u32), _: About) -> Option<Self> {
            None
        }
        pub fn decode(&mut self, _: &[u8], _: i64) -> bool {
            match *self {}
        }
        pub fn draw(&mut self, _: &Raw<'_>, _: i64) -> bool {
            match *self {}
        }
        pub fn take(&mut self) -> Vec<Coded> {
            match *self {}
        }
        pub fn finish(&mut self) {
            match *self {}
        }
        pub fn entry(&self) -> Option<Entry> {
            match *self {}
        }
    }
}
