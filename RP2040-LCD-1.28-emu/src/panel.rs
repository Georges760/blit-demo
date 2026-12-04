//! The round LCD: a GC9A01 controller and its 240 x 240 panel, on SPI1 with its chip select on
//! GPIO9, data/command on GPIO8 and reset on GPIO12. It takes the commands the firmware uses
//! (window, memory write, address order, pixel format, inversion, sleep, display on and off) and
//! ignores the parameters of the others (the vendor's).
//!
//! The panel is wired BGR and shows true colours with inversion on: a pixel written in RGB565 with
//! MADCTL's BGR bit set and INVON shows as written.

use std::sync::{Arc, Mutex};

use rp2040_rax::devices::spi::SpiDevice;

pub const SIZE: usize = 240;

pub const PIN_DC: u32 = 8;
pub const PIN_CS: u32 = 9;
pub const PIN_RESET: u32 = 12;

const SLPIN: u8 = 0x10;
const SLPOUT: u8 = 0x11;
const INVOFF: u8 = 0x20;
const INVON: u8 = 0x21;
const DISPOFF: u8 = 0x28;
const DISPON: u8 = 0x29;
const CASET: u8 = 0x2A;
const RASET: u8 = 0x2B;
const RAMWR: u8 = 0x2C;
const MADCTL: u8 = 0x36;
const RAMWRC: u8 = 0x3C;

/// MADCTL bits.
const MY: u8 = 1 << 7;
const MX: u8 = 1 << 6;
const MV: u8 = 1 << 5;
const BGR: u8 = 1 << 3;

pub struct Gc9a01 {
    /// The memory, RGB565 as written.
    ram: Vec<u16>,
    madctl: u8,
    inverted: bool,
    sleeping: bool,
    on: bool,
    /// The command whose parameters come, and those come so far.
    command: Option<u8>,
    params: Vec<u8>,
    columns: (u16, u16),
    rows: (u16, u16),
    /// The memory write's place in its window, and the high byte of a pixel.
    cursor: (u16, u16),
    high: Option<u8>,
    /// Changes at each change of what the panel shows.
    pub generation: u64,
}

impl Default for Gc9a01 {
    fn default() -> Self {
        Self {
            ram: vec![0; SIZE * SIZE],
            madctl: 0,
            inverted: false,
            sleeping: true,
            on: false,
            command: None,
            params: Vec::new(),
            columns: (0, SIZE as u16 - 1),
            rows: (0, SIZE as u16 - 1),
            cursor: (0, 0),
            high: None,
            generation: 0,
        }
    }
}

impl Gc9a01 {
    /// A hardware reset: asleep, off, the registers back to their defaults; the memory stays.
    pub fn reset(&mut self) {
        let ram = std::mem::take(&mut self.ram);
        let generation = self.generation + 1;
        *self = Self {
            ram,
            generation,
            ..Self::default()
        };
    }

    /// Whether the panel shows its memory (awake and on).
    pub fn showing(&self) -> bool {
        !self.sleeping && self.on
    }

    fn command(&mut self, command: u8) {
        self.command = Some(command);
        self.params.clear();
        self.high = None;
        let shown = self.showing();
        match command {
            SLPIN => self.sleeping = true,
            SLPOUT => self.sleeping = false,
            INVOFF => self.inverted = false,
            INVON => self.inverted = true,
            DISPOFF => self.on = false,
            DISPON => self.on = true,
            RAMWR => self.cursor = (self.columns.0, self.rows.0),
            _ => {}
        }
        if matches!(command, INVOFF | INVON) || shown != self.showing() {
            self.generation += 1;
        }
    }

    fn data(&mut self, byte: u8) {
        let Some(command) = self.command else {
            return;
        };
        match command {
            RAMWR | RAMWRC => match self.high.take() {
                None => self.high = Some(byte),
                Some(high) => self.pixel(u16::from_be_bytes([high, byte])),
            },
            CASET | RASET => {
                self.params.push(byte);
                if self.params.len() == 4 {
                    let p = &self.params;
                    let range = (
                        u16::from_be_bytes([p[0], p[1]]),
                        u16::from_be_bytes([p[2], p[3]]),
                    );
                    if command == CASET {
                        self.columns = range;
                    } else {
                        self.rows = range;
                    }
                }
            }
            MADCTL => {
                self.madctl = byte;
                self.generation += 1;
            }
            _ => {}
        }
    }

