//! Demand-driven GIF playback using the regular image surface.
use super::{ContentFit, Image};
use crate::runtime::Instant;
use crate::{
    Canvas, Constraints, CornerRadii, Event, EventResponse, GifDecoder, ImageError, LayoutNode,
    Rect, Size, UiContext, Widget, WidgetId, image::MAX_IMAGE_BYTES,
};
use std::{cell::Cell, io::Cursor, sync::Arc, time::Duration};

/// Decoding one tick may spend catching up; a frame that costs more advances one per tick.
const CATCH_UP: Duration = Duration::from_millis(8);

/// A GIF surface with lazy frame decoding and browser-style timing.
///
/// Forward events (including ticks) and merge the response even for pointer
/// events. Playback freezes on the current frame when paused, clipped out or
/// under reduced motion. The last paint clip is observed automatically. Use
/// [`Self::set_viewport`] if a virtualized parent skips painting hidden children.
/// After revealing or resuming a dormant image, forward an event (a zero-time
/// tick is sufficient) to rearm playback.
///
/// Replay uses the original compressed bytes. Delays of 0 and 10 ms become
/// 100 ms. After a stall a tick decodes at most eight frames and stops early once
/// decoding has cost 8 ms; time still owed is dropped.
/// A later decode failure freezes the last good frame; see [`Self::error`].
pub struct AnimatedImage {
    image: Image,
    source: Arc<[u8]>,
    decoder: GifDecoder<Cursor<Arc<[u8]>>>,
    index: usize,
    repeats: u16,
    delay_ms: f32,
    elapsed_ms: f32,
    paused: bool,
    more: bool,
    error: Option<ImageError>,
    /// Whether the theme of the last layout allows motion.
    motion: bool,
    viewport: Option<Rect>,
    clip: Cell<Option<Rect>>,
    catch_up: Duration,
}

fn delay(ms: u32) -> f32 {
    if ms <= 10 { 100. } else { ms as f32 }
}

impl AnimatedImage {
    /// Decodes the first frame and starts playback on the first visible event.
    /// Pass shared `Arc<[u8]>` data to avoid copying the GIF.
    pub fn new(bytes: impl AsRef<[u8]> + Into<Arc<[u8]>>) -> Result<Self, ImageError> {
        if bytes.as_ref().len() > MAX_IMAGE_BYTES {
            return Err(ImageError::TooLarge);
        }
        let source = bytes.into();
        let mut decoder = GifDecoder::new(Cursor::new(source.clone()))?;
        let first = decoder.next_frame()?.ok_or(ImageError::Invalid)?;
        let more = decoder.has_next_frame()?;
        Ok(Self {
            image: Image::new(first.image),
            source,
            decoder,
            index: 0,
            repeats: 0,
            delay_ms: delay(first.delay_ms),
            elapsed_ms: 0.,
            paused: false,
            more,
            error: None,
            motion: false,
            viewport: None,
            clip: Cell::new(None),
            catch_up: CATCH_UP,
        })
    }

    /// Supplies the accessible image label.
    #[must_use]
    pub fn with_alt(mut self, alt: impl Into<String>) -> Self {
        self.image = self.image.with_alt(alt);
        self
    }

    /// Selects the same sizing policy as [`Image`].
    #[must_use]
    pub fn with_fit(mut self, fit: ContentFit) -> Self {
        self.image = self.image.with_fit(fit);
        self
    }

    /// Overrides the default theme tile radii.
    #[must_use]
    pub fn with_radii(mut self, radii: CornerRadii) -> Self {
        self.image = self.image.with_radii(radii);
        self
    }

