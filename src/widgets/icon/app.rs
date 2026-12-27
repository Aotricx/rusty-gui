//! The symbols of places and commands in an app: mail, people, alerts and so on.
use super::IconName;
use crate::{Canvas, Color, Point};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// A pen on the 24 by 24 field all symbols are drawn on.
pub(super) struct Pen<'a, 'c> {
    pub canvas: &'a mut Canvas<'c>,
    pub center: Point,
    pub scale: f32,
    pub width: f32,
    pub color: Color,
}
impl Pen<'_, '_> {
    fn line(&mut self, points: &[(f32, f32)]) {
        let (o, k) = (self.center, self.scale);
        let at = |(x, y): (f32, f32)| Point::new(o.x + (x - 12.) * k, o.y + (y - 12.) * k);
        for pair in points.windows(2) {
            self.canvas
                .draw_line(at(pair[0]), at(pair[1]), self.width, self.color);
        }
    }
    fn closed(&mut self, points: &[(f32, f32)]) {
        self.line(points);
        if let (Some(&first), Some(&last)) = (points.first(), points.last()) {
            self.line(&[last, first]);
        }
    }
    /// Clockwise from one angle to the other, with zero at the right.
    fn arc(&mut self, x: f32, y: f32, r: f32, from: f32, to: f32) {
        let steps = ((to - from).abs() * 5.).ceil().max(2.);
        let points: Vec<_> = (0..=steps as usize)
            .map(|i| {
                let (sin, cos) = (from + (to - from) * i as f32 / steps).sin_cos();
                (x + cos * r, y + sin * r)
            })
            .collect();
        self.line(&points);
    }
    fn ring(&mut self, x: f32, y: f32, r: f32) {
        self.arc(x, y, r, 0., TAU);
    }
    /// A box with round corners.
    fn boxed(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let (right, bottom) = (x + w, y + h);
        self.line(&[(x + r, y), (right - r, y)]);
        self.arc(right - r, y + r, r, -FRAC_PI_2, 0.);
        self.line(&[(right, y + r), (right, bottom - r)]);
        self.arc(right - r, bottom - r, r, 0., FRAC_PI_2);
        self.line(&[(right - r, bottom), (x + r, bottom)]);
        self.arc(x + r, bottom - r, r, FRAC_PI_2, PI);
        self.line(&[(x, bottom - r), (x, y + r)]);
        self.arc(x + r, y + r, r, PI, PI + FRAC_PI_2);
    }
    fn person(&mut self, x: f32) {
        self.ring(x, 8., 4.);
        self.arc(x, 21., 7., PI, TAU);
    }
    fn bell(&mut self) {
        self.line(&[(5., 17.), (6.5, 14.5), (6.5, 10.)]);
        self.arc(12., 9.5, 5.5, PI, TAU);
        self.line(&[(17.5, 10.), (17.5, 14.5), (19., 17.), (5., 17.)]);
        self.arc(12., 18.5, 2.5, 0.35, PI - 0.35);
    }
    fn eye(&mut self) {
        self.arc(12., 19., 12., PI * 1.21, PI * 1.79);
        self.arc(12., 5., 12., PI * 0.21, PI * 0.79);
        self.ring(12., 12., 3.);
    }
    fn answer(&mut self, x: f32) {
        self.line(&[(x + 6., 6.), (x, 12.), (x + 6., 18.)]);
    }

