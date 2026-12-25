//! Films and sounds in files the player of macOS refuses, put into one it takes. The new file is
//! read back here by its tables. That the player really decodes it was tried on a Mac with a file
//! of every kind the documentation names.
#[cfg(target_os = "macos")]
use rusty_gui::media::rewrap_telling;
use rusty_gui::media::{Decoders, MediaError, Plan, Rewrapped, plan, rewrap};
use std::io::Cursor;

macro_rules! file {
    ($name:literal) => {
        include_bytes!(concat!("fixtures/media/", $name)).as_slice()
    };
}
const FILES: [(&str, &[u8]); 10] = [
    ("h264-aac.mkv", file!("h264-aac.mkv")),
    ("h264-mp3.avi", file!("h264-mp3.avi")),
    ("h264-aac.flv", file!("h264-aac.flv")),
    ("vp9-opus.webm", file!("vp9-opus.webm")),
    ("vp8-vorbis.webm", file!("vp8-vorbis.webm")),
    ("hev1.mp4", file!("hev1.mp4")),
    ("xvid.avi", file!("xvid.avi")),
    ("vorbis.mka", file!("vorbis.mka")),
    ("av1-aac.mp4", file!("av1-aac.mp4")),
    ("av1-aac-parts.mp4", file!("av1-aac-parts.mp4")),
];
/// What a Mac without a processor for AV1 has.
fn older() -> Decoders {
    let mut can = Decoders::ALL;
    can.av1 = false;
    can
}

fn convert(file: &[u8], can: Decoders) -> Result<(Vec<u8>, Rewrapped), MediaError> {
    let mut out = Cursor::new(Vec::new());
    let done = rewrap(&mut Cursor::new(file), &mut out, can, &|| false)?;
    Ok((out.into_inner(), done))
}

fn four(b: &[u8], at: usize) -> usize {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize
}
/// The content of the boxes named `path`, one inside the other.
fn boxes<'a>(mut from: Vec<&'a [u8]>, path: &[&[u8; 4]]) -> Vec<&'a [u8]> {
    for name in path {
        let mut found = vec![];
        for mut rest in from {
            while rest.len() >= 8 {
                let (mut size, mut head) = (four(rest, 0), 8);
                if size == 1 {
                    (size, head) = (four(rest, 12), 16);
                }
                if rest[4..8] == name[..] {
                    found.push(&rest[head..size]);
                }
                rest = &rest[size..];
            }
        }
        from = found;
    }
    from
}
/// A track of the new file: the name of its codec, its samples, and when each is shown.
struct Track<'a> {
    codec: String,
    samples: Vec<&'a [u8]>,
    /// In ticks, without what an edit leaves out at the start.
    times: Vec<i64>,
    scale: usize,
}
fn tracks(file: &[u8]) -> Vec<Track<'_>> {
    let read = |trak: &'_ [u8]| {
        let one = |path: &[&[u8; 4]]| boxes(vec![trak], path).first().map(|v| v.to_vec());
        let stbl = |name| one(&[b"mdia", b"minf", b"stbl", name]);
        let runs = |table: Vec<u8>| -> Vec<usize> {
            (0..four(&table, 4))
                .flat_map(|i| vec![four(&table, 12 + i * 8); four(&table, 8 + i * 8)])
                .collect()
        };
        let sizes = stbl(b"stsz").unwrap();
        let sizes: Vec<usize> = (0..four(&sizes, 8))
            .map(|i| match four(&sizes, 4) {
                0 => four(&sizes, 12 + i * 4),
                all => all,
            })
            .collect();
        let (groups, chunks) = (stbl(b"stsc").unwrap(), stbl(b"co64").unwrap());
        let mut samples = vec![];
        let mut group = 0;
        for chunk in 0..four(&chunks, 4) {
            while group + 1 < four(&groups, 4) && four(&groups, 8 + (group + 1) * 12) == chunk + 1 {
                group += 1;
            }
            let mut at = four(&chunks, 12 + chunk * 8);
            for _ in 0..four(&groups, 12 + group * 12) {
                let size = sizes[samples.len()];
                samples.push(&file[at..at + size]);
                at += size;
            }
        }
        assert_eq!(samples.len(), sizes.len());
        let lasts = runs(stbl(b"stts").unwrap());
        assert_eq!(lasts.len(), sizes.len());
        let shifts = stbl(b"ctts").map_or(vec![0; sizes.len()], runs);
        let edits = one(&[b"edts", b"elst"]).unwrap();
        let skipped = four(&edits, edits.len() - 8) as i64;
        let mut at = 0;
        let times = lasts.iter().zip(shifts).map(|(ticks, shift)| {
            let time = at + shift as i64 - skipped;
            at += *ticks as i64;
            time
        });
        Track {
            codec: String::from_utf8_lossy(&stbl(b"stsd").unwrap()[12..16]).into(),
            samples,
            times: times.collect(),
            scale: four(&one(&[b"mdia", b"mdhd"]).unwrap(), 20),
        }
    };
    boxes(vec![file], &[b"moov", b"trak"])
        .into_iter()
        .map(read)
        .collect()
}

