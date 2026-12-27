use super::*;

/// Hourly forecasts with a landscape that follows the local hour and precipitation.
pub type WeatherPanel = ScenePanel<Forecast>;

/// The visible conditions at a forecast hour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    /// Unobscured sun or moon.
    Clear,
    /// Cloud cover.
    Cloudy,
    /// Showers.
    Rain,
    /// Snowfall.
    Snow,
}

/// One local reading. The app supplies the place and Celsius temperature.
#[derive(Clone, Debug)]
pub struct Forecast {
    place: String,
    hour: u8,
    celsius: i16,
    sky: Sky,
}
impl Forecast {
    /// Hours outside the day wrap to the following day.
    pub fn new(place: impl Into<String>, hour: u8, celsius: i16, sky: Sky) -> Self {
        Self {
            place: place.into(),
            hour: hour % 24,
            celsius,
            sky,
        }
    }
}
impl ScenePage for Forecast {
    const NAME: &'static str = "forecast";
    fn heading(&self) -> String {
        format!("{}°C   {}", self.celsius, self.place)
    }
    fn detail(&self) -> String {
        format!("{}   ·   {:?}", time(u16::from(self.hour) * 60), self.sky)
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let [blue, amber, sea, gold, violet] = [0, 1, 2, 3, 6].map(|i| data_color(t, i));
        let sun = self.hour >= 6 && self.hour < 18;
        let phase = f32::from((self.hour + 6) % 12) / 12.;
        let light = (phase * std::f32::consts::PI).sin();
        let ink = if t.mode == ThemeMode::Dark {
            t.palette.surface
        } else {
            t.palette.text
        };
        let paper = if t.mode == ThemeMode::Dark {
            t.palette.text
        } else {
            t.palette.surface
        };
        let sky = if sun {
            violet.mix(blue, light)
        } else {
            ink.mix(blue, 0.32)
        };
        let horizon = if sun { amber.mix(gold, light) } else { violet };
        let clouds = self.sky != Sky::Clear;
        let tint = |y: f32| {
            sky.mix(horizon, y)
                .mix(t.palette.muted, if clouds { 0.48 } else { 0. })
                .mix(paper, if sun { 0.22 } else { 0. })
        };
        // A continuous wash behind the ridges.
        let bands = 80;
        for i in 0..bands {
            let y = i as f32 / bands as f32;
            c.fill_rect(
                Rect::new(
                    r.x,
                    r.y + r.height * y,
                    r.width,
                    r.height / bands as f32 + t.border_width(),
                ),
                tint(y),
            );
        }
        if !sun {
            for i in 0..43 {
                c.fill_circle(
                    at(
                        r,
                        (i * 53 % 97) as f32 / 97.,
                        (i * i * 7 % 83) as f32 / 148.,
                    ),
                    t.border_width() * (0.5 + (i % 3) as f32 * 0.3),
                    paper,
                );
            }
        }
        let center = at(r, 0.12 + phase * 0.76, 0.67 - 0.43 * light);
        let radius = r.height.min(r.width) * 0.13;
        for i in (1..=4).rev() {
            c.fill_circle(
                center,
                radius * (1. + i as f32 * 0.42),
                paper.with_alpha(0.09),
            );
        }
        c.fill_circle(
            center,
            radius,
            if sun { gold.mix(paper, 0.73) } else { paper },
        );
        if !sun {
            c.fill_circle(
                Point::new(center.x + radius * 0.42, center.y - radius * 0.33),
                radius * 0.91,
                tint(0.24),
            );
        }
        if clouds {
            for (x, y, w) in [(0.16, 0.17, 0.26), (0.74, 0.32, 0.34), (0.44, 0.09, 0.15)] {
                let p = at(r, x, y);
                c.draw_line(p, at(r, x + w, y), r.height * 0.07, paper.with_alpha(0.48));
            }
        }
        for (i, color) in [
            violet.mix(ink, 0.25),
            blue.mix(ink, 0.48),
            sea.mix(ink, 0.72),
            ink,
        ]
        .into_iter()
        .enumerate()
        {
            let mut points = vec![at(r, 0., 1.)];
            for j in 0..=96 {
                let x = j as f32 / 96.;
                let angle = x * 8. + i as f32 * 4.;
                let y = 0.54
                    + i as f32 * 0.12
                    + angle.sin() * 0.105
                    + (angle * 2.6).cos() * 0.035
                    + (angle * 10.).sin() * 0.008;
                points.push(at(r, x, y));
            }
            points.push(at(r, 1., 1.));
            c.fill_polygon(&points, color);
        }
        for i in 0..86 {
            let x = (i * 37 % 89) as f32 / 89.;
            let y = (i * i * 13 % 97) as f32 / 97.;
            let p = at(r, x, y);
            match self.sky {
                Sky::Rain => c.draw_line(
                    p,
                    at(r, x - 0.01, y + 0.055),
                    t.border_width(),
                    paper.with_alpha(0.62),
                ),
                Sky::Snow => {
                    c.fill_circle(p, t.border_width() * (1. + (i % 3) as f32 * 0.35), paper)
                }
                _ => break,
            }
        }
    }
}
