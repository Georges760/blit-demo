//! The board's QMI8658, a 6-axis IMU (accelerometer and gyroscope) on I2C1 (SDA GPIO6, SCL GPIO7),
//! at 0x6B or 0x6A (its SA0 pin's level).

use embassy_rp::i2c::{Async, I2c};
use embassy_rp::peripherals::I2C1;

const ADDRESSES: [u8; 2] = [0x6B, 0x6A];
const WHO_AM_I: u8 = 0x00;
/// What `WHO_AM_I` reads.
const IDENTITY: u8 = 0x05;
const CTRL1: u8 = 0x02;
const CTRL2: u8 = 0x03;
const CTRL3: u8 = 0x04;
const CTRL7: u8 = 0x08;
/// The temperature, then the accelerometer's X, Y, Z, then the gyroscope's: 14 bytes.
const TEMP_L: u8 = 0x33;

/// ±2 g: 16384 a g.
const ACCEL_PER_G: f32 = 16384.0;
/// ±512 °/s: 64 a degree per second.
const GYRO_PER_DPS: f32 = 64.0;

/// One reading.
#[derive(Clone, Copy, Default)]
pub struct Sample {
    /// g.
    pub accel: [f32; 3],
    /// Degrees per second.
    pub gyro: [f32; 3],
    /// °C.
    pub temperature: f32,
}

pub struct Imu {
    i2c: I2c<'static, I2C1, Async>,
    address: u8,
}

impl Imu {
    /// Finds the IMU and starts it: both sensors at 125 Hz, the accelerometer at ±2 g, the
    /// gyroscope at ±512 °/s.
    pub async fn new(mut i2c: I2c<'static, I2C1, Async>) -> Option<Self> {
        let mut found = None;
        for address in ADDRESSES {
            let mut id = [0u8];
            if i2c
                .write_read_async(address, [WHO_AM_I], &mut id)
                .await
                .is_ok()
                && id[0] == IDENTITY
            {
                found = Some(address);
                break;
            }
        }
        let mut imu = Self {
            i2c,
            address: found?,
        };
        // register addresses advance on each byte read; data little-endian
        imu.write(CTRL1, 0x40).await?;
        // ±2 g, 125 Hz
        imu.write(CTRL2, 0x06).await?;
        // ±512 °/s, 125 Hz
        imu.write(CTRL3, 0x46).await?;
        // accelerometer and gyroscope on
        imu.write(CTRL7, 0x03).await?;
        Some(imu)
    }

    pub fn address(&self) -> u8 {
        self.address
    }

    async fn write(&mut self, register: u8, value: u8) -> Option<()> {
        self.i2c
            .write_async(self.address, [register, value])
            .await
            .ok()
    }

    pub async fn read(&mut self) -> Option<Sample> {
        let mut bytes = [0u8; 14];
        self.i2c
            .write_read_async(self.address, [TEMP_L], &mut bytes)
            .await
            .ok()?;
        let word = |i: usize| i16::from_le_bytes([bytes[i], bytes[i + 1]]);
        let axis = |first: usize, scale: f32| {
            [
                f32::from(word(first)) / scale,
                f32::from(word(first + 2)) / scale,
                f32::from(word(first + 4)) / scale,
            ]
        };
        Some(Sample {
            temperature: f32::from(bytes[1] as i8) + f32::from(bytes[0]) / 256.0,
            accel: axis(2, ACCEL_PER_G),
            gyro: axis(8, GYRO_PER_DPS),
        })
    }
}