    /// Constrains playback to this visible window-coordinate rectangle.
    pub fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = Some(viewport);
    }

    /// Pauses or resumes playback, preserving elapsed time on the current frame.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Zero-based frame within the current play.
    pub fn frame_index(&self) -> usize {
        self.index
    }

    /// Error encountered during lazy playback, if any.
    pub fn error(&self) -> Option<ImageError> {
        self.error
    }

    /// The part of the image inside the viewport and the last painted clip.
    fn visible(&self) -> Rect {
        let mut visible = self.image.bounds;
        for clip in [self.viewport, self.clip.get()].into_iter().flatten() {
            visible = visible.intersection(&clip).unwrap_or(Rect::ZERO);
        }
        visible
    }

    fn playing(&self) -> bool {
        self.more
            || (self.index > 0
                && self
                    .decoder
                    .loop_count()
                    .is_some_and(|limit| limit == 0 || self.repeats < limit))
    }

    fn advance(&mut self) -> Result<(), ImageError> {
        let index = if !self.more {
            self.decoder = GifDecoder::new(Cursor::new(self.source.clone()))?;
            self.repeats = self.repeats.saturating_add(1);
            0
        } else {
            self.index + 1
        };
        let frame = self.decoder.next_frame()?.ok_or(ImageError::Invalid)?;
        self.more = self.decoder.has_next_frame()?;
        self.index = index;
        self.image.data = frame.image;
        self.delay_ms = delay(frame.delay_ms);
        Ok(())
    }
}

impl Widget for AnimatedImage {
    fn id(&self) -> WidgetId {
        self.image.id()
    }

    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.image.measure(c, ctx)
    }

    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.motion = !ctx.theme.motion.reduced;
        self.image.layout(r, ctx)
    }

    fn wants_tick(&self) -> bool {
        self.motion
            && !self.paused
            && self.error.is_none()
            && self.playing()
            && !self.visible().is_empty()
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.clip.set(Some(c.current_clip()));
        self.image.paint(c, ctx);
    }

    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.paused
            || self.error.is_some()
            || ctx.theme.motion.reduced
            || !self.playing()
            || matches!(event, Event::FocusLost)
        {
            return EventResponse::IGNORED;
        }
        if self.visible().is_empty() {
            // Native windows may gain focus before their first layout.
            return EventResponse {
                request_tick: matches!(event, Event::FocusGained)
                    && self.clip.get().is_none()
                    && self.image.bounds.is_empty(),
                ..EventResponse::IGNORED
            };
        }
        let mut response = EventResponse::IGNORED;
        if let Event::Tick { dt_ms } = *event {
            if dt_ms.is_finite() {
                self.elapsed_ms += dt_ms.max(0.);
            }
            // Bound catch-up work after suspended windows or a stalled host.
            let started = Instant::now();
            for _ in 0..8 {
                if self.elapsed_ms < self.delay_ms || !self.playing() {
                    break;
                }
                self.elapsed_ms -= self.delay_ms;
                if let Err(error) = self.advance() {
                    self.error = Some(error);
                    return response;
                }
                response.needs_repaint = true;
                if started.elapsed() >= self.catch_up {
                    break;
                }
            }
            if self.elapsed_ms >= self.delay_ms {
                self.elapsed_ms = 0.;
            }
        }
        response.request_tick = self.playing();
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Theme, platform::headless::HeadlessHost};

    /// Three 1x1 frames of 10 ms each (played as 100 ms), looping.
    fn gif() -> Vec<u8> {
        let mut data = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff".to_vec();
        data.extend(b"!\xff\x0bNETSCAPE2.0\x03\x01\0\0\0");
        for _ in 0..3 {
            data.extend(b"!\xf9\x04\0\x01\0\0\0,\0\0\0\0\x01\0\x01\0\0");
            // Clear, colour 0, end of information.
            data.extend([2, 2, 0x44, 0x01, 0]);
        }
        data.push(b';');
        data
    }

    #[test]
    fn a_slow_decode_advances_one_frame_per_tick() {
        let Ok(mut widget) = AnimatedImage::new(gif()) else {
            panic!("the test gif decodes");
        };
        widget.catch_up = Duration::ZERO;
        let mut host = HeadlessHost::new(widget, Theme::default_dark(), 64, 64, 1., false);
        host.layout();
        host.dispatch(&Event::Tick { dt_ms: 250. });
        assert_eq!(host.widget.frame_index(), 1);
        // The surplus was dropped rather than queued for the next tick.
        host.dispatch(&Event::Tick { dt_ms: 0. });
        assert_eq!(host.widget.frame_index(), 1);
    }
}
