//! The ESP32-C6-LCD-1.3's pages, drawn by its firmware's `gui.rs` with sample values (those the
//! ESP32-C6-LCD-1.47 logged, the same chip), into the board's `docs/`.

extern crate alloc;

mod display {
    pub const WIDTH: usize = 240;
    pub const HEIGHT: usize = 240;
}

#[path = "../../../ESP32-C6-LCD-1.3/src/gui.rs"]
mod gui;

use blit_demo_common::screen::{FrameStats, Ui};
use blit_demo_screenshots::{save_png, shoot};

const DOCS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../ESP32-C6-LCD-1.3/docs");

fn main() {
    std::fs::create_dir_all(DOCS).expect(DOCS);
    // frame times of a few seconds, microseconds
    let history: Vec<u32> = (0..gui::HISTORY as u32)
        .map(|i| 9_000 + (i * 2_654_435_761u32 >> 20) % 9_000)
        .collect();
    // the page, its frame rate and the last frame's costs (render, send, pixels)
    let pages = [
        ("hello", 145.0, (6_475, 25, 0)),
        ("motion", 50.0, (16_779, 2_385, 5_120)),
        ("colour", 41.0, (24_184, 2_476, 5_888)),
        ("frames", 68.0, (12_504, 2_182, 4_800)),
    ];
    for (page, (name, fps, (render_us, send_us, pixels))) in pages.into_iter().enumerate() {
        let view = gui::View {
            page,
            time: 3.2,
            uptime: 125,
            heap: (44 * 1024, 224 * 1024),
            hue: 200.0,
            stats: FrameStats {
                render_us,
                send_us,
                pixels,
            },
            fps,
            history: &history,
        };
        let rgba = shoot(display::WIDTH, display::HEIGHT, |ui: Ui<'_>| {
            gui::page(ui, &view)
        });
        save_png(
            &format!("{DOCS}/{name}.png"),
            display::WIDTH,
            display::HEIGHT,
            &rgba,
        );
    }
}
