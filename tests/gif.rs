//! Byte-built GIF streams, deterministic playback and scene damage.
use rusty_gui::{
    platform::headless::HeadlessHost,
    prelude::*,
    scene::{Damage, DamageTracker},
};

const K: [u8; 4] = [0, 0, 0, 255];
const R: [u8; 4] = [255, 0, 0, 255];
const G: [u8; 4] = [0, 255, 0, 255];
const B: [u8; 4] = [0, 0, 255, 255];

fn header(w: u16, h: u16, repeats: Option<u16>) -> Vec<u8> {
    let mut data = b"GIF89a".to_vec();
    data.extend(w.to_le_bytes());
    data.extend(h.to_le_bytes());
    data.extend([129, 0, 0]);
    for color in [K, R, G, B] {
        data.extend(&color[..3]);
    }
    if let Some(n) = repeats {
        data.extend(b"\x21\xff\x0bNETSCAPE2.0\x03\x01");
        data.extend(n.to_le_bytes());
        data.push(0);
    }
    data
}

fn control(data: &mut Vec<u8>, disposal: u8, delay: u16, transparent: Option<u8>) {
    data.extend([33, 249, 4, disposal << 2 | u8::from(transparent.is_some())]);
    data.extend(delay.to_le_bytes());
    data.extend([transparent.unwrap_or_default(), 0]);
}

fn descriptor(data: &mut Vec<u8>, rect: [u16; 4], flags: u8) {
    data.push(44);
    for n in rect {
        data.extend(n.to_le_bytes());
    }
    data.push(flags);
}

// One byte per sub-block, including codes split across boundaries.
fn codes(data: &mut Vec<u8>, words: impl IntoIterator<Item = (u16, u8)>) {
    data.push(2);
    let (mut bits, mut count) = (0u32, 0);
    for (word, width) in words {
        bits |= u32::from(word) << count;
        count += width;
        while count >= 8 {
            data.extend([1, bits as u8]);
            count -= 8;
            bits >>= 8;
        }
    }
    if count != 0 {
        data.extend([1, bits as u8]);
    }
    data.push(0);
}

fn literals(data: &mut Vec<u8>, indices: &[u8]) {
    codes(
        data,
        indices
            .iter()
            .flat_map(|&i| [(4, 3), (i.into(), 3)])
            .chain([(5, 3)]),
    );
}
fn frame(data: &mut Vec<u8>, x: u16, indices: &[u8]) {
    descriptor(data, [x, 0, indices.len() as u16, 1], 0);
    literals(data, indices);
}
fn animation(repeats: Option<u16>) -> Vec<u8> {
    let mut data = header(1, 1, repeats);
    for (index, delay) in [(1, 0), (2, 1), (3, 2)] {
        control(&mut data, 1, delay, None);
        frame(&mut data, 0, &[index]);
    }
    data.push(59);
    data
}

#[test]
fn offsets_transparency_and_all_disposals() {
    let mut data = header(3, 1, Some(513));
    control(&mut data, 0, 7, Some(0));
    frame(&mut data, 0, &[1, 0, 2]);
    control(&mut data, 1, 3, Some(0));
    data.extend([33, 254, 1, 65, 0]); // comment preserves pending control
    frame(&mut data, 0, &[0, 3]);
    control(&mut data, 3, 0, None);
    frame(&mut data, 1, &[1, 1]);
    control(&mut data, 2, 0, None);
    frame(&mut data, 2, &[3]);
    frame(&mut data, 0, &[2]);
    control(&mut data, 2, 0, Some(1));
    frame(&mut data, 1, &[2]);
    frame(&mut data, 2, &[1]);
    data.push(59);
    let mut decoder = decode_gif(&data).unwrap();
    assert_eq!(decoder.loop_count(), Some(513));
    for (colors, delay) in [
        ([R, [0; 4], G], 70),
        ([R, B, G], 30),
        ([R, R, R], 0),
        ([R, B, B], 0),
        ([G, B, K], 0),
        ([G, G, K], 0),
        ([G, [0; 4], R], 0),
    ] {
        let f = decoder.next_frame().unwrap().unwrap();
        assert_eq!(f.image.rgba(), colors.concat());
        assert_eq!(f.delay_ms, delay);
    }
    assert!(decoder.next_frame().unwrap().is_none());
}

