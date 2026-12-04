//! The QMI8658, a 6-axis IMU on I2C1 at 0x6B: its identity, its control registers (address
//! auto-increment, endianness, the accelerometer's and the gyroscope's ranges, which of them run)
//! and its samples: temperature, acceleration and rotation, from what the board does.

use std::sync::{Arc, Mutex};

use rp2040_rax::devices::i2c::I2cDevice;

pub const ADDRESS: u8 = 0x6B;

const WHO_AM_I: u8 = 0x00;
const REVISION: u8 = 0x01;
const CTRL1: u8 = 0x02;
const CTRL2: u8 = 0x03;
const CTRL3: u8 = 0x04;
const CTRL7: u8 = 0x08;
const TEMP_L: u8 = 0x33;
/// After the gyroscope's Z.
const SAMPLE_END: u8 = 0x41;

/// CTRL1 bits.
const ADDR_AI: u8 = 1 << 6;
const BE: u8 = 1 << 5;
/// CTRL7 bits.
const A_EN: u8 = 1 << 0;
const G_EN: u8 = 1 << 1;

pub struct Qmi8658 {
    regs: [u8; 0x80],
    pointer: u8,
    /// The next byte written is a register address.
    addressing: bool,
    /// The acceleration it measures (with gravity's reaction), g, in the chip's axes.
    pub accel: [f64; 3],
    /// Its rotation, degrees per second, in the chip's axes.
    pub gyro: [f64; 3],
    /// °C.
    pub temperature: f64,
}

impl Default for Qmi8658 {
    fn default() -> Self {
        let mut regs = [0u8; 0x80];
        regs[usize::from(WHO_AM_I)] = 0x05;
        regs[usize::from(REVISION)] = 0x7C;
        regs[usize::from(CTRL1)] = ADDR_AI | BE;
        Self {
            regs,
            pointer: 0,
            addressing: false,
            accel: [0.0, 0.0, 1.0],
            gyro: [0.0; 3],
            temperature: 28.0,
        }
    }
}

impl Qmi8658 {
    /// LSB a g, from CTRL2's range.
    fn accel_scale(&self) -> f64 {
        16384.0 / f64::from(1u16 << ((self.regs[usize::from(CTRL2)] >> 4) & 3))
    }

    /// LSB a degree per second, from CTRL3's range: ±32 °/s for 0 to ±4096 °/s for 7.
    fn gyro_scale(&self) -> f64 {
        1024.0 / f64::from(1u16 << ((self.regs[usize::from(CTRL3)] >> 4) & 7))
    }

    /// The 14 bytes from TEMP_L: temperature, acceleration X Y Z, rotation X Y Z.
    fn sample(&self) -> [u8; 14] {
        let ctrl1 = self.regs[usize::from(CTRL1)];
        let ctrl7 = self.regs[usize::from(CTRL7)];
        let word = |value: f64| -> [u8; 2] {
            let v = value.round().clamp(-32768.0, 32767.0) as i16;
            if ctrl1 & BE != 0 {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            }
        };
        let mut out = [0u8; 14];
        // the temperature is little-endian whatever BE says: its high byte is whole degrees
        let t = (self.temperature * 256.0).round() as i16;
        out[..2].copy_from_slice(&t.to_le_bytes());
        for i in 0..3 {
            if ctrl7 & A_EN != 0 {
                out[2 + 2 * i..4 + 2 * i]
                    .copy_from_slice(&word(self.accel[i] * self.accel_scale()));
            }
            if ctrl7 & G_EN != 0 {
                out[8 + 2 * i..10 + 2 * i].copy_from_slice(&word(self.gyro[i] * self.gyro_scale()));
            }
        }
        out
    }

    fn read_register(&self, address: u8) -> u8 {
        if (TEMP_L..SAMPLE_END).contains(&address) {
            self.sample()[usize::from(address - TEMP_L)]
        } else {
            self.regs[usize::from(address & 0x7F)]
        }
    }

    fn advance(&mut self) {
        if self.regs[usize::from(CTRL1)] & ADDR_AI != 0 {
            self.pointer = self.pointer.wrapping_add(1) & 0x7F;
        }
    }
}

/// The IMU, shared between the bus and the board.
#[derive(Clone, Default)]
pub struct SharedImu(pub Arc<Mutex<Qmi8658>>);

impl I2cDevice for SharedImu {
    fn start(&mut self, read: bool) -> bool {
        if !read {
            self.0.lock().unwrap().addressing = true;
        }
        true
    }

    fn write(&mut self, byte: u8) -> bool {
        let mut imu = self.0.lock().unwrap();
        if imu.addressing {
            imu.addressing = false;
            imu.pointer = byte & 0x7F;
        } else {
            let address = imu.pointer;
            // the identity and the samples are read-only
            if !matches!(address, WHO_AM_I | REVISION) && !(TEMP_L..SAMPLE_END).contains(&address) {
                imu.regs[usize::from(address)] = byte;
            }
            imu.advance();
        }
        true
    }

    fn read(&mut self, _ack: bool) -> u8 {
        let mut imu = self.0.lock().unwrap();
        let value = imu.read_register(imu.pointer);
        imu.advance();
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_firmware_s_setup_gives_little_endian_samples_at_its_ranges() {
        let mut bus = SharedImu::default();
        for (register, value) in [(CTRL1, 0x40), (CTRL2, 0x06), (CTRL3, 0x46), (CTRL7, 0x03)] {
            bus.start(false);
            bus.write(register);
            bus.write(value);
        }
        {
            let mut imu = bus.0.lock().unwrap();
            imu.accel = [0.5, -0.25, 1.0];
            imu.gyro = [100.0, 0.0, -10.0];
        }
        bus.start(false);
        bus.write(TEMP_L);
        bus.start(true);
        let bytes: Vec<u8> = (0..14).map(|_| bus.read(true)).collect();
        let word = |i: usize| i16::from_le_bytes([bytes[i], bytes[i + 1]]);
        assert_eq!(bytes[1], 28);
        assert_eq!((word(2), word(4), word(6)), (8192, -4096, 16384));
        assert_eq!((word(8), word(10), word(12)), (6400, 0, -640));
        bus.start(false);
        bus.write(WHO_AM_I);
        bus.start(true);
        assert_eq!(bus.read(false), 0x05);
    }
}
