//! The Wi-Fi channels 1 to 13 and how busy each is.

use crate::scan::column_of;
use crate::waterfall::{COLUMNS, PER_DB};

pub const CHANNELS: usize = 13;

/// A channel's half width, kHz.
const HALF_WIDTH_KHZ: i32 = 8_000;
/// The averages follow a row by this part of the way.
const SLOWNESS: i32 = 32;
/// The average above the noise floor that makes a channel busy, decibels.
const BUSY_DB: i32 = 6;

const fn centre_khz(channel: usize) -> i32 {
    2_407_000 + 5_000 * channel as i32
}

/// The column of a channel's centre.
pub fn column(channel: usize) -> i32 {
    column_of(centre_khz(channel))
}

/// Each channel's level over the last few seconds.
#[derive(Default)]
pub struct Activity {
    /// Averages, in 256ths of a level.
    levels: [i32; CHANNELS],
}

impl Activity {
    pub fn push(&mut self, row: &[u8; COLUMNS]) {
        for (i, average) in self.levels.iter_mut().enumerate() {
            let centre = centre_khz(i + 1);
            let first = column_of(centre - HALF_WIDTH_KHZ) as usize;
            let last = column_of(centre + HALF_WIDTH_KHZ) as usize;
            let columns = &row[first..=last.min(COLUMNS - 1)];
            let sum: i32 = columns.iter().map(|&level| i32::from(level)).sum();
            *average += (sum * 256 / columns.len() as i32 - *average) / SLOWNESS;
        }
    }

    /// The busiest channel, if any is.
    pub fn busiest(&self) -> Option<usize> {
        let (i, &level) = self.levels.iter().enumerate().max_by_key(|(_, l)| **l)?;
        (level > BUSY_DB * PER_DB as i32 * 256).then_some(i + 1)
    }
}
