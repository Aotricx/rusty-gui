//! A host-reported usage window with no clock or polling.
use super::common::{Doc, Model, Shell, metrics, model_widget};
use crate::{AccessRole, EventResponse, Point, Rect, Semantics, UiContext};

/// Freshness of a usage report, as observed by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetState {
    /// The last reading is current.
    Current,
    /// An update is overdue.
    Stale,
    /// The scheduled reset passed without a new reading.
    Elapsed,
}

/// Remaining quota and reset timing. Never extrapolates a new allowance.
pub struct QuotaWindow {
    shell: Shell,
    label: String,
    unit: String,
    usage: Option<(u64, Option<u64>)>,
    thresholds: (f32, f32),
    reset: String,
    state: ResetState,
}

impl QuotaWindow {
    /// Starts without a reading or reset time.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            shell: Shell::new(),
            label: label.into(),
            unit: String::new(),
            usage: None,
            thresholds: (0.75, 0.9),
            reset: String::new(),
            state: ResetState::Current,
        }
    }
    /// Unit placed after the amount, for example "minutes".
    #[must_use]
    pub fn with_unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = unit.into();
        self
    }
    /// Warning and critical fractions. Invalid pairs leave the previous values in place.
    #[must_use]
    pub fn with_thresholds(mut self, warning: f32, critical: f32) -> Self {
        if (0.0..=1.0).contains(&warning) && (warning..=1.0).contains(&critical) {
            self.thresholds = (warning, critical);
        }
        self
    }
    /// Report usage and an optional limit. Zero is a known limit.
    pub fn set_usage(&mut self, used: u64, total: Option<u64>) {
        self.usage = Some((used, total));
    }
    /// Set the reset time (absolute, relative or both) and freshness independently of usage.
    /// Empty text means no time is available.
    pub fn set_reset(&mut self, text: impl Into<String>, state: ResetState) {
        self.reset = text.into();
        self.state = state;
    }
    fn timing(&self) -> String {
        let time = if self.reset.trim().is_empty() {
            "Reset unavailable".to_owned()
        } else {
            format!("Reset {}", self.reset)
        };
        match self.state {
            ResetState::Current => time,
            ResetState::Stale => format!("Stale reading · {time}"),
            ResetState::Elapsed => format!("Elapsed · {time}"),
        }
    }
    fn reading(&self) -> (String, Option<f32>) {
        let Some((used, total)) = self.usage else {
            return ("Usage unavailable".into(), None);
        };
        let amount = |n| format!("{n} {}", self.unit).trim_end().to_owned();
        let Some(limit) = total else {
            return (format!("{} used · Limit unknown", amount(used)), None);
        };
        if limit == 0 {
            return (format!("{} used · Zero limit", amount(used)), None);
        }
        let fraction = used as f32 / limit as f32;
        let level = if fraction >= self.thresholds.1 {
            "Critical"
        } else if fraction >= self.thresholds.0 {
            "Warning"
        } else {
            "Normal"
        };
        (
            format!(
                "{:.0}% used · {} left · {level}",
                fraction * 100.,
                amount(limit.saturating_sub(used))
            ),
            Some(fraction),
        )
    }
}

impl Model for QuotaWindow {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "QuotaWindow"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Status)
            .named(&self.label)
            .described(format!("{}. {}", self.reading().0, self.timing()))
    }
    fn activate(&mut self, _: u64, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let m = metrics(ctx);
        let mut doc = Doc::new();
        let x = o.x + m.pad;
        let width = (w - 2. * m.pad).max(1.);
        let mut y = o.y + m.pad;
        let (text, fraction) = self.reading();
        y += doc.para(x, y, width, &self.label, m.copy, p.text) + s.s2;
        if let Some(value) = fraction {
            let color = if value >= self.thresholds.1 {
                p.danger
            } else if value >= self.thresholds.0 {
                p.warning
            } else {
                p.muted
            };
            let ink = if color.contrast_ratio(p.surface_sunken) >= 3. {
                color
            } else {
                p.text
            };
            doc.rect(
                Rect::new(x, y, width, s.s1_5),
                t.radii.pill,
                Some(p.surface_sunken),
                None,
            );
            if value > 0. {
                doc.rect(
                    Rect::new(x, y, width * value.min(1.), s.s1_5),
                    t.radii.pill,
                    Some(ink),
                    None,
                );
            }
            y += s.s1_5 + s.s2;
        }
        y += doc.para(x, y, width, &text, m.copy, p.text) + s.s1;
        y += doc.para(x, y, width, &self.timing(), m.label, p.muted);
        doc.height = y + m.pad - o.y;
        doc.card_behind(Rect::new(o.x, o.y, w, doc.height), t);
        doc
    }
}
model_widget!(QuotaWindow);
