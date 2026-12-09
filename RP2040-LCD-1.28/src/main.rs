//! BLIT on the Waveshare RP2040-LCD-1.28: its immediate-mode UI drawn by the CPU renderer into a
//! frame buffer, the changed rectangles sent to the round 1.28" GC9A01 over SPI with DMA. Five
//! pages, the BOOT button or a timer going from one to the next; the level, the compass and the
//! sensors' page read the QMI8658 accelerometer and gyroscope.
//!
//! The log goes out on a USB serial port; sending `B` to it restarts the RP2040 in its USB boot
//! loader, ready for the next firmware.

#![no_std]
#![no_main]

extern crate alloc;

mod display;
mod gui;
mod imu;
mod panic;

use core::cell::Cell;

use blit_demo_common::screen::{FrameStats, Rgb565, Screen, Ui};
use embassy_executor::Spawner;
use embassy_rp::adc::{self, Adc};
use embassy_rp::gpio::{Level, Output, Pull};
use embassy_rp::i2c::{self, I2c};
use embassy_rp::peripherals::{BOOTSEL, DMA_CH0, I2C1, USB};
use embassy_rp::spi::{self, Spi};
use embassy_rp::{Peri, bind_interrupts, bootsel, dma, usb};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Duration, Instant, Ticker, Timer};
use embassy_usb_logger::ReceiverHandler;
use embedded_alloc::LlffHeap as Heap;
use log::{info, warn};
use portable_atomic::{AtomicU32, Ordering};
use static_cell::ConstStaticCell;

use crate::display::{Display, HEIGHT, WIDTH};
use crate::gui::{HISTORY, Motion, PAGES, View};
use crate::imu::Imu;

bind_interrupts!(struct Irqs {
    USBCTRL_IRQ => usb::InterruptHandler<USB>;
    I2C1_IRQ => i2c::InterruptHandler<I2C1>;
    DMA_IRQ_0 => dma::InterruptHandler<DMA_CH0>;
});

/// The display's SPI clock: the most the RP2040 gives, half its peripheral clock.
const SPI_HZ: u32 = 62_500_000;
/// The frame rate is counted over windows this long.
const FPS_WINDOW: Duration = Duration::from_millis(500);
/// How often the frame-time chart takes a sample.
const SAMPLE: Duration = Duration::from_millis(100);
/// How often the frame rate and costs are logged.
const LOG_PERIOD: Duration = Duration::from_secs(2);
/// How long a page shows before the next, until the BOOT button is first pressed.
const PAGE_TIME: Duration = Duration::from_secs(8);
/// How long BOOT held restarts the RP2040 in its USB boot loader.
const BOOT_HOLD: Duration = Duration::from_secs(2);
/// The IMU's reading period.
const IMU_PERIOD: Duration = Duration::from_millis(10);
/// Readings averaged at start for the gyroscope's offset, the board still.
const GYRO_CALIBRATION: u32 = 100;

const HEAP_SIZE: usize = 104 * 1024;

#[global_allocator]
static HEAP: Heap = Heap::empty();

// BLIT's frame stores number their epochs from this counter, the Cortex-M0+ having no atomic
// read-modify-write: portable-atomic's goes through the critical section.
blit::frame_epoch!(unsafe || {
    static NEXT_EPOCH: AtomicU32 = AtomicU32::new(1);
    NEXT_EPOCH.fetch_add(1, Ordering::Relaxed)
});

/// The frame buffer.
static FRAME_BUFFER: ConstStaticCell<[Rgb565; WIDTH * HEIGHT]> =
    ConstStaticCell::new([Rgb565::BLACK; WIDTH * HEIGHT]);
/// Rows of a rectangle narrower than the screen, gathered to go out in one transfer.
static STAGING: ConstStaticCell<[u8; 4 * 1024]> = ConstStaticCell::new([0; 4 * 1024]);

/// BOOT presses since boot.
static PRESSES: AtomicU32 = AtomicU32::new(0);

/// What the IMU task measured last.
static MOTION: Mutex<CriticalSectionRawMutex, Cell<Motion>> = Mutex::new(Cell::new(Motion::NONE));

