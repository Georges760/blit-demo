//! The boards around their ESP32-C6: Waveshare's ESP32-C6-LCD-1.47 and ESP32-C6-LCD-1.3, the
//! same but their panel. The ST7789 on SPI2 (reset GPIO21, data/command GPIO15, backlight
//! GPIO22), the WS2812 on GPIO8 (sent by the RMT), the BOOT button on GPIO9, the SD card's chip
//! select on GPIO4, and the USB Serial/JTAG port, whose defmt log the board decodes.

use std::sync::{Arc, Mutex};

use defmt_decoder::{DecodeError, Table};
use esp32c6_rax::devices::usb_serial_jtag::{Chunk, Frames};
use esp32c6_rax::{Config, Esp32c6, Event};

use crate::panel::{self, PanelBus, St7789, Window};

pub const PIN_BACKLIGHT: u32 = 22;
pub const PIN_LED: usize = 8;
pub const PIN_BOOT: usize = 9;

/// The two boards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Lcd147,
    Lcd13,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Lcd147 => "ESP32-C6-LCD-1.47",
            Kind::Lcd13 => "ESP32-C6-LCD-1.3",
        }
    }

    /// `1.47` or `1.3`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "1.47" => Some(Kind::Lcd147),
            "1.3" => Some(Kind::Lcd13),
            _ => None,
        }
    }

    /// The part of the controller's memory the panel shows.
    pub fn window(self) -> Window {
        match self {
            Kind::Lcd147 => Window {
                x: 34,
                y: 0,
                width: 172,
                height: 320,
            },
            Kind::Lcd13 => Window {
                x: 0,
                y: 0,
                width: 240,
                height: 240,
            },
        }
    }

    /// The flash on the board, bytes.
    pub fn flash_size(self) -> usize {
        match self {
            Kind::Lcd147 => 8 << 20,
            Kind::Lcd13 => 4 << 20,
        }
    }

    /// The firmware's file name.
    pub fn firmware(self) -> &'static str {
        match self {
            Kind::Lcd147 => "blit-demo-esp32-c6-lcd-1-47",
            Kind::Lcd13 => "blit-demo-esp32-c6-lcd-1-3",
        }
    }
}

pub struct Board {
    pub kind: Kind,
    pub chip: Esp32c6,
    pub panel: Arc<Mutex<St7789>>,
    pub backlight: bool,
    /// The WS2812's colour, RGB.
    pub led: [u8; 3],
    table: Option<Table>,
    frames: Frames,
    /// The log's lines since the last take, and the text line being written.
    log: Vec<String>,
    line: Vec<u8>,
}

impl Board {
    /// The board of `kind` with `elf` in its flash, `rom` the ESP32-C6's ROM.
    pub fn new(kind: Kind, rom: Vec<u8>, elf: &[u8]) -> Result<Self, String> {
        let mut config = Config::new(rom);
        config.flash_size = kind.flash_size();
        let chip = Esp32c6::new(config, elf)?;
        let panel = Arc::new(Mutex::new(St7789::new(kind.window())));
        chip.periph().attach_spi2(Box::new(PanelBus(panel.clone())));
        Ok(Self {
            kind,
            chip,
            panel,
            backlight: false,
            led: [0; 3],
            table: Table::parse(elf).ok().flatten(),
            frames: Frames::default(),
            log: Vec::new(),
            line: Vec::new(),
        })
    }

    /// Runs the board for `duration` ps.
    pub fn run_for(&mut self, duration: u64) -> Option<Event> {
        let event = self.chip.run_for(duration);
        let (levels, output, transmissions) = {
            let mut p = self.chip.periph();
            (
                p.gpio.levels(),
                p.usb_serial_jtag.take_output(),
                p.rmt.take_transmissions(),
            )
        };
        if levels & (1 << panel::PIN_RESET) == 0 {
            self.panel.lock().unwrap().reset();
        }
        self.backlight = levels & (1 << PIN_BACKLIGHT) != 0;
        for t in transmissions {
            if let Some(grb) = ws2812(&t.pulses) {
                self.led = [grb[1], grb[0], grb[2]];
            }
        }
        for chunk in self.frames.feed(&output) {
            match chunk {
                Chunk::Text(text) => {
                    for byte in text {
                        match byte {
                            b'\n' => {
                                let line =
                                    String::from_utf8_lossy(&self.line).trim_end().to_string();
                                self.log.push(line);
                                self.line.clear();
                            }
                            _ => self.line.push(byte),
                        }
                    }
                }
                Chunk::Defmt(frame) => {
                    let Some(table) = &self.table else {
                        continue;
                    };
                    let mut decoder = table.new_stream_decoder();
                    decoder.received(&frame);
                    match decoder.decode() {
                        Ok(f) => {
                            let level = f
                                .level()
                                .map(|l| l.as_str().to_uppercase())
                                .unwrap_or_default();
                            self.log.push(format!("{level:<5} {}", f.display_message()));
                        }
                        Err(DecodeError::Malformed) => {
                            self.log.push("(malformed defmt frame)".into())
                        }
                        Err(DecodeError::UnexpectedEof) => {}
                    }
                }
            }
        }
        event
    }

    /// The BOOT button, held or not.
    pub fn set_boot(&mut self, held: bool) {
        self.chip
            .periph()
            .gpio
            .set_input(PIN_BOOT, held.then_some(false));
    }

    /// The RESET button: the chip restarts, the panel with it (its reset line low meanwhile).
    pub fn reset(&mut self) {
        self.chip.reset();
        self.panel.lock().unwrap().reset();
        self.log.push("emu: RESET".into());
    }

    /// The log's lines since the last call.
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }
}

/// The 24 bits of a WS2812 frame (green, red, blue): a 1 is a long high, a 0 a short one.
fn ws2812(pulses: &[(bool, u64)]) -> Option<[u8; 3]> {
    let bits: Vec<bool> = pulses
        .chunks(2)
        .filter(|c| c.len() == 2 && c[0].0 && !c[1].0)
        .map(|c| c[0].1 > c[1].1)
        .collect();
    if bits.len() < 24 {
        return None;
    }
    let byte = |i: usize| {
        bits[i..i + 8]
            .iter()
            .fold(0u8, |a, &b| a << 1 | u8::from(b))
    };
    Some([byte(0), byte(8), byte(16)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ws2812_frame_reads_green_red_blue() {
        // 0x80, 0x01, 0xFF: a 1 is 0.8 µs high then 0.45 µs low, a 0 the reverse
        let one = [(true, 800_000), (false, 450_000)];
        let zero = [(true, 400_000), (false, 850_000)];
        let mut pulses = Vec::new();
        for byte in [0x80u8, 0x01, 0xFF] {
            for i in (0..8).rev() {
                pulses.extend(if byte >> i & 1 != 0 { one } else { zero });
            }
        }
        assert_eq!(ws2812(&pulses), Some([0x80, 0x01, 0xFF]));
    }
}
