//! The board's 1.3" LCD: an ST7789V2 driving 240 x 240 of its 240 x 320 pixels (rows 0 to 239), on
//! SPI2 write-only (SCLK GPIO7, MOSI GPIO6, CS GPIO14), its data/command line on GPIO15, its reset
//! on GPIO21. Pixels are RGB565, high byte first; the panel wants its colours inverted.

use blit_demo_common::screen::Panel;
use embassy_time::Timer;
use esp_hal::Async;
use esp_hal::gpio::Output;
use esp_hal::spi::master::SpiDma;

pub const WIDTH: usize = 240;
pub const HEIGHT: usize = 240;

const SLPOUT: u8 = 0x11;
const INVON: u8 = 0x21;
const DISPON: u8 = 0x29;
const CASET: u8 = 0x2A;
const RASET: u8 = 0x2B;
const RAMWR: u8 = 0x2C;
const MADCTL: u8 = 0x36;
const COLMOD: u8 = 0x3A;

/// The controller's registers after it wakes, set in this order: command, parameters (the
/// vendor's porch, voltages and gamma).
const SETUP: &[(u8, &[u8])] = &[
    // rows top to bottom, columns left to right, RGB
    (MADCTL, &[0x00]),
    // RGB565
    (COLMOD, &[0x05]),
    // pixels high byte first (bit 3 of the second parameter clear)
    (0xB0, &[0x00, 0xE0]),
    (0xB2, &[0x0C, 0x0C, 0x00, 0x33, 0x33]),
    (0xB7, &[0x35]),
    (0xBB, &[0x35]),
    (0xC0, &[0x2C]),
    (0xC2, &[0x01]),
    (0xC3, &[0x13]),
    (0xC4, &[0x20]),
    (0xC6, &[0x0F]),
    (0xD0, &[0xA4, 0xA1]),
    (0xD6, &[0xA1]),
    (
        0xE0,
        &[
            0xF0, 0x00, 0x04, 0x04, 0x04, 0x05, 0x29, 0x33, 0x3E, 0x38, 0x12, 0x12, 0x28, 0x30,
        ],
    ),
    (
        0xE1,
        &[
            0xF0, 0x07, 0x0A, 0x0D, 0x0B, 0x07, 0x28, 0x33, 0x3E, 0x36, 0x14, 0x14, 0x29, 0x32,
        ],
    ),
    (INVON, &[]),
];

pub struct Display {
    spi: SpiDma<'static, Async>,
    dc: Output<'static>,
    /// Held high for the panel's life.
    _reset: Output<'static>,
}

impl Display {
    /// Resets the controller, wakes it and sets it up, then turns it on (the memory still holds
    /// what it held, shown once the backlight is on).
    pub async fn new(
        spi: SpiDma<'static, Async>,
        dc: Output<'static>,
        mut reset: Output<'static>,
    ) -> Self {
        reset.set_low();
        Timer::after_millis(50).await;
        reset.set_high();
        Timer::after_millis(50).await;
        let mut display = Self {
            spi,
            dc,
            _reset: reset,
        };
        display.command(SLPOUT, &[]).await;
        Timer::after_millis(120).await;
        for &(command, parameters) in SETUP {
            display.command(command, parameters).await;
        }
        display.command(SLPOUT, &[]).await;
        Timer::after_millis(120).await;
        display.command(DISPON, &[]).await;
        Timer::after_millis(20).await;
        display
    }

    async fn command(&mut self, command: u8, parameters: &[u8]) {
        // on the stack, where the DMA reads (constants may sit in flash, where it does not)
        let mut bytes = [0u8; 16];
        bytes[0] = command;
        self.dc.set_low();
        self.write(&bytes[..1]).await;
        if !parameters.is_empty() {
            bytes[..parameters.len()].copy_from_slice(parameters);
            self.dc.set_high();
            self.write(&bytes[..parameters.len()]).await;
        }
    }

    async fn write(&mut self, bytes: &[u8]) {
        if let Err(e) = self.spi.write_async(bytes).await {
            defmt::warn!("display: SPI {}", e);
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
        self.dc.set_high();
    }

    /// The bytes must lie in internal RAM, which the DMA reads in place.
    async fn pixels(&mut self, bytes: &[u8]) {
        self.write(bytes).await;
    }
}