/// Restarts the RP2040 in its USB boot loader when `B` comes in on the log's serial port.
struct BootHandler;

impl ReceiverHandler for BootHandler {
    async fn handle_data(&self, data: &[u8]) {
        if data.contains(&b'B') {
            embassy_rp::rom_data::reset_to_usb_boot(0, 0);
        }
    }

    fn new() -> Self {
        Self
    }
}

#[embassy_executor::task]
async fn logger(driver: usb::Driver<'static, USB>) {
    embassy_usb_logger::run!(2048, log::LevelFilter::Info, driver, BootHandler);
}

/// Counts BOOT presses; held, restarts the RP2040 in its USB boot loader.
#[embassy_executor::task]
async fn boot_button(mut button: Peri<'static, BOOTSEL>) {
    let mut since = None;
    loop {
        Timer::after_millis(20).await;
        let pressed = bootsel::is_bootsel_pressed(button.reborrow());
        match (pressed, since) {
            (true, None) => {
                since = Some(Instant::now());
                PRESSES.fetch_add(1, Ordering::Relaxed);
            }
            (true, Some(start)) if Instant::now() - start >= BOOT_HOLD => {
                embassy_rp::rom_data::reset_to_usb_boot(0, 0);
            }
            (false, Some(_)) => since = None,
            _ => {}
        }
    }
}

/// A vector of the IMU in the screen's frame: X right, Y up, Z out of the screen. The IMU sits on
/// the board's back, its Z out of the back, its X toward the screen's bottom.
fn to_screen([x, y, z]: [f32; 3]) -> [f32; 3] {
    [-y, -x, -z]
}

