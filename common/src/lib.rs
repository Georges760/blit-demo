//! What the BLIT demos share: the text system with its glyphs rendered at build time, the screen
//! under BLIT (a frame buffer in RAM, the changed rectangles sent to the panel), and the widgets
//! and colours of their pages.

#![no_std]

extern crate alloc;

pub mod screen;
pub mod text;
pub mod ui;
