//! The band's recent past, a row of levels for each sweep, and the two drawings of it: the
//! waterfall and the spectrum of the last row.

use core::cell::RefCell;
use core::hash::{Hash, Hasher};

use blit_cpu::Pixel;
use blit_demo_common::lcd_1_3::WIDTH;
use blit_demo_common::screen::{Rgb565, Ui};
use blit_demo_common::ui::{BACKGROUND, EDGE, MUTED, ORANGE, mix};
use blit_gui::color::Color;

/// The band's columns, a pixel each.
pub const COLUMNS: usize = WIDTH;
/// The rows kept, as many as the waterfall shows.
pub const ROWS: usize = 140;

/// Levels a decibel: a level is a byte, 0 the noise floor, 255 some 64 dB above it.
pub const PER_DB: usize = 4;
/// What the held peaks lose each row.
const PEAK_FALL: u8 = 2;
/// The spectrum's grid, a line every so many decibels.
pub const GRID_DB: usize = 20;

/// The colours of the levels, darkest at the noise floor: level, colour.
const RAMP: [(usize, Color); 5] = [
    (0, BACKGROUND),
    (40, Color::rgb(0x4A, 0x2B, 0x10)),
    (110, Color::rgb(0xA8, 0x5C, 0x10)),
    (170, ORANGE),
    (255, Color::rgb(0xFF, 0xF0, 0xD6)),
];

pub struct Waterfall {
    /// A ring, `newest` its last row pushed, the older ones after it.
    rows: [[u8; COLUMNS]; ROWS],
    newest: usize,
    /// Rows pushed since the start.
    pushed: u32,
    /// Each column's strongest level, falling slowly.
    peaks: [u8; COLUMNS],
    palette: [Rgb565; 256],
}

impl Waterfall {
    pub const fn new() -> Self {
        Self {
            rows: [[0; COLUMNS]; ROWS],
            newest: 0,
            pushed: 0,
            peaks: [0; COLUMNS],
            palette: [Rgb565::BLACK; 256],
        }
    }

    /// Fills the palette, once before the first drawing.
    pub fn colour(&mut self) {
        for pair in RAMP.windows(2) {
            let ((from, low), (to, high)) = (pair[0], pair[1]);
            for (i, entry) in self.palette[from..=to].iter_mut().enumerate() {
                *entry = pixel(mix(low, high, i as f32 / (to - from) as f32));
            }
        }
    }

    pub fn push(&mut self, row: &[u8; COLUMNS]) {
        self.newest = (self.newest + ROWS - 1) % ROWS;
        self.rows[self.newest] = *row;
        self.pushed = self.pushed.wrapping_add(1);
        for (peak, &level) in self.peaks.iter_mut().zip(row) {
            *peak = level.max(peak.saturating_sub(PEAK_FALL));
        }
    }

    /// The row pushed `age` rows before the last.
    fn row(&self, age: usize) -> &[u8; COLUMNS] {
        &self.rows[(self.newest + age) % ROWS]
    }
}

fn pixel(colour: Color) -> Rgb565 {
    Rgb565::from_rgb(colour.red, colour.green, colour.blue)
}

/// What BLIT compares with the frame before: the same rows pushed, the same drawing.
#[derive(Clone, Copy)]
struct Drawn {
    data: &'static RefCell<Waterfall>,
    pushed: u32,
}

impl Drawn {
    fn new(data: &'static RefCell<Waterfall>) -> Self {
        let pushed = data.borrow().pushed;
        Self { data, pushed }
    }
}

impl PartialEq for Drawn {
    fn eq(&self, other: &Self) -> bool {
        self.pushed == other.pushed
    }
}

impl Hash for Drawn {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.pushed.hash(state);
    }
}

/// The waterfall over the node's area, [`COLUMNS`] x [`ROWS`] at most, the last row on top.
pub fn waterfall(mut ui: Ui<'_>, data: &'static RefCell<Waterfall>) {
    let drawn = Drawn::new(data);
    ui.paint(move |cx, area| {
        cx.context_mut().record(area).push(drawn, |&drawn, cx| {
            cx.rasterize(drawn, |drawn, cx| {
                let (left, top) = (cx.bounds.x, cx.bounds.y);
                let data = drawn.data.borrow();
                cx.for_each_span(|span| {
                    let row = data.row((span.y - top) as usize);
                    let levels = &row[(span.x - left) as usize..];
                    for (pixel, &level) in span.pixels.iter_mut().zip(levels) {
                        *pixel = data.palette[usize::from(level)];
                    }
                });
            });
        });
    });
}

/// The last row as bars over the node's area, in the waterfall's colours, the held peaks above
/// them and a grid behind.
pub fn spectrum(mut ui: Ui<'_>, data: &'static RefCell<Waterfall>) {
    let drawn = Drawn::new(data);
    ui.paint(move |cx, area| {
        cx.context_mut().record(area).push(drawn, |&drawn, cx| {
            cx.rasterize(drawn, |drawn, cx| {
                let (left, bottom) = (cx.bounds.x, cx.bounds.y + cx.bounds.height);
                let height = cx.bounds.height as usize;
                let data = drawn.data.borrow();
                let (held, grid) = (pixel(MUTED), pixel(EDGE));
                cx.for_each_span(|span| {
                    // the levels this line of pixels stands for
                    let line = (bottom - 1 - span.y) as usize;
                    let (low, high) = (line * 256 / height, (line + 1) * 256 / height);
                    let step = GRID_DB * PER_DB;
                    let on_grid = low / step != high / step && line > 0;
                    let first = (span.x - left) as usize;
                    let columns = data.row(0)[first..].iter().zip(&data.peaks[first..]);
                    for (pixel, (&level, &peak)) in span.pixels.iter_mut().zip(columns) {
                        if usize::from(level) >= high {
                            *pixel = data.palette[low];
                        } else if (low..high).contains(&usize::from(peak)) {
                            *pixel = held;
                        } else if on_grid {
                            *pixel = grid;
                        }
                    }
                });
            });
        });
    });
}
