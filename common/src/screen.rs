//! A display under BLIT: its CPU renderer draws each frame into a frame buffer in RAM, redrawing
//! only the tiles that changed since the frame before, and only the rectangles it redrew are sent
//! to the panel, whose memory holds the rest.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ops::Range;
use core::time::Duration;

use blit::input::Input;
use blit::{FrameInfo, PhysicalRect, Size, Tree, Widget};
use blit_cpu::{Pixel, PixelBuffer, PremultipliedRgbaColor, Renderer, RendererConfig};
use blit_gui::text::FontId;
use embassy_time::Instant;

use crate::text;

/// The text system's mono font; `FontId(0)`, the default, is the sans one.
pub const MONO: FontId = FontId(1);

/// A panel taking RGB565 pixels, high byte first, into a window of its memory.
#[allow(async_fn_in_trait)]
pub trait Panel {
    /// Starts writing the rectangle `width` x `height` at `x`, `y`: the pixels follow with
    /// [`Panel::pixels`], row after row.
    async fn window(&mut self, x: usize, y: usize, width: usize, height: usize);

    /// Pixels of the window, two bytes each.
    async fn pixels(&mut self, bytes: &[u8]);
}

/// A pixel: RGB565 stored high byte first, as the panels read it.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Rgb565(u16);

impl Rgb565 {
    pub const BLACK: Self = Self(0);

    fn value(self) -> u16 {
        u16::from_be(self.0)
    }
}

impl Pixel for Rgb565 {
    fn from_rgb(red: u8, green: u8, blue: u8) -> Self {
        let value =
            (u16::from(red >> 3) << 11) | (u16::from(green >> 2) << 5) | u16::from(blue >> 3);
        Self(value.to_be())
    }

    fn to_rgba(self) -> PremultipliedRgbaColor {
        let value = self.value();
        let (r, g, b) = (
            (value >> 11) as u8,
            ((value >> 5) & 0x3F) as u8,
            (value & 0x1F) as u8,
        );
        PremultipliedRgbaColor {
            red: (r << 3) | (r >> 2),
            green: (g << 2) | (g >> 4),
            blue: (b << 3) | (b >> 2),
            alpha: 255,
        }
    }

    fn blend_translucent(&mut self, color: PremultipliedRgbaColor) {
        let below = self.to_rgba();
        let inverse = 255 - u16::from(color.alpha);
        let channel = |back: u8, front: u8| (u16::from(back) * inverse / 255) as u8 + front;
        *self = Self::from_rgb(
            channel(below.red, color.red),
            channel(below.green, color.green),
            channel(below.blue, color.blue),
        );
    }
}

/// The frame buffer the renderer draws into.
pub struct Frame {
    pixels: &'static mut [Rgb565],
    width: usize,
    height: usize,
}

impl Frame {
    /// Rows `rows` as the bytes the panel takes.
    fn bytes(&self, rows: Range<usize>) -> &[u8] {
        let pixels = &self.pixels[rows.start * self.width..rows.end * self.width];
        // SAFETY: `Rgb565` is a transparent u16, two bytes in the order the panel reads them.
        unsafe { core::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), pixels.len() * 2) }
    }
}

impl PixelBuffer for Frame {
    type Pixel = Rgb565;

    fn width(&self) -> usize {
        self.width
    }

    fn height(&self) -> usize {
        self.height
    }

    fn line_mut(&mut self, line: usize) -> &mut [Rgb565] {
        &mut self.pixels[line * self.width..(line + 1) * self.width]
    }
}

pub type Context = Renderer<Frame>;
pub type Ui<'a> = blit::Ui<'a, Context>;

/// What a frame cost.
#[derive(Clone, Copy, Default)]
pub struct FrameStats {
    /// Building, laying out, painting and rasterizing, microseconds.
    pub render_us: u32,
    /// Sending the changed pixels to the panel, microseconds.
    pub send_us: u32,
    /// Pixels sent.
    pub pixels: u32,
}

