//! The ESP32-C6's radio as a receiver of raw samples: tuned anywhere in the 2.4 GHz band, its
//! converters' output written to memory by the baseband's dump engine. It never transmits.
//!
//! Derived from ESP-SDR (<https://github.com/ESPARGOS/esp-sdr>, GPL-3.0-or-later): the sequence of
//! `main/targets/esp32c6/chip.h` and `main/families/c5_c6_c61/receiver.c`.

use core::arch::asm;

use esp_hal::delay::Delay;
use esp_hal::time::{Duration, Instant};

/// The capture memory: the start of the third of the four 128 KB banks of RAM, the bank lent to the
/// dump engine while it writes. `capture.x` keeps the statics out of it.
const MEMORY: *mut u32 = 0x4084_0000 as *mut u32;
/// The samples one capture holds at most.
pub const MAX_SAMPLES: usize = 16_380;

/// Which banks of RAM the dump engine owns (bits 8 to 11).
const SRAM_USAGE: *mut u32 = 0x6009_5004 as *mut u32;
/// The modem's clock gates, and those forced on whatever its power state.
const MODEM_CLOCKS: *mut u32 = 0x600A_9804 as *mut u32;
const MODEM_CLOCKS_POWER: *mut u32 = 0x600A_980C as *mut u32;
const MODEM_CLOCKS_1: *mut u32 = 0x600A_9814 as *mut u32;
/// The dump engine: its control, its source, the signals it records.
const DUMP_CONTROL: *mut u32 = 0x600A_9004 as *mut u32;
const DUMP_SOURCE: *mut u32 = 0x600A_9008 as *mut u32;
const DUMP_LANES: *mut u32 = 0x600A_9014 as *mut u32;
const DUMP_MODE: *mut u32 = 0x600A_20B4 as *mut u32;
/// The receiver's gain: forced (bit 23) to the index of bits 24 to 31, the highest calibrated
/// index in bits 8 to 14.
const GAIN: *mut u32 = 0x600A_702C as *mut u32;

const GAIN_FORCED: u32 = 1 << 23;
/// The baseband filter on the analog registers' bus: its block, its host, the registers of I and Q,
/// their code (the higher the narrower).
const FILTER: (u32, u32, [u32; 2]) = (0x67, 1, [4, 5]);
const FILTER_CODE: u32 = 0x3F;
const DUMP_ENABLE: u32 = 1 << 31;
const DUMP_TRIGGER: u32 = 1 << 19;
const DUMP_DONE: u32 = 1 << 18;

// the PHY library's and the ROM's
unsafe extern "C" {
    fn chip_v7_set_chan(mhz: u32, mode: u32);
    fn phy_set_freq(mhz: u32, offset_khz: i32);
    fn ram_stop_tx_tone(stop: u32);
    fn pbus_workmode();
    fn rom_pbus_xpd_tx_off();
    fn ram_pbus_xpd_rx_on(on: u32);
    fn set_rxclk_en(on: u32);
    fn rom_chip_i2c_readReg(block: u32, host: u32, register: u32) -> u32;
    fn rom_chip_i2c_writeReg(block: u32, host: u32, register: u32, value: u32);
}

fn read(register: *mut u32) -> u32 {
    // SAFETY: the registers above, each a word of the modem or the system
    unsafe { register.read_volatile() }
}

fn write(register: *mut u32, value: u32) {
    // SAFETY: as for `read`
    unsafe { register.write_volatile(value) }
}

fn fence() {
    // SAFETY: orders memory accesses, nothing else
    unsafe { asm!("fence rw, rw") }
}

fn filter() -> [u32; 2] {
    let (block, host, registers) = FILTER;
    // SAFETY: the PHY is on
    registers.map(|r| unsafe { rom_chip_i2c_readReg(block, host, r) })
}

fn set_filter(values: [u32; 2]) {
    let (block, host, registers) = FILTER;
    for (register, value) in registers.into_iter().zip(values) {
        // SAFETY: the PHY is on
        unsafe { rom_chip_i2c_writeReg(block, host, register, value) }
    }
}

#[derive(Debug, Clone, Copy, defmt::Format)]
pub enum Gain {
    /// The receiver's own control.
    Automatic,
    /// An index of the PHY's calibrated table, up to [`Radio::max_gain`].
    #[expect(dead_code, reason = "the automatic gain does for now")]
    Index(u32),
}

/// The dump engine did not finish.
#[derive(Debug, Clone, Copy, defmt::Format)]
pub struct Timeout;

