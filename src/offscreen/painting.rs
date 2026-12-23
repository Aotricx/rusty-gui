//! A picture that is painted in parts, looked at, and then shown exactly as it is.
use std::cell::RefCell;
use std::sync::Arc;

use crate::color::Color;
use crate::geometry::{CornerRadii, Point, Rect, Size};
use crate::paint::Canvas;
#[cfg(not(target_arch = "wasm32"))]
use crate::paint::Pixmap;
use crate::scene::ImageData;

/// The mean light of the parts of a [`Painting`], from the top left, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Light {
    /// How many parts lie beside each other.
    pub wide: u32,
    /// How many rows of parts there are.
    pub high: u32,
    /// Red, green, blue and 255 of each part. The colors are linear: 128 is half of the light of 255.
    pub data: Vec<u8>,
}

/// A picture with a pixel for each one of the screen. Paint it in as many parts as you like, look at
/// what it became with [`Painting::light`], and put it on the screen with [`Canvas::draw_painting`]. What was
/// looked at is what is shown: the same pixels, not another painting of the same thing.
///
/// In a browser the pixels stay in a canvas of the page. Each part is finished when
/// [`Painting::paint`] returns, so a clock around it says what the part cost.
#[derive(Debug)]
pub struct Painting {
    size: Size,
    width: u32,
    height: u32,
    scale: f32,
    #[cfg(target_arch = "wasm32")]
    id: u32,
    #[cfg(target_arch = "wasm32")]
    image: RefCell<Option<Arc<ImageData>>>,
    #[cfg(not(target_arch = "wasm32"))]
    held: RefCell<Held>,
}

/// The pixels, while they are painted and once they are shown.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
enum Held {
    Open(Pixmap),
    Shown(Arc<ImageData>),
}

/// Light of one color number, 64,770 for 255. It is the curve of a screen within 0.7% of white, and a
/// browser can do the same with two multiplications of pictures.
#[cfg(not(target_arch = "wasm32"))]
fn linear(v: u8) -> u32 {
    let v = u32::from(v);
    (v * v * (765 + v)) >> 10
}

impl Painting {
    /// An empty painting for `size` at `scale_factor`. `None` when it is empty or too large, or when the
    /// host draws with fonts of its own and has no paintings.
    #[must_use]
    pub fn new(size: Size, scale_factor: f32) -> Option<Self> {
        let scale = scale_factor.clamp(1.0, 4.0);
        let (width, height) = (
            (size.width * scale).round().max(0.0) as u32,
            (size.height * scale).round().max(0.0) as u32,
        );
        let bytes = ImageData::byte_len(width, height)?;
        if bytes == 0 {
            return None;
        }
        #[cfg(target_arch = "wasm32")]
        {
            use std::sync::atomic::{AtomicU32, Ordering};
            static NEXT: AtomicU32 = AtomicU32::new(1);
            Some(Self {
                size,
                width,
                height,
                scale,
                id: NEXT.fetch_add(1, Ordering::Relaxed),
                image: RefCell::new(None),
            })
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if crate::platform::portable::has_host_fonts() {
                return None;
            }
            let pixmap = Pixmap::with_physical_size(width, height, scale);
            let whole = (pixmap.width, pixmap.height) == (width, height);
            whole.then_some(Self {
                size,
                width,
                height,
                scale,
                held: RefCell::new(Held::Open(pixmap)),
            })
        }
    }

    /// The size it was made for.
    #[must_use]
    pub fn size(&self) -> Size {
        self.size
    }

    /// Physical pixels for each logical one.
    #[must_use]
    pub fn scale_factor(&self) -> f32 {
        self.scale
    }

    /// Forgets what was painted and fills all of it with `background`, without its opacity.
    pub fn start(&mut self, background: Color) {
        let background = background.with_opacity(1.0);
        #[cfg(target_arch = "wasm32")]
        self.send(Some(background), |_| {});
        #[cfg(not(target_arch = "wasm32"))]
        self.paint(|canvas| canvas.clear(background));
    }

    /// Paints over what is there. The top left corner is [`Point::ZERO`].
    pub fn paint(&mut self, draw: impl FnOnce(&mut Canvas<'_>)) {
        #[cfg(target_arch = "wasm32")]
        self.send(None, draw);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let held = self.held.get_mut();
            if let Held::Shown(image) = held {
                let mut pixmap = Pixmap::with_physical_size(1, 1, self.scale);
                (pixmap.width, pixmap.height) = (self.width, self.height);
                // Nobody else has it any more, unless it is being shown right now.
                pixmap.data = match Arc::try_unwrap(std::mem::replace(
                    image,
                    Arc::new(ImageData::from_solid(0, 0, Color::TRANSPARENT)),
                )) {
                    Ok(image) => image.into_rgba(),
                    Err(image) => image.rgba().to_vec(),
                };
                *held = Held::Open(pixmap);
            }
            if let Held::Open(pixmap) = held {
                draw(&mut pixmap.canvas());
            }
        }
    }