/// Reads the IMU: the acceleration smoothed, the rotation less its offset, the heading from the
/// rotation about Z.
#[embassy_executor::task]
async fn motion(i2c: I2c<'static, I2C1, i2c::Async>) {
    let Some(mut imu) = Imu::new(i2c).await else {
        warn!("IMU: no QMI8658 on I2C1");
        return;
    };
    info!("IMU: QMI8658 at {:#04x}", imu.address());
    let mut ticker = Ticker::every(IMU_PERIOD);
    let mut offset = [0.0f32; 3];
    let mut calibrated = 0;
    // in the screen's frame, at rest face up
    let mut accel = [0.0f32, 0.0, 1.0];
    let mut heading = 0.0f32;
    let dt = IMU_PERIOD.as_micros() as f32 / 1e6;
    loop {
        ticker.next().await;
        let Some(sample) = imu.read().await else {
            continue;
        };
        if calibrated < GYRO_CALIBRATION {
            for (o, g) in offset.iter_mut().zip(sample.gyro) {
                *o += g / GYRO_CALIBRATION as f32;
            }
            calibrated += 1;
            if calibrated == GYRO_CALIBRATION {
                info!(
                    "IMU: gyroscope offset {:.2} {:.2} {:.2} °/s, accel {:.3} {:.3} {:.3} g, {:.1} °C",
                    offset[0],
                    offset[1],
                    offset[2],
                    sample.accel[0],
                    sample.accel[1],
                    sample.accel[2],
                    sample.temperature
                );
            }
            continue;
        }
        let gyro = to_screen([
            sample.gyro[0] - offset[0],
            sample.gyro[1] - offset[1],
            sample.gyro[2] - offset[2],
        ]);
        for (a, s) in accel.iter_mut().zip(to_screen(sample.accel)) {
            *a += (s - *a) * 0.2;
        }
        // turning counterclockwise, seen from the front, is a positive rotation about Z
        heading = libm::fmodf(heading - gyro[2] * dt + 360.0, 360.0);
        MOTION.lock(|motion| {
            motion.set(Motion {
                present: true,
                accel,
                gyro,
                heading,
                temperature: sample.temperature,
            })
        });
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let p = embassy_rp::init(Default::default());
    // SAFETY: once, before any allocation.
    unsafe {
        embedded_alloc::init!(HEAP, HEAP_SIZE);
    }
    let previous_panic = panic::take();
    spawner.spawn(logger(usb::Driver::new(p.USB, Irqs)).expect("logger task"));

    // off until the panel holds a frame
    let mut backlight = Output::new(p.PIN_25, Level::Low);
    let mut config = spi::Config::default();
    config.frequency = SPI_HZ;
    // mode 3: the clock idle high, data taken on its rising edges
    config.phase = spi::Phase::CaptureOnSecondTransition;
    config.polarity = spi::Polarity::IdleHigh;
    let spi = Spi::new_txonly(p.SPI1, p.PIN_10, p.PIN_11, p.DMA_CH0, Irqs, config);
    let display = Display::new(
        spi,
        Output::new(p.PIN_8, Level::Low),
        Output::new(p.PIN_9, Level::High),
        Output::new(p.PIN_12, Level::High),
    )
    .await;
    let mut screen = Screen::new(
        display,
        FRAME_BUFFER.take(),
        WIDTH,
        HEIGHT,
        STAGING.take(),
        8 * 1024,
    );

    let mut config = i2c::Config::default();
    config.frequency = 400_000;
    let i2c = I2c::new_async(p.I2C1, p.PIN_7, p.PIN_6, Irqs, config);
    spawner.spawn(motion(i2c).expect("IMU task"));
    spawner.spawn(boot_button(p.BOOTSEL).expect("BOOT button task"));

    // the battery through a divider by 2
    let mut adc = Adc::new_blocking(p.ADC, adc::Config::default());
    let mut battery_pin = adc::Channel::new_pin(p.PIN_29, Pull::None);
    let mut battery = 0.0f32;
    let mut measured = Instant::now();

    let boot = Instant::now();
    let mut page = 0;
    let mut presses = 0;
    let mut shown_since = boot;
    let mut stats = FrameStats::default();
    let mut history = [0u32; HISTORY];
    let mut fps = 0.0f32;
    let mut window_start = boot;
    let mut window_frames = 0u32;
    let mut sampled = boot;
    let mut logged = boot;
    let mut frames = 0u32;
    loop {
        let start = Instant::now();
        // the frames of the last window over its length
        let window = start - window_start;
        if window >= FPS_WINDOW {
            fps = window_frames as f32 * 1e6 / window.as_micros() as f32;
            window_start = start;
            window_frames = 0;
        }
        window_frames += 1;
        let pressed = PRESSES.load(Ordering::Relaxed);
        if pressed != presses {
            page = (page + (pressed - presses) as usize) % PAGES.len();
            presses = pressed;
        } else if presses == 0 && start - shown_since >= PAGE_TIME {
            page = (page + 1) % PAGES.len();
            shown_since = start;
        }
        // once a second
        if start - measured >= Duration::from_secs(1) || frames == 0 {
            measured = start;
            if let Ok(raw) = adc.blocking_read(&mut battery_pin) {
                battery = f32::from(raw) * 3.3 * 2.0 / 4096.0;
            }
        }
        let motion = MOTION.lock(Cell::get);
        let used = HEAP.used();
        let view = View {
            page,
            uptime: (start - boot).as_secs(),
            heap: (used, used + HEAP.free()),
            battery,
            motion,
            stats,
            fps,
            history: &history,
        };
        stats = screen.draw(|ui: Ui<'_>| gui::page(ui, &view)).await;
        if frames == 0 {
            backlight.set_high();
        }
        if start - sampled >= SAMPLE {
            sampled = start;
            history.copy_within(1.., 0);
            history[HISTORY - 1] = stats.render_us + stats.send_us;
        }
        frames += 1;
        if start - logged >= LOG_PERIOD {
            logged = start;
            if let Some(message) = &previous_panic {
                warn!("before the last reset: {message}");
            }
            info!(
                "{}: {} fps, {} us rendering, {} us sending {} pixels, heap {} bytes used; accel {:+.3} {:+.3} {:+.3} g, heading {:.0}°, battery {:.2} V",
                PAGES[page],
                fps as u32,
                stats.render_us,
                stats.send_us,
                stats.pixels,
                HEAP.used(),
                motion.accel[0],
                motion.accel[1],
                motion.accel[2],
                motion.heading,
                battery
            );
        }
        // frames as fast as they come, the other tasks run between them
        embassy_futures::yield_now().await;
    }
}
