//! Movement as functions of time, so that any moment can be asked for, also one between frames.

/// `x` held between 0 and 1.
pub fn unit(x: f32) -> f32 {
    x.clamp(0., 1.)
}
pub fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}
/// How far `t` is on the way from `from` to `to`, between 0 and 1.
pub fn span(t: f32, from: f32, to: f32) -> f32 {
    unit((t - from) / (to - from).max(1e-5))
}
/// Slow, fast, slow, with no corner at either end. For a camera that travels.
pub fn glide(x: f32) -> f32 {
    let x = unit(x);
    x * x * x * (x * (x * 6. - 15.) + 10.)
}
/// Fast at once, then a long arrival. For things that enter.
pub fn arrive(x: f32) -> f32 {
    1. - (1. - unit(x)).powi(4)
}
/// A slow start that ends at full speed. For things that leave.
pub fn leave(x: f32) -> f32 {
    unit(x).powi(3)
}
/// From 0 to 1, `t` seconds after it was let go. `pace` is how many times a second it would swing;
/// `calm` of 1 never passes the goal, 0.7 passes it by about five percent.
pub fn spring(t: f32, pace: f32, calm: f32) -> f32 {
    if t <= 0. {
        return 0.;
    }
    let w = std::f32::consts::TAU * pace;
    if calm >= 0.999 {
        return 1. - (1. + w * t) * (-w * t).exp();
    }
    let swing = w * (1. - calm * calm).sqrt();
    let fade = (-calm * w * t).exp();
    1. - fade * ((swing * t).cos() + calm * w / swing * (swing * t).sin())
}
/// A hit at zero that dies away: 1 at once, a third after `long` seconds.
pub fn hit(t: f32, long: f32) -> f32 {
    if t < 0. { 0. } else { (-t / long * 1.1).exp() }
}
/// A value that springs from key to key. Each key is (second, value).
///
/// Every key adds the way it still has to go, so a new key bends a movement instead of stopping it.
pub fn springs(keys: &[(f32, f32)], t: f32, pace: f32, calm: f32) -> f32 {
    let Some(first) = keys.first() else {
        return 0.;
    };
    (keys.windows(2)).fold(first.1, |v, k| {
        v + (k[1].1 - k[0].1) * spring(t - k[1].0, pace, calm)
    })
}
