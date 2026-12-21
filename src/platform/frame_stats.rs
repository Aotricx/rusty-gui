//! Opt-in frame-time instrumentation for native windows.
//!
//! Set `RUSTY_GUI_FRAME_STATS=1` and a window prints one line per second to stderr:
//! frames drawn, `Tick` events delivered, input events, the time spent in layout, paint and
//! present, which presenter ran, and the input-to-frame latency (from the native event
//! arriving to the end of the draw that shows it, counting only inputs that asked for a repaint). Nothing is collected without the variable.
//!
//! Also set `RUSTY_GUI_FRAME_SAMPLES=1` to append the ordered layout,paint,present triples
//! (milliseconds per frame). Pool these across intervals to compute phase percentiles.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::time::{Duration, Instant};

/// Whether `RUSTY_GUI_FRAME_STATS` is set to something other than `0` or empty.
pub(crate) fn enabled() -> bool {
    std::env::var("RUSTY_GUI_FRAME_STATS").is_ok_and(|v| !v.is_empty() && v != "0")
}

/// The `RUSTY_GUI_FRAME_STATS` level: 0 off, 1 the per-second line, 2 also late-damage notes.
pub(crate) fn level() -> u8 {
    static LEVEL: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *LEVEL.get_or_init(|| {
        std::env::var("RUSTY_GUI_FRAME_STATS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    })
}

/// Which presenter put a frame on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Presenter {
    /// Metal drew it.
    Metal,
    /// CoreGraphics image of the CPU pixmap.
    Cpu,
}

/// One drawn frame's timings.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    /// Milliseconds in the layout pass.
    pub layout_ms: f32,
    /// Milliseconds painting widgets into the pixmap.
    pub paint_ms: f32,
    /// Milliseconds presenting the pixmap.
    pub present_ms: f32,
    /// Presenter used.
    pub presenter: Presenter,
    /// Milliseconds in the recording pass of the damage tracker.
    pub track_ms: f32,
    /// Milliseconds repainting the damaged cells.
    pub repaint_ms: f32,
    /// Share of the window repainted.
    pub damage_share: f32,
    /// Whether the frame repainted in full.
    pub full: bool,
    /// Milliseconds from the oldest input that asked for a repaint to the end of the frame that shows it.
    pub latency_ms: Option<f32>,
}

/// Rolling one-second window of frame measurements.
#[derive(Debug)]
pub(crate) struct FrameStats {
    since: Instant,
    frames: Vec<Frame>,
    /// Milliseconds between consecutive frames of a running animation. Gaps of a quarter second
    /// or more are idle time, not pacing.
    intervals: Vec<f32>,
    last_frame: Option<Instant>,
    /// Refresh rate of the display the window is on, in Hz.
    display_hz: f32,
    samples: bool,
    ticks: u32,
    inputs: u32,
    pending_input: Option<Instant>,
    /// The latest input not yet known to need a frame.
    last_input: Option<Instant>,
}

fn percentile(values: &mut [f32], p: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f32::total_cmp);
    values[((values.len() - 1) as f32 * p).round() as usize]
}

impl FrameStats {
    /// An empty window starting now.
    pub(crate) fn new() -> Self {
        Self {
            since: Instant::now(),
            frames: Vec::new(),
            intervals: Vec::new(),
            last_frame: None,
            display_hz: 0.0,
            samples: std::env::var("RUSTY_GUI_FRAME_SAMPLES").is_ok_and(|v| v == "1"),
            ticks: 0,
            inputs: 0,
            pending_input: None,
            last_input: None,
        }
    }

    /// Notes a `Tick` event delivered to the widget.
    pub(crate) fn tick(&mut self) {
        self.ticks += 1;
    }

    /// Notes a native input event (pointer, scroll, key, text) at `now`.
    pub(crate) fn input(&mut self, now: Instant) {
        self.inputs += 1;
        self.last_input = Some(now);
    }

    /// The input just noted asked for a repaint, so its latency runs until the frame that shows
    /// it. An input that changes nothing (a pointer move over empty space) is not waiting for
    /// any frame and must not be charged the wait for the next unrelated one.
    pub(crate) fn repaint_requested(&mut self) {
        if let Some(t) = self.last_input.take() {
            self.pending_input.get_or_insert(t);
        }
    }

    /// The latency of the frame finishing at `now`, consuming the pending input.
    pub(crate) fn take_latency(&mut self, now: Instant) -> Option<f32> {
        self.pending_input
            .take()
            .map(|t| now.duration_since(t).as_secs_f32() * 1000.0)
    }

    /// Notes the refresh rate the frame clock was started for.
    pub(crate) fn display_rate(&mut self, hz: f32) {
        self.display_hz = hz;
    }

    /// Records a frame that finished drawing at `now`.
    pub(crate) fn frame(&mut self, frame: Frame, now: Instant) {
        if let Some(last) = self.last_frame.replace(now) {
            let gap = now.duration_since(last);
            if gap < Duration::from_millis(250) {
                self.intervals.push(gap.as_secs_f32() * 1000.0);
            }
        }
        self.frames.push(frame);
    }

    /// The report line when a second has passed since the last one, resetting the window.
    pub(crate) fn report(&mut self, now: Instant) -> Option<String> {
        if now.duration_since(self.since) < Duration::from_secs(1) {
            return None;
        }
        let secs = now.duration_since(self.since).as_secs_f32();
        let line = self.summary(secs);
        self.since = now;
        self.frames.clear();
        self.intervals.clear();
        self.ticks = 0;
        self.inputs = 0;
        Some(line)
    }