#[test]
fn films_and_sounds_keep_every_packet_and_its_time() {
    // The codecs, how many pictures, and how long all sound is.
    for (name, codecs, pictures) in [
        ("h264-aac.mkv", &["avc1", "mp4a"][..], 10),
        ("h264-mp3.avi", &["avc1", ".mp3"], 10),
        ("h264-aac.flv", &["avc1", "mp4a"], 10),
        ("vp9-opus.webm", &["vp09", "Opus"], 10),
        ("vorbis.mka", &["vorb"], 0),
    ] {
        let file = FILES.iter().find(|f| f.0 == name).unwrap().1;
        let asked = plan(&mut Cursor::new(file), Decoders::ALL).unwrap();
        assert_eq!(asked, Plan::Rewrap, "{name}");
        let (made, done) = convert(file, Decoders::ALL).unwrap();
        assert!(done.left_out.is_empty() && done.sound, "{name}");
        assert_eq!(done.pictures, pictures > 0, "{name}");
        let tracks = tracks(&made);
        let found: Vec<&str> = tracks.iter().map(|t| &t.codec[..]).collect();
        assert_eq!(found, codecs, "{name}");
        for track in &tracks {
            let mut times = track.times.clone();
            times.sort_unstable();
            let tenth = track.scale as i64 / 10;
            if matches!(&track.codec[..], "avc1" | "vp09") {
                // Ten pictures a second, each once.
                assert_eq!(times.len(), pictures, "{name}");
                for (i, time) in times.iter().enumerate() {
                    let off = (time - tenth * i as i64).abs();
                    assert!(off <= track.scale as i64 / 500, "{name}: {times:?}");
                }
                if track.codec == "avc1" {
                    // Pictures that others are built from come first and are shown later.
                    assert_ne!(times, track.times, "{name}");
                    for sample in &track.samples {
                        let mut rest = *sample;
                        while !rest.is_empty() {
                            rest = &rest[4 + four(rest, 0)..];
                        }
                    }
                }
            } else {
                let end = *times.last().unwrap();
                assert!((8 * tenth..11 * tenth).contains(&end), "{name}: {end}");
            }
        }
    }
}

