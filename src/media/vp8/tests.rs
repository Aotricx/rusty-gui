//! The decoder was compared picture by picture with the 18 official test files of VP8 and with
//! ffmpeg. This film has what most do: movements to a part of a pixel, and a size that is not a
//! multiple of 16.
use super::Decoder;

const FILM: &[u8] = include_bytes!("../../../tests/fixtures/media/vp8.ivf");

fn packets(film: &[u8]) -> Vec<Vec<u8>> {
    let (mut rest, mut out) = (&film[32..], vec![]);
    while let Some(size) = rest.first_chunk::<4>() {
        let size = u32::from_le_bytes(*size) as usize;
        out.push(rest[12..12 + size].to_vec());
        rest = &rest[12 + size..];
    }
    out
}

#[test]
fn every_picture_is_the_one_other_decoders_show() {
    let mut decoder = Decoder::new();
    let (mut shown, mut sum) = (0, 0xcbf2_9ce4_8422_2325_u64);
    for packet in packets(FILM) {
        let Some(picture) = decoder.decode(&packet) else {
            continue;
        };
        shown += 1;
        let (w, h) = picture.size;
        assert_eq!((w, h), (98, 66));
        for (plane, by) in picture.planes.iter().zip([1, 2, 2]) {
            for row in plane.data.chunks_exact(plane.stride).take(h.div_ceil(by)) {
                for v in &row[..w.div_ceil(by)] {
                    sum = (sum ^ u64::from(*v)).wrapping_mul(0x100_0000_01b3);
                }
            }
        }
    }
    // Of the pictures as ffmpeg decodes them.
    assert_eq!((shown, sum), (30, 0x22ae_3be8_f495_bc1a));
}

/// A film from a stranger may be broken on purpose.
#[test]
fn damaged_pictures_never_take_the_app_down() {
    let film = packets(FILM);
    let mut seed = 5u64;
    let mut random = |most: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize % most
    };
    for _ in 0..60 {
        let mut decoder = Decoder::new();
        for packet in &film {
            let mut packet = packet.clone();
            if random(3) == 0 {
                // Sizes and the first decisions stand at the start.
                let within = [packet.len(), packet.len().min(12)][random(2)];
                // The size itself stays small, so that the test does.
                match random(within) {
                    at @ (0..6 | 10..) => packet[at] = random(256) as u8,
                    at => packet[at] ^= 1 << random(4),
                }
                packet.truncate(packet.len() - random(2) * random(packet.len()));
            }
            decoder.decode(&packet);
        }
    }
}

/// A film a stranger wrote. Three packets, so that damage also reaches what a picture takes from
/// the ones before.
#[test]
fn a_damaged_film_is_harmless() {
    let all = packets(FILM);
    let join = |packets: &[Vec<u8>]| -> Vec<u8> {
        let with_size = |p: &Vec<u8>| [&(p.len() as u16).to_be_bytes()[..], p].concat();
        packets.iter().flat_map(with_size).collect()
    };
    crate::broken_input::check("vp8", 150, vec![join(&all[..3]), join(&all[..1])], |data| {
        let (mut decoder, mut rest) = (Decoder::new(), data);
        while let Some((size, more)) = rest.split_first_chunk::<2>() {
            let size = usize::from(u16::from_be_bytes(*size)).min(more.len());
            let _ = decoder.decode(&more[..size]);
            rest = &more[size..];
        }
    });
}