#[test]
fn gif87_local_palette_only_and_interlace_passes() {
    let mut data = b"GIF87a\x01\x00\x09\x00\x00\x00\x00".to_vec();
    descriptor(&mut data, [0, 0, 1, 9], 192);
    data.extend([0, 0, 255, 255, 0, 0]);
    // Rows 0,8 / 4 / 2,6 / 1,3,5,7.
    literals(&mut data, &[0, 1, 0, 1, 0, 1, 1, 0, 1]);
    data.push(59);
    for end in 0..data.len() {
        assert!(decode_image(&data[..end]).is_err());
    }
    let still = decode_image(&data).unwrap();
    assert_eq!(still.rgba(), [B, R, R, R, B, B, B, R, R].concat());
}

#[test]
fn lzw_dictionary_references_next_code_and_growth() {
    let mut data = header(7, 1, None);
    descriptor(&mut data, [0, 0, 7, 1], 0);
    codes(&mut data, [(4, 3), (1, 3), (2, 3), (6, 3), (8, 4), (5, 4)]);
    data.push(59);
    assert_eq!(
        decode_image(&data).unwrap().rgba(),
        [R, G, R, G, R, G, R].concat()
    );
}

fn drain(bytes: &[u8]) -> Result<(), ImageError> {
    let mut d = decode_gif(bytes)?;
    while d.next_frame()?.is_some() {}
    Ok(())
}

#[test]
fn truncation_corruption_and_lazy_failure() {
    let mut data = animation(Some(0));
    for end in 0..data.len() {
        assert!(drain(&data[..end]).is_err(), "{end}");
    }
    let n = data.len();
    data[n - 5] = 0xfc; // clear followed by undefined code 7
    let mut decoder = decode_gif(&data).unwrap();
    assert!(decoder.next_frame().unwrap().is_some());
    assert!(decoder.next_frame().unwrap().is_some());
    assert_eq!(decoder.next_frame().unwrap_err(), ImageError::Invalid);
    for words in [vec![4, 1, 2, 5], vec![4, 5], vec![4, 1], vec![4, 7, 5]] {
        let mut data = header(1, 1, None);
        descriptor(&mut data, [0, 0, 1, 1], 0);
        codes(&mut data, words.into_iter().map(|word| (word, 3)));
        data.push(59);
        assert_eq!(drain(&data), Err(ImageError::Invalid));
    }
    let mut data = header(1, 1, None);
    frame(&mut data, 1, &[0]);
    data.push(59);
    assert_eq!(drain(&data), Err(ImageError::Invalid));
}

#[test]
fn bounded_screen_frame_count_and_cumulative_rgba() {
    assert_eq!(
        drain(&header(65535, 65535, None)),
        Err(ImageError::TooLarge)
    );
    for (side, count) in [(1, 4097), (512, 1025)] {
        let mut data = header(side, side, None);
        for _ in 0..count {
            frame(&mut data, 0, &[0]);
        }
        data.push(59);
        assert_eq!(drain(&data), Err(ImageError::TooLarge));
    }
}

fn host(repeats: Option<u16>) -> HeadlessHost<AnimatedImage> {
    HeadlessHost::new(
        AnimatedImage::new(animation(repeats))
            .unwrap()
            .with_alt("Changing color"),
        Theme::default_dark(),
        320,
        240,
        2.,
        false,
    )
}

