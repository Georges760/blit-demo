//! The display under BLIT: its CPU renderer draws each frame into a frame buffer in RAM, redrawing
//! only the tiles that changed since the frame before, and only the rectangles it redrew are sent
//! to the panel, whose memory holds the rest.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::time::Duration;

use blit::input::Input;
use blit::{FrameInfo, PhysicalRect, Size, Tree, Widget};
use blit_cpu::{Pixel, PixelBuffer, PremultipliedRgbaColor, Renderer, RendererConfig};
use blit_gui::text::FontId;
use embassy_time::Instant;
use static_cell::ConstStaticCell;

use crate::display::{Display, HEIGHT, WIDTH};
use crate::text;

/// The text system's mono font; `FontId(0)`, the default, is the sans one.
pub const MONO: FontId = FontId(1);

/// The frame buffer, in the byte order the panel takes.
static FRAME: ConstStaticCell<[Rgb565; WIDTH * HEIGHT]> =
    ConstStaticCell::new([Rgb565(0); WIDTH * HEIGHT]);

/// Rows of a rectangle narrower than the screen, gathered to go out in one transfer.
const STAGING: usize = 8 * 1024;
static STAGING_BUFFER: ConstStaticCell<[u8; STAGING]> = ConstStaticCell::new([0; STAGING]);

/// A pixel: RGB565 stored high byte first, as the panel reads it.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Rgb565(u16);

impl Rgb565 {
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
pub struct Frame(&'static mut [Rgb565; WIDTH * HEIGHT]);

impl Frame {
    /// Rows `rows` as the bytes the panel takes.
    fn bytes(&self, rows: core::ops::Range<usize>) -> &[u8] {
        let pixels = &self.0[rows.start * WIDTH..rows.end * WIDTH];
        // SAFETY: `Rgb565` is a transparent u16, two bytes in the order the panel reads them.
        unsafe { core::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), pixels.len() * 2) }
    }
}

impl PixelBuffer for Frame {
    type Pixel = Rgb565;

    fn width(&self) -> usize {
        WIDTH
    }

    fn height(&self) -> usize {
        HEIGHT
    }

    fn line_mut(&mut self, line: usize) -> &mut [Rgb565] {
        &mut self.0[line * WIDTH..(line + 1) * WIDTH]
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

pub struct Screen {
    display: Display,
    renderer: Context,
    tree: Tree<Context>,
    staging: &'static mut [u8; STAGING],
    /// The rectangles the last render changed.
    damage: Vec<PhysicalRect>,
    /// Frames drawn: the first one finds the buffer and the panel holding nothing known.
    frames: u32,
}

impl Screen {
    pub fn new(display: Display) -> Self {
        let renderer = Renderer::new(
            Frame(FRAME.take()),
            Box::new(text::Engine::default()),
            RendererConfig {
                damage_tile_size: 16,
                glyph_cache_capacity: 16 * 1024,
            },
        );
        Self {
            display,
            renderer,
            tree: Tree::default(),
            staging: STAGING_BUFFER.take(),
            damage: Vec::new(),
            frames: 0,
        }
    }

    /// Draws the frame `widget` builds, and sends what changed to the panel.
    pub async fn draw<W: Widget<Context>>(&mut self, widget: W) -> FrameStats {
        let start = Instant::now();
        self.renderer.reset_frame();
        let time = Duration::from_micros(start.as_micros());
        let info = FrameInfo::new(Size::new(WIDTH as f32, HEIGHT as f32));
        self.tree
            .build(&mut self.renderer, info, time, Input::None, widget);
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
        for rect in &self.damage {
            let x0 = rect.x.clamp(0, WIDTH as i32) as usize;
            let y0 = rect.y.clamp(0, HEIGHT as i32) as usize;
            let x1 = (rect.x + rect.width).clamp(0, WIDTH as i32) as usize;
            let y1 = (rect.y + rect.height).clamp(0, HEIGHT as i32) as usize;
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let (width, height) = (x1 - x0, y1 - y0);
            pixels += (width * height) as u32;
            self.display.window(x0, y0, width, height).await;
            if width == WIDTH {
                // whole rows lie one after the other in the buffer
                self.display.pixels(frame.bytes(y0..y1)).await;
                continue;
            }
            let row = width * 2;
            let rows = (STAGING / row).max(1);
            let mut y = y0;
            while y < y1 {
                let end = (y + rows).min(y1);
                let mut used = 0;
                for line in y..end {
                    let bytes = frame.bytes(line..line + 1);
                    self.staging[used..used + row].copy_from_slice(&bytes[x0 * 2..x1 * 2]);
                    used += row;
                }
                self.display.pixels(&self.staging[..used]).await;
                y = end;
            }
        }
        pixels
    }
}