pub struct Screen<P> {
    panel: P,
    renderer: Context,
    tree: Tree<Context>,
    /// Rows of a rectangle narrower than the screen, gathered to go out in one transfer.
    staging: &'static mut [u8],
    /// The rectangles the last render changed.
    damage: Vec<PhysicalRect>,
    /// Frames drawn: the first one finds the buffer and the panel holding nothing known.
    frames: u32,
}

impl<P: Panel> Screen<P> {
    /// A screen of `width` x `height` pixels drawn into `frame`; `staging` must hold a row at
    /// least, and it and `frame` must lie where the panel's DMA reads.
    pub fn new(
        panel: P,
        frame: &'static mut [Rgb565],
        width: usize,
        height: usize,
        staging: &'static mut [u8],
        glyph_cache: usize,
    ) -> Self {
        assert!(frame.len() >= width * height && staging.len() >= width * 2);
        let renderer = Renderer::new(
            Frame {
                pixels: frame,
                width,
                height,
            },
            Box::new(text::Engine::default()),
            RendererConfig {
                damage_tile_size: 16,
                glyph_cache_capacity: glyph_cache,
            },
        );
        Self {
            panel,
            renderer,
            tree: Tree::default(),
            staging,
            damage: Vec::new(),
            frames: 0,
        }
    }

    pub fn panel(&self) -> &P {
        &self.panel
    }

    /// Draws the frame `widget` builds, and sends what changed to the panel.
    pub async fn draw<W: Widget<Context>>(&mut self, widget: W) -> FrameStats {
        let start = Instant::now();
        let frame = self.renderer.buffer();
        let size = Size::new(frame.width as f32, frame.height as f32);
        self.renderer.reset_frame();
        let time = Duration::from_micros(start.as_micros());
        self.tree.build(
            &mut self.renderer,
            FrameInfo::new(size),
            time,
            Input::None,
            widget,
        );
        self.tree.layout(&mut self.renderer);
        self.tree.paint(
            &mut self.renderer,
            |renderer, area, radius| renderer.push_clip(area, radius),
            |renderer| renderer.pop_clip(),
        );
        // the buffer holds the frame before, once there was one
        let age = if self.frames > 0 { 1 } else { 0 };
        self.renderer.render(age);
        self.frames = self.frames.saturating_add(1);
        self.damage.clear();
        self.damage.extend(self.renderer.damage());
        let rendered = Instant::now();
        let pixels = self.send().await;
        let sent = Instant::now();
        FrameStats {
            render_us: (rendered - start).as_micros() as u32,
            send_us: (sent - rendered).as_micros() as u32,
            pixels,
        }
    }

    /// Sends the damaged rectangles to the panel; returns the pixels sent.
    async fn send(&mut self) -> u32 {
        let mut pixels = 0;
        let frame = self.renderer.buffer();
        let (screen_width, screen_height) = (frame.width, frame.height);
        for rect in &self.damage {
            let x0 = rect.x.clamp(0, screen_width as i32) as usize;
            let y0 = rect.y.clamp(0, screen_height as i32) as usize;
            let x1 = (rect.x + rect.width).clamp(0, screen_width as i32) as usize;
            let y1 = (rect.y + rect.height).clamp(0, screen_height as i32) as usize;
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let (width, height) = (x1 - x0, y1 - y0);
            pixels += (width * height) as u32;
            self.panel.window(x0, y0, width, height).await;
            if width == screen_width {
                // whole rows lie one after the other in the buffer
                self.panel.pixels(frame.bytes(y0..y1)).await;
                continue;
            }
            let row = width * 2;
            let rows = (self.staging.len() / row).max(1);
            let mut y = y0;
            while y < y1 {
                let end = (y + rows).min(y1);
                let mut used = 0;
                for line in y..end {
                    let bytes = frame.bytes(line..line + 1);
                    self.staging[used..used + row].copy_from_slice(&bytes[x0 * 2..x1 * 2]);
                    used += row;
                }
                self.panel.pixels(&self.staging[..used]).await;
                y = end;
            }
        }
        pixels
    }
}
