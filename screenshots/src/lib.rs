//! A board's pages drawn on the PC by its firmware's own code: the screen of `blit-demo-common`
//! on a panel that keeps what it is sent (its windows and RGB565 pixels, as the board's panel
//! does), the picture saved as a PNG file.

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use blit::Widget;
use blit_demo_common::screen::{self, Panel, Rgb565, Screen};

/// A panel keeping its memory: RGB565, the window being written and where in it.
struct Capture {
    width: usize,
    memory: Vec<u16>,
    window: (usize, usize, usize, usize),
    at: usize,
    high: Option<u8>,
}

impl Panel for Capture {
    async fn window(&mut self, x: usize, y: usize, width: usize, height: usize) {
        self.window = (x, y, width, height);
        self.at = 0;
        self.high = None;
    }

    async fn pixels(&mut self, bytes: &[u8]) {
        let (x0, y0, w, h) = self.window;
        for &b in bytes {
            match self.high.take() {
                None => self.high = Some(b),
                Some(high) => {
                    let (x, y) = (x0 + self.at % w, y0 + self.at / w % h);
                    self.memory[y * self.width + x] = u16::from_be_bytes([high, b]);
                    self.at += 1;
                }
            }
        }
    }
}

/// Runs a future that never waits.
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
    }
}

/// The page `widget` builds on a `width` x `height` screen, RGBA.
pub fn shoot<W: Widget<screen::Context>>(width: usize, height: usize, widget: W) -> Vec<u8> {
    let frame: &'static mut [Rgb565] =
        Box::leak(vec![Rgb565::BLACK; width * height].into_boxed_slice());
    let staging: &'static mut [u8] = Box::leak(vec![0u8; 8 * 1024].into_boxed_slice());
    let capture = Capture {
        width,
        memory: vec![0; width * height],
        window: (0, 0, width, height),
        at: 0,
        high: None,
    };
    let mut screen = Screen::new(capture, frame, width, height, staging, 16 * 1024);
    block_on(screen.draw(widget));
    let memory = &screen.panel().memory;
    let mut rgba = Vec::with_capacity(width * height * 4);
    for &value in memory {
        let (r, g, b) = (
            (value >> 11) as u8,
            ((value >> 5) & 0x3F) as u8,
            (value & 0x1F) as u8,
        );
        rgba.extend_from_slice(&[
            (r << 3) | (r >> 2),
            (g << 2) | (g >> 4),
            (b << 3) | (b >> 2),
            255,
        ]);
    }
    rgba
}

/// Saves `rgba`, `width` x `height`, as the PNG file `path`.
pub fn save_png(path: &str, width: usize, height: usize, rgba: &[u8]) {
    let file = std::fs::File::create(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut encoder = png::Encoder::new(file, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("PNG header");
    writer.write_image_data(rgba).expect("PNG data");
    println!("{path}");
}