#[test]
fn a_name_the_player_does_not_know_is_exchanged_in_place() {
    let file = file!("hev1.mp4");
    let (made, _) = convert(file, Decoders::ALL).unwrap();
    let changed: Vec<usize> = (0..file.len()).filter(|i| file[*i] != made[*i]).collect();
    assert_eq!((made.len(), changed.len()), (file.len(), 2));
    assert_eq!(tracks_of_mp4(&made), "hvc1");
    let again = plan(&mut Cursor::new(&made[..]), Decoders::ALL).unwrap();
    assert_eq!(again, Plan::AsIs);
}
fn tracks_of_mp4(file: &[u8]) -> String {
    let path = [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd"];
    String::from_utf8_lossy(&boxes(vec![file], &path)[0][12..16]).into()
}

/// A recording that lost some sound: what follows would play too early.
#[test]
fn sound_after_a_hole_stays_with_its_picture() {
    let (made, _) = convert(file!("hole.mkv"), Decoders::ALL).unwrap();
    let path = [b"moov", b"trak", b"edts", b"elst"];
    let edits = boxes(vec![&made], &path)[1];
    // Milliseconds, and where in the sound they start.
    let edits: Vec<(usize, usize)> = (0..four(edits, 4))
        .map(|i| (four(edits, 8 + i * 12), four(edits, 12 + i * 12)))
        .collect();
    let nothing = u32::MAX as usize;
    let [(before, _), (hole, at), (after, from)] = edits[..] else {
        panic!("{edits:?}");
    };
    assert!(at == nothing && from != nothing, "{edits:?}");
    assert!((250..350).contains(&before), "{edits:?}");
    assert!((250..350).contains(&hole), "{edits:?}");
    assert!((350..500).contains(&after), "{edits:?}");
}

#[test]
fn a_person_is_told_which_codec_is_missing() {
    let none = Decoders::default();
    for (name, can, missing) in [
        ("vp8-vorbis.webm", none, "VP8"),
        ("av1-aac.mp4", none, "AV1"),
        ("xvid.avi", Decoders::ALL, "MPEG-4 with B-frames"),
        ("vp9-opus.webm", none, "VP9"),
    ] {
        let file = FILES.iter().find(|f| f.0 == name).unwrap().1;
        let error = convert(file, can).unwrap_err();
        assert!(matches!(&error, MediaError::Undecodable(_)), "{name}");
        let words = error.to_string();
        assert!(words.contains(missing), "{name}: {words}");
    }
    let mut text = Cursor::new(b"#EXTM3U\nhttps://example.com/a.ts");
    assert_eq!(plan(&mut text, none).unwrap(), Plan::AsIs);
    let error = rewrap(&mut text, &mut Cursor::new(vec![]), none, &|| false);
    assert!(matches!(error, Err(MediaError::Unknown)));
}

/// Neither has a decoder in the player of an older Mac. Every picture, its time and the sound stay.
#[cfg(target_os = "macos")]
#[test]
fn pictures_without_a_decoder_are_coded_again() {
    for (name, can, sound, height, a_second) in [
        ("vp8-vorbis.webm", Decoders::ALL, "vorb", 36, 10),
        ("av1-aac.mp4", older(), "mp4a", 64, 25),
        ("av1-aac-parts.mp4", older(), "mp4a", 64, 25),
    ] {
        let file = FILES.iter().find(|f| f.0 == name).unwrap().1;
        assert_eq!(plan(&mut Cursor::new(file), can).unwrap(), Plan::Rewrap);
        let far = std::cell::Cell::new(0.);
        let mut out = Cursor::new(vec![]);
        let tell = |done| {
            assert!((0. ..=1.).contains(&done));
            far.set(done);
            true
        };
        let done = rewrap_telling(&mut Cursor::new(file), &mut out, can, &tell).unwrap();
        assert!(done.left_out.is_empty() && done.sound && done.pictures);
        assert!(far.get() > 0.5, "{name}: {}", far.get());
        let made = out.into_inner();
        let [pictures, sounds] = &tracks(&made)[..] else {
            panic!("{name}");
        };
        assert_eq!((&pictures.codec[..], &sounds.codec[..]), ("avc1", sound));
        assert_eq!(pictures.samples.len(), 10, "{name}");
        let lasts = pictures.scale as i64 / a_second;
        for (i, time) in pictures.times.iter().enumerate() {
            assert!((time - i as i64 * lasts).abs() <= 1, "{name}: {time}");
        }
        // The size of a picture stands at the start of what describes it.
        let path = [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd"];
        let about = boxes(vec![&made], &path)[0];
        assert_eq!(four(about, 40), 64 << 16 | height, "{name}");
        assert!(sounds.samples.len() > 15, "{name}");
    }
}

#[test]
fn an_unfinished_download_plays_as_far_as_it_goes() {
    for name in [
        "h264-aac.mkv",
        "h264-mp3.avi",
        "h264-aac.flv",
        "vp9-opus.webm",
    ] {
        let file = FILES.iter().find(|f| f.0 == name).unwrap().1;
        let (made, _) = convert(&file[..file.len() * 2 / 3], Decoders::ALL).unwrap();
        let pictures = tracks(&made)[0].samples.len();
        assert!((1..10).contains(&pictures), "{name}: {pictures}");
    }
}

#[test]
fn closing_the_window_stops_the_work() {
    let mut out = Cursor::new(vec![]);
    let mut file = Cursor::new(file!("h264-aac.mkv"));
    let stopped = rewrap(&mut file, &mut out, Decoders::ALL, &|| true);
    assert!(matches!(stopped, Err(MediaError::Stopped)));
}

/// A film from a stranger may be broken on purpose.
#[test]
fn a_damaged_file_never_takes_the_app_down() {
    let mut seed = 7u64;
    let mut random = |most: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize % most
    };
    for (name, file) in FILES {
        // Coding pictures again takes the system a moment each time.
        let slow = ["vp8", "av1"].iter().any(|v| name.starts_with(v));
        for _ in 0..if slow { 40 } else { 200 } {
            let mut bad = file.to_vec();
            for _ in 0..=random(8) {
                // Most of what matters stands at the start.
                let within = if random(3) == 0 {
                    bad.len()
                } else {
                    bad.len().min(900)
                };
                bad[random(within)] = [0, 0xff, 0x80, random(256) as u8][random(4)];
            }
            bad.truncate(bad.len() - random(3) * random(bad.len() / 3));
            let _ = plan(&mut Cursor::new(&bad[..]), older());
            if let Ok((made, _)) = convert(&bad, older()) {
                // Descriptions and tables are of the size of what was read.
                assert!(made.len() < file.len() * 40, "{name}: {}", made.len());
            }
        }
    }
}
