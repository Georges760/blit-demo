//! The board's 1.28" round LCD: a GC9A01, 240 x 240, on SPI1 write-only in mode 3 (CLK GPIO10,
//! MOSI GPIO11), its chip select on GPIO9 (low for each command or block of pixels), data/command
//! on GPIO8, reset on GPIO12. Pixels are RGB565, high byte first; the panel wants its colours
//! inverted, and its memory in BGR order.

use blit_demo_common::screen::Panel;
use embassy_rp::gpio::Output;
use embassy_rp::peripherals::SPI1;
use embassy_rp::spi::{Async, Spi};
use embassy_time::Timer;

pub const WIDTH: usize = 240;
pub const HEIGHT: usize = 240;

const SLPOUT: u8 = 0x11;
const INVON: u8 = 0x21;
const DISPON: u8 = 0x29;
const CASET: u8 = 0x2A;
const RASET: u8 = 0x2B;
const RAMWR: u8 = 0x2C;
const TEON: u8 = 0x35;
const MADCTL: u8 = 0x36;
const COLMOD: u8 = 0x3A;

/// The controller's registers, set in this order: command, parameters. Most are the vendor's,
/// undocumented: power, gate and source timings, gamma.
const SETUP: &[(u8, &[u8])] = &[
    (0xEF, &[]),
    (0xEB, &[0x14]),
    // the vendor's registers open
    (0xFE, &[]),
    (0xEF, &[]),
    (0xEB, &[0x14]),
    (0x84, &[0x40]),
    (0x85, &[0xFF]),
    (0x86, &[0xFF]),
    (0x87, &[0xFF]),
    (0x88, &[0x0A]),
    (0x89, &[0x21]),
    (0x8A, &[0x00]),
    (0x8B, &[0x80]),
    (0x8C, &[0x01]),
    (0x8D, &[0x01]),
    (0x8E, &[0xFF]),
    (0x8F, &[0xFF]),
    (0xB6, &[0x00, 0x20]),
    // rows top to bottom, columns left to right, BGR
    (MADCTL, &[0x08]),
    // RGB565
    (COLMOD, &[0x55]),
    (0x90, &[0x08, 0x08, 0x08, 0x08]),
    (0xBD, &[0x06]),
    (0xBC, &[0x00]),
    (0xFF, &[0x60, 0x01, 0x04]),
    (0xC3, &[0x13]),
    (0xC4, &[0x13]),
    (0xC9, &[0x22]),
    (0xBE, &[0x11]),
    (0xE1, &[0x10, 0x0E]),
    (0xDF, &[0x21, 0x0C, 0x02]),
    (0xF0, &[0x45, 0x09, 0x08, 0x08, 0x26, 0x2A]),
    (0xF1, &[0x43, 0x70, 0x72, 0x36, 0x37, 0x6F]),
    (0xF2, &[0x45, 0x09, 0x08, 0x08, 0x26, 0x2A]),
    (0xF3, &[0x43, 0x70, 0x72, 0x36, 0x37, 0x6F]),
    (0xED, &[0x1B, 0x0B]),
    (0xAE, &[0x77]),
    (0xCD, &[0x63]),
    (
        0x70,
        &[0x07, 0x07, 0x04, 0x0E, 0x0F, 0x09, 0x07, 0x08, 0x03],
    ),
    (0xE8, &[0x34]),
    (
        0x62,
        &[
            0x18, 0x0D, 0x71, 0xED, 0x70, 0x70, 0x18, 0x0F, 0x71, 0xEF, 0x70, 0x70,
        ],
    ),
    (
        0x63,
        &[
            0x18, 0x11, 0x71, 0xF1, 0x70, 0x70, 0x18, 0x13, 0x71, 0xF3, 0x70, 0x70,
        ],
    ),
    (0x64, &[0x28, 0x29, 0xF1, 0x01, 0xF1, 0x00, 0x07]),
    (
        0x66,
        &[0x3C, 0x00, 0xCD, 0x67, 0x45, 0x45, 0x10, 0x00, 0x00, 0x00],
    ),
    (
        0x67,
        &[0x00, 0x3C, 0x00, 0x00, 0x00, 0x01, 0x54, 0x10, 0x32, 0x98],
    ),
    (0x74, &[0x10, 0x85, 0x80, 0x00, 0x00, 0x4E, 0x00]),
    (0x98, &[0x3E, 0x07]),
    (TEON, &[]),
    (INVON, &[]),
];

pub struct Display {
    spi: Spi<'static, SPI1, Async>,
    dc: Output<'static>,
    cs: Output<'static>,
    /// Held high: a dropped pin goes back to its pull-down, which resets the panel.
    _reset: Output<'static>,
}

impl Display {
    /// Resets the controller and sets it up, then wakes it and turns it on (the memory still holds
    /// what it held, shown once the backlight is on).
    pub async fn new(
        spi: Spi<'static, SPI1, Async>,
        dc: Output<'static>,
        cs: Output<'static>,
        mut reset: Output<'static>,
    ) -> Self {
        reset.set_high();
        Timer::after_millis(10).await;
        reset.set_low();
        Timer::after_millis(10).await;
        reset.set_high();
        Timer::after_millis(200).await;
        let mut display = Self {
            spi,
            dc,
            cs,
            _reset: reset,
        };
        for &(command, parameters) in SETUP {
            display.command(command, parameters).await;
        }
        display.command(SLPOUT, &[]).await;
        Timer::after_millis(120).await;
        display.command(DISPON, &[]).await;
        Timer::after_millis(20).await;
        display
    }

    /// A command and its parameters, the panel selected for them alone, written by the CPU: a
    /// few bytes, which may lie in flash.
    async fn command(&mut self, command: u8, parameters: &[u8]) {
        self.cs.set_low();
        self.dc.set_low();
        self.blocking_write(&[command]);
        if !parameters.is_empty() {
            self.dc.set_high();
            self.blocking_write(parameters);
        }
        self.cs.set_high();
    }

    fn blocking_write(&mut self, bytes: &[u8]) {
        if let Err(e) = self.spi.blocking_write(bytes) {
            log::warn!("display: SPI {e:?}");
        }
    }

    async fn write(&mut self, bytes: &[u8]) {
        if let Err(e) = self.spi.write(bytes).await {
            log::warn!("display: SPI {e:?}");
        }
    }
}

impl Panel for Display {
    async fn window(&mut self, x: usize, y: usize, width: usize, height: usize) {
        let x1 = (x + width - 1) as u16;
        let y1 = (y + height - 1) as u16;
        let [a, b] = (x as u16).to_be_bytes();
        let [c, d] = x1.to_be_bytes();
        self.command(CASET, &[a, b, c, d]).await;
        let [a, b] = (y as u16).to_be_bytes();
        let [c, d] = y1.to_be_bytes();
        self.command(RASET, &[a, b, c, d]).await;
        self.command(RAMWR, &[]).await;
    }

    /// The memory write goes on across the selections, until the next command.
    async fn pixels(&mut self, bytes: &[u8]) {
        self.cs.set_low();
        self.dc.set_high();
        self.write(bytes).await;
        self.cs.set_high();
    }
}
