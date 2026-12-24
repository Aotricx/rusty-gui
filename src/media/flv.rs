//! Flash video, also with the newer codecs that streaming programs record.
use super::MediaError;
use super::codec::{Pictures, Sounds};
use super::mux::{Mux, NO_LANGUAGE, Picture, Sound};
use super::source::Source;

#[derive(Default)]
struct Film {
    pictures: Option<usize>,
    sound: Option<usize>,
    size: (u32, u32),
}

pub(super) fn read(source: &mut Source<'_>, mux: &mut Mux<'_>) -> Result<(), MediaError> {
    let head = source.array::<9>()?;
    source.go_to(u32::from_be_bytes([head[5], head[6], head[7], head[8]]).into())?;
    let mut film = Film::default();
    let mut data = Vec::new();
    while source.left() >= 15 {
        source.go_on()?;
        // The size of the last tag and the head of the next.
        let [_, _, _, _, kind, a, b, c, t1, t2, t3, t0, ..] = source.array::<15>()?;
        let size = u32::from_be_bytes([0, a, b, c]);
        let time = i64::from(i32::from_be_bytes([t0, t1, t2, t3]));
        source.read(size.into(), &mut data)?;
        match kind {
            8 => film.sound(&data, time, mux)?,
            9 => film.picture(&data, time, mux)?,
            18 => film.about(&data),
            _ => {}
        }
    }
    Ok(())
}
impl Film {
    /// Width and height out of the notes of the recording program.
    fn about(&mut self, data: &[u8]) {
        let find = |name: &[u8]| {
            let at = data.windows(name.len()).position(|w| w == name)? + name.len();
            let [0, a, b, c, d, e, f, g, h] = *data.get(at..at + 9)? else {
                return None;
            };
            Some(f64::from_be_bytes([a, b, c, d, e, f, g, h]) as u32)
        };
        if let (Some(w), Some(h)) = (find(b"\0\x05width"), find(b"\0\x06height")) {
            self.size = (w, h);
        }
    }
    fn picture(&mut self, data: &[u8], time: i64, mux: &mut Mux<'_>) -> Result<(), MediaError> {
        let Some((&first, rest)) = data.split_first() else {
            return Ok(());
        };
        let key = first >> 4 & 7 == 1;
        let (codec, step, rest) = if first & 0x80 != 0 {
            let Some((name, rest)) = rest.split_first_chunk::<4>() else {
                return Ok(());
            };
            (*name, first & 15, rest)
        } else {
            match (first & 15, rest) {
                (7, [step, rest @ ..]) => (*b"avc1", *step, rest),
                (12, [step, rest @ ..]) => (*b"hvc1", *step, rest),
                (kind, _) => {
                    let name = match kind {
                        2 => "Sorenson H.263",
                        4 | 5 => "VP6",
                        3 | 6 => "Flash screen video",
                        _ => "an unknown codec",
                    };
                    self.pictures.get_or_insert_with(|| mux.none(true, name));
                    return Ok(());
                }
            }
        };
        // The older ones always have the distance to when the picture is shown.
        let moved = first & 0x80 == 0 || step == 1 && matches!(&codec, b"avc1" | b"hvc1");
        let (shift, rest) = match rest {
            [a, b, c, rest @ ..] if moved => (i32::from_be_bytes([*a, *b, *c, 0]) >> 8, rest),
            _ => (0, rest),
        };
        match step {
            0 if self.pictures.is_none() => {
                let config = rest.to_vec();
                let made = match &codec {
                    b"avc1" if config.len() > 6 => {
                        if self.size.0 == 0 {
                            self.size = (1280, 720);
                        }
                        Ok(Pictures::Avc(config))
                    }
                    b"hvc1" if config.len() > 22 => Ok(Pictures::Hevc(config)),
                    b"av01" if config.len() >= 4 => Ok(Pictures::Av1(config)),
                    b"vp09" => Ok(Pictures::Vp9),
                    b"vp08" => Err("VP8".to_owned()),
                    other => Err(super::avi::printable(other)),
                };
                self.pictures = Some(match made {
                    Ok(codec) => mux.pictures(Picture {
                        codec,
                        size: self.size,
                        shown: self.size,
                        turn: 0,
                        scale: 1000,
                        color: None,
                        language: NO_LANGUAGE,
                        unordered: false,
                    }),
                    Err(name) => mux.none(true, &name),
                });
                Ok(())
            }
            1 | 3 => match self.pictures {
                Some(to) => mux.picture(to, rest, time + i64::from(shift), Some(key), None),
                None => Ok(()),
            },
            _ => Ok(()),
        }
    }
    fn sound(&mut self, data: &[u8], time: i64, mux: &mut Mux<'_>) -> Result<(), MediaError> {
        let Some((&first, rest)) = data.split_first() else {
            return Ok(());
        };
        let ns = Some(time.saturating_mul(1_000_000));
        let channels = 1 + u16::from(first & 1);
        let rate = [5512, 11_025, 22_050, 44_100][usize::from(first >> 2 & 3)];
        let mut open = |codec| {
            *self.sound.get_or_insert_with(|| match codec {
                Ok(codec) => mux.sounds(Sound {
                    codec,
                    rate,
                    channels,
                    delay: 0,
                    language: NO_LANGUAGE,
                }),
                Err(name) => mux.none(false, name),
            })
        };
        match (first >> 4, rest) {
            (10, [0, config @ ..]) => {
                if config.len() >= 2 {
                    open(Ok(Sounds::Aac(config.to_vec())));
                }
                Ok(())
            }
            (10, [1, packet @ ..]) => match self.sound {
                Some(to) => mux.sound(to, packet, ns),
                None => Ok(()),
            },
            (2 | 14, packet) => {
                // The rate in the first packet is the true one.
                let to = open(Ok(Sounds::Mpeg));
                mux.sound(to, packet, ns)
            }
            (3, packet) => {
                let to = open(Ok(Sounds::Pcm {
                    bits: if first & 2 == 0 { 8 } else { 16 },
                    float: false,
                    big: false,
                }));
                mux.sound(to, packet, ns)
            }
            (kind, _) => {
                open(Err(match kind {
                    4..=6 => "Nellymoser",
                    7 | 8 => "G.711",
                    11 => "Speex",
                    _ => "an unknown codec",
                }));
                Ok(())
            }
        }
    }
}