    fn summary(&self, secs: f32) -> String {
        let n = self.frames.len();
        let metal = self
            .frames
            .iter()
            .filter(|f| f.presenter == Presenter::Metal)
            .count();
        let mut total: Vec<f32> = self
            .frames
            .iter()
            .map(|f| f.layout_ms + f.paint_ms + f.present_ms)
            .collect();
        let mean = |pick: fn(&Frame) -> f32| {
            if n == 0 {
                0.0
            } else {
                self.frames.iter().map(pick).sum::<f32>() / n as f32
            }
        };
        let mut latency: Vec<f32> = self.frames.iter().filter_map(|f| f.latency_ms).collect();
        let mut line = format!(
            "frame-stats fps {:.1} ticks {} inputs {} presenter metal {}/cpu {} | ms layout {:.2} paint {:.2} (track {:.2} repaint {:.2} damage {:.0}% full {}) present {:.2} | frame p50 {:.2} p95 {:.2} max {:.2} | input-to-frame p50 {:.2} max {:.2} | display {:.0}Hz interval p50 {:.2} p95 {:.2}",
            n as f32 / secs,
            self.ticks,
            self.inputs,
            metal,
            n - metal,
            mean(|f| f.layout_ms),
            mean(|f| f.paint_ms),
            mean(|f| f.track_ms),
            mean(|f| f.repaint_ms),
            mean(|f| f.damage_share) * 100.0,
            self.frames.iter().filter(|f| f.full).count(),
            mean(|f| f.present_ms),
            percentile(&mut total.clone(), 0.5),
            percentile(&mut total.clone(), 0.95),
            percentile(&mut total, 1.0),
            percentile(&mut latency.clone(), 0.5),
            percentile(&mut latency, 1.0),
            self.display_hz,
            percentile(&mut self.intervals.clone(), 0.5),
            percentile(&mut self.intervals.clone(), 0.95),
        );
        if self.samples && !self.frames.is_empty() {
            use std::fmt::Write;
            line.push_str(" | samples");
            for frame in &self.frames {
                let _ = write!(
                    line,
                    " {},{},{}",
                    frame.layout_ms, frame.paint_ms, frame.present_ms
                );
            }
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ms: f32, latency: Option<f32>) -> Frame {
        Frame {
            layout_ms: 1.0,
            paint_ms: ms,
            present_ms: 1.0,
            presenter: Presenter::Metal,
            track_ms: 0.0,
            repaint_ms: 0.0,
            damage_share: 0.0,
            full: false,
            latency_ms: latency,
        }
    }

    #[test]
    fn sample_includes_each_phase_in_frame_order() {
        let mut stats = FrameStats::new();
        stats.samples = true;
        let mut f = frame(2.5, None);
        f.present_ms = 0.125;
        stats.frame(f, Instant::now());
        stats.frame(frame(3.0, None), Instant::now());
        let line = stats.summary(1.0);
        assert!(line.ends_with(" | samples 1,2.5,0.125 1,3,1"), "{line}");
        stats.samples = false;
        assert!(!stats.summary(1.0).contains("samples"));
    }

    #[test]
    fn reports_once_a_second_and_resets() {
        let t0 = Instant::now();
        let mut stats = FrameStats::new();
        stats.tick();
        stats.input(t0);
        stats.repaint_requested();
        let latency = stats.take_latency(t0 + Duration::from_millis(9));
        assert!(latency.is_some_and(|l| (l - 9.0).abs() < 0.5));
        stats.frame(frame(4.0, latency), t0);
        assert!(stats.report(t0 + Duration::from_millis(500)).is_none());
        let line = stats
            .report(t0 + Duration::from_millis(1100))
            .unwrap_or_default();
        assert!(line.contains("ticks 1"), "{line}");
        assert!(line.contains("inputs 1"), "{line}");
        assert!(line.contains("metal 1/cpu 0"), "{line}");
        let next = stats
            .report(t0 + Duration::from_millis(2200))
            .unwrap_or_default();
        assert!(next.contains("ticks 0"), "{next}");
        assert!(next.contains("metal 0/cpu 0"), "{next}");
    }

    #[test]
    fn intervals_measure_delivered_cadence_and_skip_idle_gaps() {
        let t0 = Instant::now();
        let mut stats = FrameStats::new();
        stats.display_rate(120.0);
        for ms in [0, 8, 16, 24, 700, 708] {
            stats.frame(frame(1.0, None), t0 + Duration::from_millis(ms));
        }
        let line = stats
            .report(t0 + Duration::from_secs(2))
            .unwrap_or_default();
        assert!(
            line.contains("display 120Hz interval p50 8.00 p95 8.00"),
            "{line}"
        );
    }

    #[test]
    fn only_the_oldest_pending_input_counts() {
        let t0 = Instant::now();
        let mut stats = FrameStats::new();
        stats.input(t0);
        stats.repaint_requested();
        stats.input(t0 + Duration::from_millis(5));
        stats.repaint_requested();
        let l = stats.take_latency(t0 + Duration::from_millis(12));
        assert!(l.is_some_and(|l| (l - 12.0).abs() < 0.5));
        assert!(stats.take_latency(t0 + Duration::from_millis(20)).is_none());
    }

    #[test]
    fn an_input_that_asks_for_no_repaint_is_not_waiting_for_a_frame() {
        let t0 = Instant::now();
        let mut stats = FrameStats::new();
        stats.input(t0);
        assert!(stats.take_latency(t0 + Duration::from_millis(70)).is_none());
    }
}