    /// A pixel at the cursor, which moves along the window's columns, then its rows.
    fn pixel(&mut self, value: u16) {
        let (column, row) = self.cursor;
        let (mut x, mut y) = (usize::from(column), usize::from(row));
        if self.madctl & MV != 0 {
            std::mem::swap(&mut x, &mut y);
        }
        if self.madctl & MX != 0 {
            x = (SIZE - 1).wrapping_sub(x);
        }
        if self.madctl & MY != 0 {
            y = (SIZE - 1).wrapping_sub(y);
        }
        if x < SIZE && y < SIZE {
            self.ram[y * SIZE + x] = value;
            self.generation += 1;
        }
        let (c0, c1) = self.columns;
        let (r0, r1) = self.rows;
        self.cursor = if column >= c1 {
            (c0, if row >= r1 { r0 } else { row + 1 })
        } else {
            (column + 1, row)
        };
    }

    /// What the panel shows, RGBA, row by row: black while asleep or off.
    pub fn picture(&self, rgba: &mut [u8]) {
        let showing = self.showing();
        let swap = self.madctl & BGR == 0;
        for (out, &value) in rgba.chunks_exact_mut(4).zip(&self.ram) {
            let value = if self.inverted { value } else { !value };
            let (r, g, b) = (
                ((value >> 11) & 0x1F) as u8,
                ((value >> 5) & 0x3F) as u8,
                (value & 0x1F) as u8,
            );
            let (r, g, b) = (
                (r << 3) | (r >> 2),
                (g << 2) | (g >> 4),
                (b << 3) | (b >> 2),
            );
            let (r, b) = if swap { (b, r) } else { (r, b) };
            let rgb = if showing { [r, g, b] } else { [0, 0, 0] };
            out.copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }
}

/// The panel as SPI1's device: a byte when the panel is selected and out of reset, a command or
/// data as DC says.
pub struct PanelBus(pub Arc<Mutex<Gc9a01>>);

impl SpiDevice for PanelBus {
    fn transfer(&mut self, _at: u64, word: u16, _bits: u32, pins: u32) -> u16 {
        let high = |pin: u32| pins & (1 << pin) != 0;
        if high(PIN_CS) || !high(PIN_RESET) {
            return 0;
        }
        let mut panel = self.0.lock().unwrap();
        if high(PIN_DC) {
            panel.data(word as u8);
        } else {
            panel.command(word as u8);
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(panel: &mut Gc9a01, command: u8, data: &[u8]) {
        panel.command(command);
        for &b in data {
            panel.data(b);
        }
    }

    #[test]
    fn a_window_fills_column_by_column_then_row_by_row() {
        let mut panel = Gc9a01::default();
        send(&mut panel, MADCTL, &[BGR]);
        send(&mut panel, CASET, &[0, 10, 0, 11]);
        send(&mut panel, RASET, &[0, 20, 0, 21]);
        send(
            &mut panel,
            RAMWR,
            &[0xF8, 0x00, 0x07, 0xE0, 0x00, 0x1F, 0xFF, 0xFF],
        );
        assert_eq!(panel.ram[20 * SIZE + 10], 0xF800);
        assert_eq!(panel.ram[20 * SIZE + 11], 0x07E0);
        assert_eq!(panel.ram[21 * SIZE + 10], 0x001F);
        assert_eq!(panel.ram[21 * SIZE + 11], 0xFFFF);
    }

    #[test]
    fn it_shows_true_colours_awake_inverted_and_bgr() {
        let mut panel = Gc9a01::default();
        send(&mut panel, MADCTL, &[BGR]);
        send(&mut panel, INVON, &[]);
        send(&mut panel, CASET, &[0, 0, 0, 0]);
        send(&mut panel, RASET, &[0, 0, 0, 0]);
        send(&mut panel, RAMWR, &[0xF8, 0x00]);
        let mut rgba = vec![0; SIZE * SIZE * 4];
        panel.picture(&mut rgba);
        assert_eq!(&rgba[..4], &[0, 0, 0, 255], "asleep: black");
        send(&mut panel, SLPOUT, &[]);
        send(&mut panel, DISPON, &[]);
        panel.picture(&mut rgba);
        assert_eq!(&rgba[..4], &[255, 0, 0, 255]);
    }
}
