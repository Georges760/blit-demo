//! The page: the spectrum of the last sweep, the Wi-Fi channels' numbers under it, and the
//! waterfall, all on the same frequencies.

use core::cell::RefCell;

use alloc::format;

use blit::LogicalRect;
use blit_demo_common::lcd_1_3::{HEIGHT, WIDTH};
use blit_demo_common::screen::Ui;
use blit_demo_common::ui::*;
use blit_gui::rectangle::Rectangle;
use blit_widget::layout::rect;

use crate::channels::{self, CHANNELS};
use crate::waterfall::{self, GRID_DB, PER_DB, ROWS, Waterfall};

const HEADER: f32 = 24.0;
const RULER: f32 = 14.0;
const FALL: f32 = ROWS as f32;
const SPECTRUM: f32 = HEIGHT as f32 - HEADER - RULER - FALL;

/// What the page shows.
pub struct View {
    pub data: &'static RefCell<Waterfall>,
    /// The busiest Wi-Fi channel, none while the band is quiet.
    pub busiest: Option<usize>,
}

pub fn page(ui: Ui<'_>, view: &View) {
    let mut root = ui.layout(rect::new());
    root.insert(Rectangle::new().background(BACKGROUND));
    let area = |x: f32, y: f32, width: f32, height: f32| LogicalRect::new(x, y, width, height);
    let width = WIDTH as f32;

    let title = root.child().item(area(8.0, 4.0, 120.0, 18.0));
    bold(title.ui(), "2.4 GHz", 14.0, ORANGE);
    let busiest = match view.busiest {
        Some(channel) => format!("busiest: channel {channel}"),
        None => "quiet".into(),
    };
    let right = root.child().item(area(width - 148.0, 5.0, 140.0, 16.0));
    text_right(right.ui(), &busiest, 12.0, MUTED);

    let spectrum = root.child().item(area(0.0, HEADER, width, SPECTRUM));
    waterfall::spectrum(spectrum.ui(), view.data);
    for db in [GRID_DB, 2 * GRID_DB] {
        let y = HEADER + SPECTRUM - (db * PER_DB) as f32 * SPECTRUM / 256.0;
        let label = root.child().item(area(width - 44.0, y - 12.0, 40.0, 12.0));
        text_right(label.ui(), &format!("{db} dB"), 10.0, MUTED);
    }

    for channel in 1..=CHANNELS {
        let x = channels::column(channel) as f32;
        let number = root
            .child()
            .item(area(x - 10.0, HEADER + SPECTRUM + 1.0, 20.0, RULER - 1.0));
        let colour = if view.busiest == Some(channel) {
            TEXT
        } else {
            MUTED
        };
        text_centre(number.ui(), &format!("{channel}"), 10.0, colour);
    }

    let fall = root
        .child()
        .item(area(0.0, HEIGHT as f32 - FALL, width, FALL));
    waterfall::waterfall(fall.ui(), view.data);
}