    pub fn draw(&mut self, icon: IconName) {
        match icon {
            IconName::Home => {
                self.line(&[(3., 11.5), (12., 3.5), (21., 11.5)]);
                self.line(&[(5.5, 9.5), (5.5, 20.5), (18.5, 20.5), (18.5, 9.5)]);
                self.line(&[(10., 20.5), (10., 14.5), (14., 14.5), (14., 20.5)]);
            }
            IconName::Mail => {
                self.boxed(2.5, 5., 19., 14., 2.5);
                self.line(&[(3.5, 7.), (12., 13.5), (20.5, 7.)]);
            }
            IconName::Inbox => {
                self.closed(&[
                    (6., 4.5),
                    (18., 4.5),
                    (21.5, 13.),
                    (21.5, 19.5),
                    (2.5, 19.5),
                    (2.5, 13.),
                ]);
                let tray = [
                    (2.5, 13.),
                    (8., 13.),
                    (9.5, 16.),
                    (14.5, 16.),
                    (16., 13.),
                    (21.5, 13.),
                ];
                self.line(&tray);
            }
            IconName::Send => {
                self.closed(&[(3., 10.5), (21., 3.), (13.5, 21.), (10.5, 13.5)]);
                self.line(&[(10.5, 13.5), (21., 3.)]);
            }
            IconName::Attachment => {
                // One wire: the long loop outside, the short one inside.
                self.line(&[(17., 7.), (17., 16.5)]);
                self.arc(12., 16.5, 5., 0., PI);
                self.line(&[(7., 16.5), (7., 6.5)]);
                self.arc(10.5, 6.5, 3.5, PI, TAU);
                self.line(&[(14., 6.5), (14., 16.)]);
                self.arc(12., 16., 2., 0., PI);
                self.line(&[(10., 16.), (10., 8.)]);
            }
            IconName::Bell => self.bell(),
            IconName::BellOff => {
                self.bell();
                self.line(&[(3.5, 3.5), (20.5, 20.5)]);
            }
            IconName::Pin => {
                self.line(&[(8.5, 3.5), (15.5, 3.5)]);
                self.line(&[(9.5, 3.5), (9.5, 10.), (6., 14.5), (18., 14.5)]);
                self.line(&[(14.5, 3.5), (14.5, 10.), (18., 14.5)]);
                self.line(&[(12., 14.5), (12., 21.)]);
            }
            IconName::Flag => {
                self.line(&[(5., 21.), (5., 3.5), (18.5, 3.5), (15., 8.5), (18.5, 13.5)]);
                self.line(&[(18.5, 13.5), (5., 13.5)]);
            }
            IconName::Person => self.person(12.),
            IconName::People => {
                self.person(9.);
                self.arc(15.5, 8., 4., -FRAC_PI_2, FRAC_PI_2 * 0.9);
                self.arc(15., 21., 7., -PI * 0.38, 0.);
            }
            IconName::Smile => {
                self.ring(12., 12., 9.5);
                self.arc(12., 12.5, 5., PI * 0.12, PI * 0.88);
                self.line(&[(9., 8.5), (9., 9.5)]);
                self.line(&[(15., 8.5), (15., 9.5)]);
            }
            IconName::Note => {
                self.boxed(4., 3., 16., 18., 2.5);
                self.line(&[(8., 8.), (16., 8.)]);
                self.line(&[(8., 12.), (16., 12.)]);
                self.line(&[(8., 16.), (12.5, 16.)]);
            }
            IconName::Grid => {
                for (x, y) in [(3.5, 3.5), (13.5, 3.5), (3.5, 13.5), (13.5, 13.5)] {
                    self.boxed(x, y, 7., 7., 1.5);
                }
            }
            IconName::Download => {
                self.line(&[(12., 3.), (12., 15.)]);
                self.line(&[(7., 10.5), (12., 15.5), (17., 10.5)]);
                self.line(&[(4., 16.), (4., 20.5), (20., 20.5), (20., 16.)]);
            }
            IconName::Eye => self.eye(),
            IconName::EyeOff => {
                self.eye();
                self.line(&[(4., 4.), (20., 20.)]);
            }
            IconName::Lock => {
                self.boxed(4.5, 10.5, 15., 10.5, 2.);
                self.line(&[(8., 10.5), (8., 7.)]);
                self.arc(12., 7., 4., PI, TAU);
                self.line(&[(16., 7.), (16., 10.5)]);
            }
            IconName::Undo | IconName::Redo => {
                let turn = icon == IconName::Redo;
                let x = |x: f32| if turn { 24. - x } else { x };
                self.line(&[(x(8.), 4.5), (x(3.5), 9.), (x(8.), 13.5)]);
                self.line(&[(x(3.5), 9.), (x(14.5), 9.)]);
                if turn {
                    self.arc(9.5, 14.25, 5.25, -FRAC_PI_2, -FRAC_PI_2 - PI);
                } else {
                    self.arc(14.5, 14.25, 5.25, -FRAC_PI_2, FRAC_PI_2);
                }
                self.line(&[(x(14.5), 19.5), (x(9.), 19.5)]);
            }
            IconName::ReplyAll => {
                self.answer(2.);
                self.answer(7.);
                self.line(&[(7., 12.), (15.5, 12.), (22., 18.)]);
            }
            IconName::Forward => {
                self.line(&[(15., 6.), (21., 12.), (15., 18.)]);
                self.line(&[(21., 12.), (9.5, 12.), (3., 18.)]);
            }
            _ => {}
        }
    }
}