    /// The mean light of parts `part` logical pixels wide and high, or `None` where nobody can read
    /// what was painted, as in a browser that protects a person from being recognized.
    ///
    /// The last column and row stand for as much as is left. In a browser a part is a mean that weighs
    /// its pixels a little differently, never something that is not there.
    #[must_use]
    pub fn light(&self, part: f32) -> Option<Light> {
        let part = part * self.scale;
        if !(part.is_finite() && part >= 1.0) {
            return None;
        }
        let along = |pixels: u32| ((pixels as f32 / part).ceil() as u32).max(1);
        let (wide, high) = (along(self.width), along(self.height));
        #[cfg(target_arch = "wasm32")]
        let data = {
            let mut data = vec![0u8; (wide * high * 4) as usize];
            // SAFETY: a synchronous import that never calls back. It writes `wide * high * 4` bytes at
            // `out`, which is how long the buffer is.
            let done =
                unsafe { host::rg_painting_light(self.id, part, wide, high, data.as_mut_ptr()) };
            (done != 0).then_some(data)?
        };
        #[cfg(not(target_arch = "wasm32"))]
        let data = match &*self.held.borrow() {
            Held::Open(pixmap) => means(&pixmap.data, self.width as usize, part, wide, high),
            Held::Shown(image) => means(image.rgba(), self.width as usize, part, wide, high),
        };
        Some(Light { wide, high, data })
    }

    /// What a canvas shows of it.
    fn image(&self) -> Option<Arc<ImageData>> {
        #[cfg(target_arch = "wasm32")]
        return self.image.borrow().clone();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut held = self.held.borrow_mut();
            if let Held::Open(pixmap) = &mut *held {
                let rgba = std::mem::take(&mut pixmap.data);
                let image = ImageData::new(self.width, self.height, rgba)?;
                *held = Held::Shown(Arc::new(image));
            }
            match &*held {
                Held::Shown(image) => Some(Arc::clone(image)),
                Held::Open(_) => None,
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn send(&mut self, start: Option<Color>, draw: impl FnOnce(&mut Canvas<'_>)) {
        let mut scene =
            crate::scene::SceneBuilder::with_background(start.unwrap_or(Color::TRANSPARENT));
        draw(&mut Canvas::record(
            &mut scene,
            self.size.width,
            self.size.height,
        ));
        let stream = crate::platform::portable::stream(&scene.finish(), self.size);
        // SAFETY: a synchronous import that never calls back and reads `len` bytes at `ptr`.
        unsafe {
            host::rg_painting_paint(
                self.id,
                self.width,
                self.height,
                self.scale,
                i32::from(start.is_some()),
                stream.as_ptr(),
                stream.len() as u32,
            );
        }
        // A new number tells the scene that there is something new to show.
        let image = ImageData::hosted(self.width, self.height, self.id);
        self.image = RefCell::new(Some(Arc::new(image)));
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for Painting {
    fn drop(&mut self) {
        // SAFETY: a synchronous import that never calls back and takes a number.
        unsafe { host::rg_painting_drop(self.id) }
    }
}

#[cfg(target_arch = "wasm32")]
mod host {
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        pub fn rg_painting_paint(
            id: u32,
            w: u32,
            h: u32,
            scale: f32,
            start: i32,
            ptr: *const u8,
            len: u32,
        );
        pub fn rg_painting_light(id: u32, part: f32, wide: u32, high: u32, out: *mut u8) -> i32;
        pub fn rg_painting_drop(id: u32);
    }
}

/// The mean light of each part. Every pixel belongs to the part its middle lies in.
#[cfg(not(target_arch = "wasm32"))]
fn means(rgba: &[u8], width: usize, part: f32, wide: u32, high: u32) -> Vec<u8> {
    let (wide, high) = (wide as usize, high as usize);
    let of = |pixel: usize, most: usize| (((pixel as f32 + 0.5) / part) as usize).min(most - 1);
    let mut data = vec![255u8; wide * high * 4];
    // Sums of the rows of one part, a number for each byte, so that this is one plain loop.
    let mut sums = vec![0u32; width * 4];
    let columns: Vec<usize> = (0..width).map(|x| of(x, wide)).collect();
    let mut rows = rgba.chunks_exact(width * 4).enumerate().peekable();
    let mut counted = 0u32;
    let mut across = vec![[0u32; 4]; wide];
    while let Some((y, row)) = rows.next() {
        for (sum, v) in sums.iter_mut().zip(row) {
            *sum += linear(*v);
        }
        counted += 1;
        let at = of(y, high);
        if rows.peek().is_some_and(|(next, _)| of(*next, high) == at) {
            continue;
        }
        across.fill([0; 4]);
        for (column, sum) in columns.iter().zip(sums.chunks_exact(4)) {
            let all = &mut across[*column];
            for (all, v) in all.iter_mut().zip([sum[0], sum[1], sum[2], counted]) {
                *all += v;
            }
        }
        let out = data[at * wide * 4..(at + 1) * wide * 4].chunks_exact_mut(4);
        for (out, sum) in out.zip(&across) {
            let white = u64::from(sum[3].max(1)) * u64::from(linear(255));
            for (out, v) in out.iter_mut().zip(&sum[..3]) {
                *out = ((u64::from(*v) * 255 + white / 2) / white) as u8;
            }
        }
        sums.fill(0);
        counted = 0;
    }
    data
}

impl Canvas<'_> {
    /// Shows a [`Painting`] with its corner at the whole pixel next to `at`, so that each of its pixels
    /// lands on one of the screen. One without a picture draws nothing.
    ///
    /// Inside an opacity group a browser shows nothing of it, since its pixels are not on this side.
    pub fn draw_painting(&mut self, painting: &Painting, at: Point) {
        let Some(image) = painting.image() else {
            return;
        };
        let scale = painting.scale;
        let whole = |v: f32| (v * scale).round() / scale;
        let place = Rect::new(
            whole(at.x),
            whole(at.y),
            painting.width as f32 / scale,
            painting.height as f32 / scale,
        );
        self.draw_shared_image(&image, place, place, CornerRadii::ZERO, 1.0);
    }
}