pub struct Radio {
    delay: Delay,
    gain: Gain,
    /// The filter's registers as the calibration left them.
    filter: [u32; 2],
}

impl Radio {
    /// Powers the radio's analog part and calibrates it. Once: the capture memory is its own.
    pub fn new(gain: Gain) -> Self {
        esp_phy::enable_phy_with_wifi_rx();
        let radio = Self {
            delay: Delay::new(),
            gain,
            filter: filter(),
        };
        radio.clocks();
        radio
    }

    fn clocks(&self) {
        write(MODEM_CLOCKS, 0xFFFF_FFFF);
        write(MODEM_CLOCKS_1, 0x7_FFFF);
        write(MODEM_CLOCKS_POWER, 0xFFFF_FFFF);
    }

    /// The highest index of the calibrated gain table.
    pub fn max_gain(&self) -> u32 {
        (read(GAIN) >> 8) & 0x7F
    }

    /// Receives around `mhz` from now on, through the widest filter (some 54 MHz in all).
    pub fn tune(&mut self, mhz: u32) {
        set_filter(self.filter);
        // SAFETY: the PHY is on; the transmitter is switched off, the receiver on
        unsafe {
            // a Wi-Fi channel sets the analog path up, the PLL alone then goes anywhere
            chip_v7_set_chan(2412, 0);
            phy_set_freq(mhz, 0);
            ram_stop_tx_tone(1);
            pbus_workmode();
            rom_pbus_xpd_tx_off();
            ram_pbus_xpd_rx_on(1);
            set_rxclk_en(1);
        }
        set_filter(self.filter.map(|v| v & !FILTER_CODE));
        self.set_gain(self.gain);
        self.delay.delay_micros(3000);
    }

    pub fn set_gain(&mut self, gain: Gain) {
        self.gain = gain;
        match gain {
            Gain::Automatic => write(GAIN, read(GAIN) & !GAIN_FORCED),
            Gain::Index(index) => {
                let index = index.min(self.max_gain());
                // the analog gain follows a change of the index only
                let held = (read(GAIN) & 0x00FF_FFFF) | GAIN_FORCED;
                write(GAIN, held | (index ^ 1) << 24);
                self.delay.delay_micros(2);
                write(GAIN, held | index << 24);
                self.delay.delay_micros(2);
            }
        }
    }

    /// Records `samples` at 80 MS/s, interrupts held off meanwhile (0.2 ms at most). A word
    /// holds I in bits 0 to 9 and Q in bits 10 to 19, signed, and the gain's index in bits 20 to 27.
    pub fn capture(&mut self, samples: usize) -> Result<&[u32], Timeout> {
        let samples = samples.min(MAX_SAMPLES);
        let done = critical_section::with(|_| self.dump(samples as u32));
        if !done {
            return Err(Timeout);
        }
        // SAFETY: nothing else uses this memory, the engine has stopped and the bank is the CPU's
        // again; the borrow of `self` ends before the next capture
        Ok(unsafe { core::slice::from_raw_parts(MEMORY, samples) })
    }

    fn dump(&mut self, samples: u32) -> bool {
        let owner = read(SRAM_USAGE);
        self.clocks();
        write(DUMP_CONTROL, 0);
        // the receiver's I and Q, and its state
        write(
            DUMP_LANES,
            (read(DUMP_LANES) & !0x01FF_FFFF) | 1 << 6 | 2 << 12 | 3 << 18,
        );
        write(DUMP_SOURCE, (read(DUMP_SOURCE) & !(15 << 15)) | 15 << 15);
        write(DUMP_MODE, read(DUMP_MODE) & !1);
        // the third bank to the engine
        write(SRAM_USAGE, (owner & !0xF00) | 0x400);
        fence();
        read(SRAM_USAGE);

        write(DUMP_CONTROL, samples | DUMP_DONE);
        write(DUMP_CONTROL, samples | DUMP_ENABLE);
        write(DUMP_CONTROL, samples | DUMP_ENABLE | DUMP_TRIGGER);
        write(DUMP_CONTROL, samples | DUMP_ENABLE);
        let start = Instant::now();
        let mut done = false;
        while !done && start.elapsed() < Duration::from_millis(2) {
            done = read(DUMP_CONTROL) & DUMP_DONE != 0;
        }

        write(DUMP_CONTROL, 0);
        write(SRAM_USAGE, owner);
        fence();
        read(SRAM_USAGE);
        done
    }
}
