//! Click a point to inspect the original pixels.
mod widget_demo;
use rusty_gui::{image::ImageData, prelude::*};
fn main() -> Result<(), String> {
    widget_demo::show("Mountain lake", 300, |t| -> Box<dyn Widget> {
        let sky = data_color(t, 4);
        let sun = data_color(t, 1);
        let ridge = data_color(t, 6);
        let mut pixels = Vec::new();
        for y in 0..800i32 {
            for x in 0..1600i32 {
                let h = 560 - (y - 560).abs();
                let peak = (184 + (x - 320).abs() / 2).min(260 + (x - 1300).abs() / 2);
                let mut color = if h > peak {
                    ridge.mix(t.palette.bg, 0.25)
                } else if (x - 940).pow(2) + (h - 300).pow(2) < 10000 {
                    sun
                } else {
                    sky.mix(sun, h as f32 / 700.)
                };
                if y > 560 {
                    color = color.mix(sky, 0.5);
                }
                pixels.extend([color.r, color.g, color.b, 255]);
            }
        }
        match ImageData::new(1600, 800, pixels) {
            Some(image) => {
                Box::new(ImageViewport::new(image.into()).with_alt("Sun over a mountain lake"))
            }
            None => Box::new(Text::new("Unable to draw the landscape")),
        }
    })
}
