//! The board's 1.47" LCD: an ST7789 driving 172 x 320 of its 240 x 320 pixels (columns 34 to 205),
//! on SPI2 write-only (SCLK GPIO7, MOSI GPIO6, CS GPIO14), its data/command line on GPIO15, its
//! reset on GPIO21. Pixels are RGB565, high byte first; the panel wants its colours inverted.

use embassy_time::Timer;
use esp_hal::Async;
use esp_hal::gpio::Output;
use esp_hal::spi::master::SpiDma;

pub const WIDTH: usize = 172;
pub const HEIGHT: usize = 320;

/// The first of the controller's 240 columns the panel shows.
const COLUMN_OFFSET: u16 = 34;

const SLPOUT: u8 = 0x11;
const NORON: u8 = 0x13;
const INVON: u8 = 0x21;
const DISPON: u8 = 0x29;
const CASET: u8 = 0x2A;
const RASET: u8 = 0x2B;
const RAMWR: u8 = 0x2C;
const MADCTL: u8 = 0x36;
const COLMOD: u8 = 0x3A;

pub struct Display {
    spi: SpiDma<'static, Async>,
    dc: Output<'static>,
}

impl Display {
    /// Resets the controller and sets it up: awake, 16 bits a pixel, colours inverted, on (the
    /// memory still holds what it held, shown once the backlight is on).
    pub async fn new(
        spi: SpiDma<'static, Async>,
        dc: Output<'static>,
        mut reset: Output<'static>,
    ) -> Self {
        reset.set_low();
        Timer::after_millis(10).await;
        reset.set_high();
        Timer::after_millis(120).await;
        let mut display = Self { spi, dc };
        display.command(SLPOUT, &[]).await;
        Timer::after_millis(120).await;
        // rows top to bottom, columns left to right, RGB
        display.command(MADCTL, &[0x00]).await;
        // RGB565
        display.command(COLMOD, &[0x55]).await;
        display.command(INVON, &[]).await;
        display.command(NORON, &[]).await;
        display.command(DISPON, &[]).await;
        Timer::after_millis(20).await;
        display
    }

    async fn command(&mut self, command: u8, parameters: &[u8]) {
        // on the stack, where the DMA reads (constants may sit in flash, where it does not)
        let mut bytes = [0u8; 4];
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

    /// Starts writing the rectangle `width` x `height` at `x`, `y`: the pixels follow with
    /// [`Self::pixels`], row after row.
    pub async fn window(&mut self, x: usize, y: usize, width: usize, height: usize) {
        let x0 = x as u16 + COLUMN_OFFSET;
        let x1 = x0 + width as u16 - 1;
        let y0 = y as u16;
        let y1 = y0 + height as u16 - 1;
        let [a, b] = x0.to_be_bytes();
        let [c, d] = x1.to_be_bytes();
        self.command(CASET, &[a, b, c, d]).await;
        let [a, b] = y0.to_be_bytes();
        let [c, d] = y1.to_be_bytes();
        self.command(RASET, &[a, b, c, d]).await;
        self.command(RAMWR, &[]).await;
        self.dc.set_high();
    }

    /// Pixels of the window, two bytes each, high byte first; they must lie in internal RAM, which
    /// the DMA reads in place.
    pub async fn pixels(&mut self, bytes: &[u8]) {
        self.write(bytes).await;
    }
}
