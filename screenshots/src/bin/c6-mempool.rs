//! `c6-mempool`'s page, drawn by its firmware's `gui.rs` from messages mempool.space sent, into
//! the project's `docs/`. Its tests are those of the firmware's `mempool.rs`.

extern crate alloc;

#[path = "../../../c6-mempool/src/gui.rs"]
mod gui;
#[path = "../../../c6-mempool/src/mempool.rs"]
mod mempool;

use blit_demo_common::lcd_1_3::{HEIGHT, WIDTH};
use blit_demo_common::screen::Ui;
use blit_demo_screenshots::{save_png, shoot};
use gui::{Link, View};
use mempool::{LONGEST_STRING, Reader, State, WANT};

const PROJECT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../c6-mempool");

fn main() {
    let docs = format!("{PROJECT}/docs");
    std::fs::create_dir_all(&docs).expect(&docs);
    println!("asked with {WANT}");
    let mut state = State::default();
    let shot = |name: &str, view: &View<'_>| {
        let rgba = shoot(WIDTH, HEIGHT, |ui: Ui<'_>| gui::page(ui, view));
        save_png(&format!("{docs}/{name}.png"), WIDTH, HEIGHT, &rgba);
    };
    shot(
        "connecting",
        &View {
            state: &State::default(),
            link: Link::Server,
            trouble: None,
            now: None,
            origin: 0,
        },
    );
    for file in ["first", "update"] {
        let path = format!("{PROJECT}/messages/{file}.json");
        let bytes = std::fs::read(&path).expect(&path);
        let mut strings = [0; LONGEST_STRING];
        let mut reader = Reader::new(&mut strings);
        for piece in bytes.chunks(512) {
            reader.push(piece).expect(&path);
        }
        state.apply(reader.finish().expect(&path));
    }
    let tip = &state.blocks[0];
    shot(
        "page",
        &View {
            state: &state,
            link: Link::Live,
            trouble: None,
            now: Some(tip.time + 340),
            origin: tip.height,
        },
    );
}
