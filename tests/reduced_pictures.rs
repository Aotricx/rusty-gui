//! Pictures shown much smaller than they are: a photo in a message, a screenshot in a list.
use rusty_gui::{scene::ImageData, *};

const SIDE: u32 = 960;

/// Rings that become finer to the outside, as the details of a photo do.
fn rings() -> Vec<u8> {
    let at = |i: u32| i as f32 - SIDE as f32 * 0.5;
    (0..SIDE * SIDE)
        .flat_map(|i| {
            let (x, y) = (at(i % SIDE), at(i / SIDE));
            let v = ((x * x + y * y) * 0.003).cos() * 127. + 128.;
            [v as u8, v as u8, v as u8, 255]
        })
        .collect()
}

/// Rows of words of one dark pixel in width, as in a screenshot with text.
fn letters() -> Vec<u8> {
    (0..SIDE * SIDE)
        .flat_map(|i| {
            let (x, y) = (i % SIDE, i / SIDE);
            let ink = y % 16 < 9 && x % 5 == 0 && x % 45 < 35;
            let v = if ink { 20 } else { 250 };
            [v, v, v, 255]
        })
        .collect()
}

/// How far a pixel is from the mean of what it stands for, on average.
fn off(source: &[u8], times: u32) -> f32 {
    let side = SIDE / times;
    let mut pixmap = Pixmap::new(side, side, 1.);
    let image = ImageData::new(SIDE, SIDE, source.to_vec()).unwrap();
    let all = Rect::new(0., 0., side as f32, side as f32);
    Canvas::new(&mut pixmap).draw_image(&image, all, all, CornerRadii::ZERO, 1.);
    let mut sum = 0.;
    for i in 0..side * side {
        let (left, top) = (i % side * times, i / side * times);
        let mut mean = 0.;
        for y in top..top + times {
            for x in left..left + times {
                mean += f32::from(source[((y * SIDE + x) * 4) as usize]);
            }
        }
        let shown = f32::from(pixmap.data[(i * 4) as usize]);
        sum += (shown - mean / (times * times) as f32).powi(2);
    }
    (sum / (side * side) as f32).sqrt()
}

#[test]
fn a_photo_and_a_screenshot_keep_their_look_when_they_are_small() {
    for (name, source, most) in [("photo", rings(), 20.), ("screenshot", letters(), 20.)] {
        let found = [3, 6, 12].map(|times| off(&source, times));
        assert!(found.iter().all(|off| *off < most), "{name}: {found:?}");
    }
}
