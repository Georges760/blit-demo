//! The RP2040-LCD-1.28 around its RP2040: the round GC9A01 on SPI1 (its reset on GPIO12, its
//! backlight on GPIO25), the QMI8658 on I2C1 on the board's back, the battery on GPIO29 through
//! a divider by 2 (4.2 V, the charger's output without one), the BOOT button on the flash's chip
//! select, and the USB port, whose serial port carries the firmware's log.

use std::sync::{Arc, Mutex};

use rp2040_rax::{Config, Event, Rp2040};

use crate::imu::{self, SharedImu};
use crate::motion::{Motion, Vec3};
use crate::panel::{self, Gc9a01, PanelBus};

pub const PIN_BACKLIGHT: u32 = 25;
const PANEL_SPI: usize = 1;
const IMU_I2C: usize = 1;
/// GPIO29.
const BATTERY_ADC: usize = 3;
const BATTERY_VOLTS: f64 = 4.2;
const PS_PER_S: f64 = 1e12;

pub struct Board {
    pub chip: Rp2040,
    pub panel: Arc<Mutex<Gc9a01>>,
    pub imu: SharedImu,
    pub motion: Motion,
    pub backlight: bool,
    /// Its rotation in the last step, degrees per second, in its own axes.
    pub rate: Vec3,
    /// The log's lines since the last take, and the line being written.
    log: Vec<String>,
    line: Vec<u8>,
}

/// A vector of the board's axes in the IMU's: the chip sits on the back, its Z out of the back,
/// its X toward the screen's bottom.
fn chip_axes([x, y, z]: Vec3) -> Vec3 {
    [-y, -x, -z]
}

impl Board {
    /// The board with `elf` in its flash, `rom` the RP2040's boot ROM.
    pub fn new(rom: Vec<u8>, elf: &[u8]) -> Result<Self, String> {
        let chip = Rp2040::new(Config::new(rom), elf)?;
        let panel = Arc::new(Mutex::new(Gc9a01::default()));
        let imu = SharedImu::default();
        {
            let mut p = chip.periph();
            p.spi[PANEL_SPI].device = Some(Box::new(PanelBus(panel.clone())));
            p.i2c[IMU_I2C]
                .bus
                .insert(imu::ADDRESS, Box::new(imu.clone()));
            p.adc.set_voltage(BATTERY_ADC, BATTERY_VOLTS / 2.0);
            p.io.watch(1 << panel::PIN_RESET);
        }
        Ok(Self {
            chip,
            panel,
            imu,
            motion: Motion::default(),
            backlight: false,
            rate: [0.0; 3],
            log: Vec::new(),
            line: Vec::new(),
        })
    }

    /// Runs the board for `duration` ps, the IMU measuring its motion meanwhile.
    pub fn run_for(&mut self, duration: u64) -> Option<Event> {
        self.rate = self
            .motion
            .step(duration as f64 / PS_PER_S)
            .map(f64::to_degrees);
        {
            let mut imu = self.imu.0.lock().unwrap();
            imu.accel = chip_axes(self.motion.up());
            imu.gyro = chip_axes(self.rate);
        }
        let event = self.chip.run_for(duration);
        let mut p = self.chip.periph();
        for (_, levels) in p.io.take_events() {
            if levels & (1 << panel::PIN_RESET) == 0 {
                self.panel.lock().unwrap().reset();
            }
        }
        self.backlight = p.io.pin_levels(&p.sio) & (1 << PIN_BACKLIGHT) != 0;
        if p.usb.host.configured() {
            for byte in p.usb.host.take_received(0) {
                match byte {
                    b'\n' => {
                        let line = String::from_utf8_lossy(&self.line).trim_end().to_string();
                        self.log.push(line);
                        self.line.clear();
                    }
                    _ => self.line.push(byte),
                }
            }
        }
        for note in p.usb.take_notes() {
            self.log.push(format!("emu: {note}"));
        }
        event
    }

    /// The BOOT button, held or not.
    pub fn set_boot(&mut self, held: bool) {
        self.chip.periph().io.bootsel = held;
    }

    /// The log's lines since the last call.
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }
}