#[test]
fn timing_damage_and_finite_loops() {
    for (loops, plays) in [(None, 1), (Some(1), 2)] {
        let mut h = host(loops);
        let rect = h.layout().content_bounds.unwrap();
        let start = h.record_scene();
        assert!(h.dispatch(&Event::FocusGained).request_tick);
        assert!(!h.step_tick(99.).unwrap().needs_repaint);
        assert_eq!(DamageTracker::diff(&start, &h.record_scene()), Damage::None);
        assert!(
            h.dispatch(&Event::PointerMove(Point::new(0., 0.)))
                .request_tick
        );
        assert!(h.step_tick(1.).unwrap().needs_repaint);
        assert_eq!(
            DamageTracker::diff(&start, &h.record_scene()),
            Damage::Regions(vec![rect.inflate(2.)])
        );
        assert_eq!(h.widget.frame_index(), 1);
        assert!(!h.step_tick(99.).unwrap().needs_repaint);
        assert!(h.step_tick(1.).unwrap().needs_repaint);
        assert_eq!(h.widget.frame_index(), 2);
        if plays == 2 {
            assert!(!h.step_tick(19.).unwrap().needs_repaint);
            assert!(h.step_tick(1.).unwrap().needs_repaint);
            assert_eq!(h.widget.frame_index(), 0);
            assert!(h.step_tick(200.).unwrap().needs_repaint);
        }
        assert!(!h.is_tick_armed());
        assert_eq!(h.widget.frame_index(), 2);
    }
}

#[test]
fn paused_clipped_reduced_and_static_images_are_idle() {
    let mut h = host(Some(0));
    for theme in [Theme::default_dark(), Theme::default_light()] {
        h.theme = theme;
        for (compact, width) in [(true, 320), (true, 390), (false, 960)] {
            h.compact = compact;
            h.width = width;
            for density in [Density::Comfortable, Density::Compact] {
                h.theme.spacing = Spacing::for_density(density);
                assert!(h.audit().is_empty());
            }
        }
    }
    h.dispatch(&Event::FocusGained);
    h.step_tick(220.).unwrap();
    assert_eq!(h.widget.frame_index(), 0);
    h.widget.set_paused(true);
    assert_eq!(h.step_tick(100.).unwrap(), EventResponse::IGNORED);
    h.widget.set_paused(false);
    h.theme.motion.reduced = true;
    assert_eq!(
        h.dispatch(&Event::Tick { dt_ms: 100. }),
        EventResponse::IGNORED
    );
    h.theme.motion.reduced = false;
    h.widget.set_viewport(Rect::new(0., 0., 10., 10.));
    assert_eq!(
        h.dispatch(&Event::Tick { dt_ms: 100. }),
        EventResponse::IGNORED
    );
    h.widget.set_viewport(h.viewport());
    assert!(h.dispatch(&Event::Tick { dt_ms: 100. }).needs_repaint);
    assert_eq!(h.widget.frame_index(), 1);
    let mut still = header(1, 1, Some(0));
    frame(&mut still, 0, &[0]);
    still.push(59);
    h.widget = AnimatedImage::new(still).unwrap();
    h.layout();
    assert!(!h.dispatch(&Event::FocusGained).request_tick);
}

#[test]
fn local_palette_is_scoped_and_stream_does_not_read_ahead() {
    let mut data = header(2, 2, None);
    descriptor(&mut data, [0, 1, 1, 1], 128);
    data.extend([0, 0, 0, 0, 255, 0]);
    literals(&mut data, &[1]);
    let first_end = data.len();
    frame(&mut data, 0, &[1]);
    data.push(59);
    let mut partial = GifDecoder::new(&data[..first_end]).unwrap();
    assert_eq!(
        partial.next_frame().unwrap().unwrap().image.rgba(),
        [K, K, G, K].concat()
    );
    assert_eq!(partial.next_frame().unwrap_err(), ImageError::Invalid);
    let mut full = GifDecoder::new(std::io::BufReader::with_capacity(1, &data[..])).unwrap();
    full.next_frame().unwrap();
    assert_eq!(
        full.next_frame().unwrap().unwrap().image.rgba(),
        [R, K, G, K].concat()
    );
}

