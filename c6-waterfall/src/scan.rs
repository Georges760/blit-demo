//! The band swept: captures at two tunings, their spectra put together into a row of levels, one
//! a column of the screen.

use esp_hal::time::{Duration, Instant};
use sdr_core::fft::{Complex32, power_to_db_q4};
use sdr_core::{DspAccel, ScalarDsp};

use crate::radio::{Gain, Radio};
use crate::waterfall::{COLUMNS, PER_DB};

/// The band shown.
pub const BASE_KHZ: i32 = 2_400_000;
pub const SPAN_KHZ: i32 = 83_000;

/// The two tunings that cover it, each what it stands for on either side.
const TUNINGS: [i32; 2] = [2421, 2462];
const HALF_SPAN_KHZ: i32 = 21_000;
/// Captures at a tuning before the next.
const CAPTURES: usize = 4;
/// Transforms a capture, their powers averaged.
const TRANSFORMS: usize = 8;
const FFT_SIZE: usize = 256;
const SAMPLE_RATE_KHZ: i32 = 80_000;
/// The noise floor follows the quietest quarter of the columns, by this part of the way a row.
const FLOOR_SLOWNESS: i32 = 8;

/// What a sweep heard.
#[derive(Clone, Copy, Default)]
pub struct Stats {
    /// Captures made, and those the radio did not finish.
    pub captures: u32,
    pub failed: u32,
    /// The receiver's gain, lowest and highest index.
    pub gain: (u32, u32),
    /// The noise floor, sixteenths of a decibel.
    pub floor: i32,
}

pub struct Scanner {
    radio: Radio,
    fft: &'static mut [Complex32; FFT_SIZE],
    floor: Option<i32>,
}

impl Scanner {
    pub fn new(fft: &'static mut [Complex32; FFT_SIZE]) -> Self {
        Self {
            radio: Radio::new(Gain::Automatic),
            fft,
            floor: None,
        }
    }

    /// Sweeps the band for `listen` at least: each column's strongest capture, above the noise
    /// floor.
    pub fn sweep(&mut self, listen: Duration) -> ([u8; COLUMNS], Stats) {
        let mut stats = Stats {
            gain: (u32::MAX, 0),
            ..Stats::default()
        };
        let mut strongest = [i16::MIN; COLUMNS];
        let start = Instant::now();
        while start.elapsed() < listen {
            for mhz in TUNINGS {
                self.radio.tune(mhz as u32);
                for _ in 0..CAPTURES {
                    let Ok(words) = self.radio.capture(TRANSFORMS * FFT_SIZE) else {
                        stats.failed += 1;
                        continue;
                    };
                    stats.captures += 1;
                    let gain = (words[0] >> 20) & 0xFF;
                    stats.gain = (stats.gain.0.min(gain), stats.gain.1.max(gain));
                    let mut bins = [0u64; FFT_SIZE];
                    for block in words.as_chunks::<FFT_SIZE>().0 {
                        ScalarDsp.fft256_power_iq10_block(block, self.fft, &mut bins);
                    }
                    // the converters' own offset sits on the first bin
                    bins[0] = u64::midpoint(bins[1], bins[FFT_SIZE - 1]);
                    keep_strongest(&mut strongest, mhz * 1000, &bins);
                }
            }
        }
        let mut sorted = strongest;
        let (_, &mut quiet, _) = sorted.select_nth_unstable(COLUMNS / 4);
        let quiet = i32::from(quiet);
        let floor = self.floor.unwrap_or(quiet);
        let floor = floor + (quiet - floor) / FLOOR_SLOWNESS;
        self.floor = Some(floor);
        stats.floor = floor;
        let row = strongest.map(|power| {
            let above = i32::from(power) - floor;
            (above * PER_DB as i32 / 16).clamp(0, 255) as u8
        });
        (row, stats)
    }
}

/// Raises the columns `bins` reach, the powers of a capture around `centre` (kHz).
fn keep_strongest(strongest: &mut [i16; COLUMNS], centre: i32, bins: &[u64; FFT_SIZE]) {
    for (column, strongest) in strongest.iter_mut().enumerate() {
        let offset = column_khz(column) - centre;
        if offset.abs() > HALF_SPAN_KHZ {
            continue;
        }
        let half = SAMPLE_RATE_KHZ / 2;
        let bin = (offset * FFT_SIZE as i32 + half).div_euclid(SAMPLE_RATE_KHZ);
        let power = bins[bin.rem_euclid(FFT_SIZE as i32) as usize] / TRANSFORMS as u64;
        *strongest = power_to_db_q4(power, 0).max(*strongest);
    }
}

/// The frequency in the middle of a column.
fn column_khz(column: usize) -> i32 {
    BASE_KHZ + (2 * column as i32 + 1) * SPAN_KHZ / (2 * COLUMNS as i32)
}

/// The column of a frequency.
pub const fn column_of(khz: i32) -> i32 {
    (khz - BASE_KHZ) * COLUMNS as i32 / SPAN_KHZ
}
