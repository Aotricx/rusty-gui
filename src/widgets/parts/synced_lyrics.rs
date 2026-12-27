use super::{Act, Controls, Deed, Tone, button, line, lines_height, part_access, ring, wrap};
use crate::{
    AccessAction, AccessRole, Semantics, font, prelude::*, text::TextLayout, widgets::phone::Glide,
};
use std::time::Duration;

/// A line of a song and when it is sung.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricLine {
    at: Duration,
    text: String,
    second: String,
}
impl LyricLine {
    /// A line that begins at `at`. Without words it is a break, which shows as three dots.
    #[must_use]
    pub fn new(at: Duration, text: impl Into<String>) -> Self {
        Self {
            at,
            text: text.into(),
            second: String::new(),
        }
    }
    /// The same line in another language, below it.
    #[must_use]
    pub fn with_translation(mut self, text: impl Into<String>) -> Self {
        self.second = text.into();
        self
    }
    /// When it begins.
    #[must_use]
    pub fn at(&self) -> Duration {
        self.at
    }
    /// The words.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Reads the lines of an LRC file: `[01:12.50] words`. A line with several times comes back
    /// each time. Whatever is not a line with a time is left out.
    ///
    /// ```
    /// use rusty_gui::prelude::*;
    /// let lines = LyricLine::from_lrc("[ti:Tide]\n[00:12.00]Far\n[00:15.5]and wide");
    /// assert_eq!(lines.len(), 2);
    /// assert_eq!(lines[1].at().as_millis(), 15_500);
    /// ```
    #[must_use]
    pub fn from_lrc(file: &str) -> Vec<Self> {
        let mut all = Vec::new();
        // A file can move all its lines. More than zero is earlier.
        let mut earlier = 0.;
        for row in file.lines() {
            let mut rest = row.trim();
            let mut times = Vec::new();
            while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
                if let Some(at) = seconds(tag) {
                    times.push(at);
                } else if let Some(by) = tag.strip_prefix("offset:") {
                    earlier = by.trim().parse().map_or(0., |ms: f64| ms / 1000.);
                }
                rest = after.trim_start();
            }
            all.extend(times.into_iter().map(|at| (at, rest.to_owned())));
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let at = |s: f64| Duration::try_from_secs_f64((s - earlier).max(0.)).unwrap_or_default();
        all.into_iter().map(|(s, t)| Self::new(at(s), t)).collect()
    }
}
/// `01:12.50` in seconds.
fn seconds(tag: &str) -> Option<f64> {
    let (minutes, seconds) = tag.split_once(':')?;
    let minutes: u32 = minutes.trim().parse().ok()?;
    let seconds: f64 = seconds.trim().replace(':', ".").parse().ok()?;
    (0. ..60.)
        .contains(&seconds)
        .then(|| f64::from(minutes) * 60. + seconds)
}

/// The words of [`SyncedLyrics`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricsWords {
    /// The button that follows the song again after a person looked around.
    pub back: String,
    /// Read for a break without words.
    pub pause: String,
    /// The name of the whole for a screen reader.
    pub name: String,
}
impl Default for LyricsWords {
    fn default() -> Self {
        Self {
            back: "Back to the song".into(),
            pause: "Music".into(),
            name: "Lyrics".into(),
        }
    }
}

const BACK: usize = 0;
const LINES: usize = 1;

