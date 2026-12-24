//! MP4 files the player reads, except that it does not like a name in them. Those names are
//! exchanged and the rest stays as it is.
use super::source::Source;
use super::{Decoders, MediaError, Output, Rewrapped};

/// Where a name stands and what to write there.
pub(super) type Patch = (u64, [u8; 4]);

/// Goes through the boxes of `[source.at(), end)` that lead to the descriptions of the tracks.
pub(super) fn patches(source: &mut Source<'_>, can: Decoders) -> Result<Vec<Patch>, MediaError> {
    let mut found = Vec::new();
    let mut lacking: Vec<String> = Vec::new();
    // Set when a track has pictures that play.
    let mut film = false;
    // The ends of the boxes around this one are not needed: all that matters stands inside.
    while source.left() >= 8 {
        source.go_on()?;
        let at = source.at();
        let head = source.array::<8>()?;
        let [a, b, c, d, name @ ..] = head;
        let mut size = u64::from(u32::from_be_bytes([a, b, c, d]));
        if size == 1 && source.left() >= 8 {
            size = u64::from_be_bytes(source.array::<8>()?);
        }
        match &name {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => continue,
            // Its entries follow a version and a number.
            b"stsd" if source.left() >= 8 => {
                source.skip(8)?;
                continue;
            }
            b"hev1" => found.push((at + 4, *b"hvc1")),
            b"dvhe" => found.push((at + 4, *b"dvh1")),
            b"vp08" => lacking.push("VP8".into()),
            b"vp09" if !can.vp9 => lacking.push("VP9".into()),
            b"av01" if !can.av1 => lacking.push("AV1".into()),
            b"avc1" | b"avc3" | b"hvc1" | b"dvh1" | b"mp4v" | b"vp09" | b"av01" => film = true,
            b"mp4a" if size < 1 << 20 => {
                let body = source.bytes(size.saturating_sub(8).min(source.left()))?;
                // MP3 as MPEG-4 names it: the first descriptor of a decoder.
                let kind = body
                    .windows(4)
                    .position(|w| w == b"esds")
                    .and_then(|i| decoder(body.get(i + 8..)?));
                if matches!(kind, Some(0x69 | 0x6b)) {
                    found.push((at + 4, *b".mp3"));
                }
            }
            _ => {}
        }
        if size == 0 || source.go_to(at.saturating_add(size.max(8))).is_err() {
            break;
        }
    }
    film |= !found.iter().all(|v| v.1 == *b".mp3");
    if !film && !lacking.is_empty() {
        return Err(MediaError::Undecodable(lacking));
    }
    Ok(found)
}
/// The kind of stream in an `esds` box.
fn decoder(mut b: &[u8]) -> Option<u8> {
    let mut open = |tag: u8, skip: usize| {
        let (found, mut rest) = b.split_first()?;
        if *found != tag {
            return None;
        }
        for _ in 0..4 {
            let (size, more) = rest.split_first()?;
            rest = more;
            if size & 0x80 == 0 {
                break;
            }
        }
        b = rest.get(skip..)?;
        Some(())
    };
    open(3, 3)?;
    open(4, 0)?;
    b.first().copied()
}

/// Copies the file with the names exchanged.
pub(super) fn patch(
    source: &mut Source<'_>,
    out: &mut dyn Output,
    patches: &[Patch],
) -> Result<Rewrapped, MediaError> {
    source.go_to(0)?;
    let mut block = vec![0; 1 << 20];
    loop {
        source.go_on()?;
        let from = source.at();
        let got = source.some(&mut block)?;
        if got == 0 {
            break;
        }
        for (at, name) in patches {
            for (i, b) in name.iter().enumerate() {
                let place = (at + i as u64).checked_sub(from);
                if let Some(v) = place.and_then(|p| block[..got].get_mut(p as usize)) {
                    *v = *b;
                }
            }
        }
        out.write_all(&block[..got])?;
    }
    out.flush()?;
    Ok(Rewrapped {
        left_out: Vec::new(),
        sound: true,
        pictures: true,
    })
}