#[test]
fn lzw_full_table_freezes_until_clear() {
    let mut data = header(4101, 1, None);
    descriptor(&mut data, [0, 0, 4101, 1], 0);
    let mut words = vec![(4, 3)];
    // Three literals fit at width 3. Each new bit then doubles the code space.
    words.extend([(1, 3); 3]);
    for width in 4..=11 {
        words.extend(std::iter::repeat_n((1, width), 1 << (width - 1)));
    }
    words.resize(4101, (1, 12));
    words.extend([(4, 12), (2, 3), (5, 3)]);
    codes(&mut data, words);
    data.push(59);
    let image = decode_image(&data).unwrap();
    assert_eq!(&image.rgba()[..4100 * 4], R.repeat(4100));
    assert_eq!(&image.rgba()[4100 * 4..], G);
}

#[test]
fn late_failure_stops_on_last_good_frame() {
    let mut data = animation(Some(0));
    let n = data.len();
    data[n - 5] = 0xfc;
    let mut h = host(None);
    h.widget = AnimatedImage::new(data).unwrap();
    h.dispatch(&Event::FocusGained);
    h.step_tick(100.).unwrap();
    let good = h.record_scene();
    assert_eq!(h.step_tick(100.).unwrap(), EventResponse::IGNORED);
    assert_eq!(h.widget.frame_index(), 1);
    assert_eq!(h.widget.error(), Some(ImageError::Invalid));
    assert_eq!(DamageTracker::diff(&good, &h.record_scene()), Damage::None);
}

#[test]
fn painting_under_an_empty_clip_suspends_ticks() {
    let mut h = host(Some(0));
    h.layout();
    let mut scene = rusty_gui::scene::SceneBuilder::with_background(h.theme.palette.bg);
    let mut canvas = Canvas::record(&mut scene, 320., 240.);
    canvas.push_clip(Rect::new(0., 0., 8., 8.));
    h.widget.paint(&mut canvas, &h.context());
    assert_eq!(
        h.dispatch(&Event::Tick { dt_ms: 100. }),
        EventResponse::IGNORED
    );
    h.record_scene();
    assert!(h.dispatch(&Event::Tick { dt_ms: 0. }).request_tick);
}

#[test]
fn unrelated_partial_repaint_keeps_visible_gif_playing() {
    use rusty_gui::paint::{FrameDamage, FramePainter};
    let mut h = host(Some(0));
    h.layout();
    let mut painter = FramePainter::new();
    let mut pixels = Pixmap::new(320, 240, 2.);
    let paint = |canvas: &mut Canvas<'_>, color| {
        canvas.clear(h.theme.palette.bg);
        canvas.push_clip(Rect::new(50., 50., 220., 140.));
        h.widget.paint(canvas, &h.context());
        canvas.pop_clip();
        canvas.fill_rect(Rect::new(2., 2., 4., 4.), color);
    };
    let mut full = Pixmap::new(320, 240, 2.);
    paint(&mut full.canvas(), Color::WHITE);
    painter.paint(&mut pixels, Color::BLACK, |c| paint(c, Color::BLACK));
    let damage = painter.paint(&mut pixels, Color::BLACK, |c| paint(c, Color::WHITE));
    assert!(matches!(damage, FrameDamage::Regions(_)));
    assert!(h.dispatch(&Event::Tick { dt_ms: 100. }).needs_repaint);
    assert!(pixels.data == full.data);
}

#[test]
fn a_visible_animation_starts_without_an_input_event() {
    let mut h = host(Some(0));
    h.layout();
    assert!(h.is_tick_armed());
    h.widget.set_paused(true);
    assert!(!h.widget.wants_tick());
}