/// The words of a song that follow it. The line that is sung is bright, a press on a line goes
/// there, and who scrolls ahead finds the way back with a button.
///
/// Tell it where the song is with [`SyncedLyrics::set_position`], a few times a second or only
/// when it jumps: while it plays, it goes on by itself in between.
pub struct SyncedLyrics {
    id: WidgetId,
    lines: Vec<LyricLine>,
    position: f64,
    playing: bool,
    page: bool,
    words: LyricsWords,
    /// How far down it is scrolled, and whether a person did that.
    at: f32,
    free: bool,
    settled: bool,
    glide: Glide,
    seek: Option<Duration>,
    controls: Controls,
    bounds: Rect,
    laid: Vec<Laid>,
    laid_for: (f32, f32),
    lively: bool,
    placed: bool,
}
/// A line in rows of text, and where it is from the top of the first one.
struct Laid {
    text: TextLayout,
    second: Option<TextLayout>,
    y: f32,
    high: f32,
}
impl std::fmt::Debug for SyncedLyrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncedLyrics")
            .field("lines", &self.lines.len())
            .field("current", &self.current())
            .field("playing", &self.playing)
            .finish_non_exhaustive()
    }
}
impl SyncedLyrics {
    /// The lines of a song.
    #[must_use]
    pub fn new(lines: impl IntoIterator<Item = LyricLine>) -> Self {
        let mut lyrics = Self {
            id: WidgetId::next(),
            lines: Vec::new(),
            position: 0.,
            playing: false,
            page: false,
            words: LyricsWords::default(),
            at: 0.,
            free: false,
            settled: true,
            glide: Glide::default(),
            seek: None,
            controls: Controls::default(),
            bounds: Rect::ZERO,
            laid: Vec::new(),
            laid_for: (0., 0.),
            lively: true,
            placed: false,
        };
        lyrics.set_lines(lines);
        lyrics
    }
    /// Lets the page scroll when a finger or a wheel moves over the lines, for lyrics that are
    /// only a part of a page. Without it a person can look ahead in them.
    #[must_use]
    pub fn with_page_scrolling(mut self, page: bool) -> Self {
        self.page = page;
        self
    }
    /// The words in another language.
    #[must_use]
    pub fn with_words(mut self, words: LyricsWords) -> Self {
        self.words = words;
        self
    }
    /// The lines of another song, from its beginning.
    pub fn set_lines(&mut self, lines: impl IntoIterator<Item = LyricLine>) {
        self.lines = lines.into_iter().collect();
        self.lines.sort_by_key(|l| l.at);
        // The music before the first words is a break too.
        if self.lines.first().is_some_and(|l| l.at.as_secs() >= 4) {
            self.lines
                .insert(0, LyricLine::new(Duration::ZERO, String::new()));
        }
        self.position = 0.;
        self.laid.clear();
        self.laid_for = (0., 0.);
        self.free = false;
        self.placed = false;
    }
    /// Where the song is.
    pub fn set_position(&mut self, position: Duration) {
        self.position = position.as_secs_f64();
        self.settled = false;
    }
    /// Whether the song plays. Then the lines go on by themselves.
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
    }
    /// The line that is sung now.
    #[must_use]
    pub fn current(&self) -> Option<usize> {
        let sung = |l: &LyricLine| l.at.as_secs_f64() <= self.position + 1e-6;
        self.lines.partition_point(sung).checked_sub(1)
    }
    /// The lines, with a break before the first words where the song begins with music.
    #[must_use]
    pub fn lines(&self) -> &[LyricLine] {
        &self.lines
    }
    /// Where a person wants the song to go since the last call.
    pub fn take_seek(&mut self) -> Option<Duration> {
        self.seek.take()
    }
    fn go(&mut self, line: usize) {
        if let Some(line) = self.lines.get(line) {
            self.position = line.at.as_secs_f64();
            self.seek = Some(line.at);
            self.free = false;
            self.settled = false;
        }
    }
    fn act(&mut self, act: Act, _: &UiContext<'_>) {
        match act {
            Act::Press(BACK) => {
                self.free = false;
                self.settled = false;
                self.controls
                    .set_focus(self.current().map(|line| LINES + line));
            }
            Act::Press(key) => self.go(key - LINES),
            _ => {}
        }
    }
    /// Lays the lines out for a width, once.
    fn lay(&mut self, wide: f32, ctx: &UiContext<'_>) {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let small = self.bounds.height < s.s8 * 5.;
        let size = match () {
            () if small => t.type_scale.copy_lg,
            () if wide >= s.s8 * 16. => t.type_scale.heading * 1.25,
            () => t.type_scale.heading,
        };
        if self.laid_for == (wide, size) && self.laid.len() == self.lines.len() {
            return;
        }
        self.laid_for = (wide, size);
        self.laid.clear();
        let mut y = 0.;
        for line in &self.lines {
            let text = wrap(&line.text, (size, FontWeight::SemiBold), wide);
            let second = (!line.second.is_empty())
                .then(|| wrap(&line.second, (t.type_scale.copy, FontWeight::Regular), wide));
            let mut high = if line.text.is_empty() {
                font::line_height(size)
            } else {
                lines_height(&text, usize::MAX)
            };
            if let Some(second) = &second {
                high += s.s0_5 + lines_height(second, usize::MAX);
            }
            let least = ctx.control_height();
            let high = high.max(least - s.s2);
            self.laid.push(Laid {
                text,
                second,
                y,
                high,
            });
            y += high + if small { s.s2 } else { s.s4 };
        }
    }
    /// How far down it is when the song decides.
    fn aim(&self) -> f32 {
        let Some(line) = self.current().and_then(|i| self.laid.get(i)) else {
            return self.laid.first().map_or(0., |l| self.rest(l));
        };
        self.rest(line)
    }
    /// The sung line rests a little above the middle, where the next ones have room.
    fn rest(&self, line: &Laid) -> f32 {
        line.y + line.high * 0.5 - self.bounds.height * 0.4
    }
    fn limits(&self) -> (f32, f32) {
        let ends = self.laid.first().zip(self.laid.last());
        ends.map_or((0., 0.), |(a, b)| (self.rest(a), self.rest(b)))
    }
    fn place(&self, line: &Laid) -> Rect {
        let r = self.bounds;
        Rect::new(r.x, r.y + line.y - self.at, r.width, line.high)
    }
    fn until_next(&self) -> Option<f64> {
        let sung = |l: &LyricLine| l.at.as_secs_f64() <= self.position + 1e-6;
        let next = self.lines.get(self.lines.partition_point(sung))?;
        Some(next.at.as_secs_f64() - self.position)
    }
    fn in_break(&self) -> bool {
        self.current()
            .is_some_and(|i| self.lines[i].text.is_empty())
    }
}
impl Widget for SyncedLyrics {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        c.constrain(Size::new(c.max_width.min(s.s8 * 24.), s.s8 * 11.))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.bounds = r;
        self.lively = !t.motion.reduced;
        let before = self.laid_for;
        self.lay((r.width - s.s3 * 2.).max(1.), ctx);
        let moved = before != self.laid_for;
        if !self.free && (moved || !self.placed || !self.lively) {
            self.at = self.aim();
            self.settled = true;
        }
        self.placed = true;
        self.controls.start();
        if self.free {
            let size = t.type_scale.copy;
            let wide = font::measure_text(&self.words.back, size, FontWeight::Medium).width;
            let wide = (wide + s.s4 * 2.).ceil().min(r.width);
            let high = ctx.control_height();
            let x = r.center().x - wide * 0.5;
            let at = Rect::new(x, r.bottom() - high - s.s2, wide, high);
            self.controls
                .add(BACK, at, self.words.back.clone(), Deed::Press, true);
        }
        let now = self.current();
        // What is cut off too far to be hit is no button. It comes when the song moves.
        let least = if ctx.compact {
            ctx.control_height()
        } else {
            t.control_heights.xs
        };
        for (i, line) in self.laid.iter().enumerate() {
            let at = self.place(line).inflate(s.s1);
            let Some(seen) = at.intersection(&r).filter(|s| s.height >= least) else {
                continue;
            };
            if self.controls.has(BACK) && seen.bottom() > self.controls.rect(BACK).y {
                continue;
            }
            let own = &self.lines[i];
            let mut name = if own.text.is_empty() {
                self.words.pause.clone()
            } else {
                own.text.clone()
            };
            if !own.second.is_empty() {
                name = format!("{name}, {}", own.second);
            }
            self.controls
                .add(LINES + i, seen, name, Deed::Pick(now == Some(i)), true);
        }
        let role = if self.page {
            AccessRole::Group
        } else {
            AccessRole::ScrollArea
        };
        LayoutNode::new(self.id, "SyncedLyrics", WidgetRole::Container, r)
            .with_clip_policy(crate::ClipPolicy::ScrollViewport)
            .with_contrast(p.muted, p.bg, false)
            .with_semantics(Semantics::new(role).named(&self.words.name))
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let r = self.bounds;
        let now = self.current();
        c.push_clip(r);
        // Lines fade where they leave.
        let soft = (r.height * 0.16).min(s.s8 * 2.);
        for (i, line) in self.laid.iter().enumerate() {
            let at = self.place(line);
            if at.bottom() <= r.y || at.y >= r.bottom() {
                continue;
            }
            let look = self.controls.look(self.id, LINES + i, ctx);
            if look.hover || look.press {
                let fill = super::plate(look, p.hover, t);
                c.fill_rounded_rect(at.inflate(s.s1), CornerRadii::all(t.radii.md), fill);
            }
            let ink = if now == Some(i) { p.text } else { p.muted };
            let faint = |y: f32| {
                let near = (y - r.y).min(r.bottom() - y);
                (near / soft.max(1.)).clamp(0., 1.)
            };
            let x = at.x + s.s3;
            if self.lines[i].text.is_empty() {
                self.paint_dots(c, i, Point::new(x, at.center().y), faint(at.center().y), t);
            }
            let high = font::line_height(line.text.font_size);
            for n in 0..line.text.lines.len() {
                let y = at.y + n as f32 * high;
                let ink = ink.with_alpha(faint(y + high * 0.5));
                c.draw_text_line(&line.text, n, Point::new(x, y), ink);
            }
            if let Some(second) = &line.second {
                let top = at.y + lines_height(&line.text, usize::MAX) + s.s0_5;
                let high = font::line_height(second.font_size);
                for n in 0..second.lines.len() {
                    let y = top + n as f32 * high;
                    let ink = p.muted.with_alpha(faint(y + high * 0.5));
                    c.draw_text_line(second, n, Point::new(x, y), ink);
                }
            }
            if look.focus {
                let edge = t.focus_width + t.focus_offset;
                let own = Rect::new(at.x + edge, at.y, at.width - edge * 2., at.height);
                ring(c, own, CornerRadii::all(t.radii.md), look, t);
            }
        }
        c.pop_clip();
        if self.controls.has(BACK) {
            let at = self.controls.rect(BACK);
            let look = self.controls.look(self.id, BACK, ctx);
            let round = CornerRadii::all(t.radii.control());
            c.draw_elevation_shadow(at, round, 2, t.mode);
            button(c, at, &self.words.back, (Tone::Quiet, look, true), t);
        }
    }
    fn wants_tick(&self) -> bool {
        !self.settled && !self.free || self.playing && self.until_next().is_some()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        if !self.settled && !self.free || self.in_break() && self.lively {
            return None;
        }
        // Nothing moves until the next line.
        let next = self.until_next().filter(|_| self.playing)?;
        Some((next * 1000.) as f32 + 1.)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::Tick { dt_ms } => {
                let before = (self.current(), self.at);
                if self.playing && dt_ms > 0. {
                    self.position += f64::from(dt_ms) / 1000.;
                }
                if before.0 != self.current() {
                    self.settled = false;
                }
                if !self.free && !self.settled {
                    let aim = self.aim();
                    self.at = aim + (self.at - aim) * line::lag(dt_ms, &ctx.theme.motion);
                    if (self.at - aim).abs() < 0.3 {
                        self.at = aim;
                        self.settled = true;
                    }
                }
                let changed = before != (self.current(), self.at);
                return EventResponse {
                    needs_repaint: changed || self.playing && self.in_break(),
                    request_tick: self.wants_tick(),
                    ..EventResponse::IGNORED
                };
            }
            Event::ScrollPhase { pos, .. }
                if !self.page && (self.bounds.contains_half_open(pos) || self.glide.mine()) =>
            {
                self.glide.phase(e, false);
            }
            Event::Scroll { pos, delta_y, .. }
                if !self.page && self.bounds.contains_half_open(pos) && delta_y != 0. =>
            {
                let (first, last) = self.limits();
                let to = (self.at + delta_y).clamp(first, last.max(first));
                if to == self.at {
                    // At the end the page goes on.
                    return EventResponse::IGNORED;
                }
                self.at = to;
                self.free = true;
                return EventResponse::HANDLED_REPAINT;
            }
            // The arrows go through the song line by line, also past those that show.
            Event::KeyDown { key, .. }
                if self.controls.focused().is_some_and(|k| k >= LINES)
                    && matches!(key, Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End) =>
            {
                let last = self.lines.len().saturating_sub(1);
                let now = self.current().unwrap_or(0);
                let to = match key {
                    Key::ArrowUp => now.saturating_sub(1),
                    Key::ArrowDown => (now + 1).min(last),
                    Key::Home => 0,
                    _ => last,
                };
                self.go(to);
                self.controls.set_focus(Some(LINES + to));
                return EventResponse {
                    request_tick: self.wants_tick(),
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            _ => {}
        }
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act, ctx);
        }
        response.request_tick |= self.wants_tick();
        response
    }
    part_access!();
}
impl SyncedLyrics {
    /// Three dots that fill one after the other while nobody sings.
    fn paint_dots(&self, c: &mut Canvas<'_>, i: usize, from: Point, faint: f32, t: &Theme) {
        let (p, s) = (&t.palette, t.spacing);
        let start = self.lines[i].at.as_secs_f64();
        let end = self
            .lines
            .get(i + 1)
            .map_or(start + 1., |l| l.at.as_secs_f64());
        let k = ((self.position - start) / (end - start).max(0.1)).clamp(0., 1.) as f32;
        let now = self.current() == Some(i);
        for n in 0..3 {
            let own = (k * 3. - n as f32).clamp(0., 1.);
            let o = Point::new(from.x + s.s1_5 + n as f32 * s.s5, from.y);
            let rest = p.border_strong;
            let ink = if now { rest.mix(p.text, own) } else { rest };
            let r = if now { s.s1 + s.s0_5 * own } else { s.s1 };
            c.fill_circle(o, r, ink.with_alpha(faint));
        }
    }
}
