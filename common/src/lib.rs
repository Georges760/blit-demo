//! What the BLIT demos share: the text system with its glyphs rendered at build time, the screen
//! under BLIT (a frame buffer in RAM, the changed rectangles sent to the panel), the widgets and
//! colours of their pages, and the display several firmwares drive.

#![no_std]

extern crate alloc;

pub mod lcd_1_3;
pub mod screen;
pub mod text;
pub mod ui;
