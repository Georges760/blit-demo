//! BLIT on the Waveshare ESP32-C6-LCD-1.47: its immediate-mode UI drawn by the CPU renderer into a
//! frame buffer, the changed rectangles sent to the 1.47" ST7789 over SPI with DMA. Four pages,
//! the BOOT button (GPIO9) or a timer going from one to the next; the RGB LED (a WS2812 on GPIO8)
//! shows the colour of the Colour page.

#![no_std]
#![no_main]

extern crate alloc;

mod display;
mod gui;
mod screen;
mod text;

use core::sync::atomic::{AtomicU32, Ordering};

use defmt::info;
use embassy_executor::Spawner;
use embassy_time::{Duration, Instant, Timer};
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull};
use esp_hal::rmt::Rmt;
use esp_hal::spi::Mode;
use esp_hal::spi::master::{Config as SpiConfig, Spi};
use esp_hal::time::Rate;
use esp_hal::timer::timg::TimerGroup;
use esp_hal_smartled::{RmtSmartLeds, WS2812_TIMING, buffer_size, color_order};
use esp_println as _;
use smart_leds_trait::{RGB8, SmartLedsWriteAsync};

use crate::display::Display;
use crate::gui::{HISTORY, PAGES, View};
use crate::screen::{FrameStats, Screen};

esp_bootloader_esp_idf::esp_app_desc!();

/// The display's SPI clock.
const SPI_MHZ: u32 = 80;
/// The shortest frame: 30 frames a second at most.
const FRAME: Duration = Duration::from_micros(33_333);
/// How long a page shows before the next.
const PAGE_TIME: Duration = Duration::from_secs(8);
/// The LED's brightness, of 255: a WS2812 at full power dazzles.
const LED_LEVEL: u16 = 24;
/// The hue's turn, degrees a second.
const HUE_SPEED: f32 = 45.0;

/// BOOT presses since boot.
static PRESSES: AtomicU32 = AtomicU32::new(0);

#[embassy_executor::task]
async fn boot_button(mut button: Input<'static>) {
    loop {
        button.wait_for_falling_edge().await;
        PRESSES.fetch_add(1, Ordering::Relaxed);
        // past the bounces of the press and of the release
        Timer::after_millis(30).await;
        button.wait_for_high().await;
        Timer::after_millis(30).await;
    }
}

#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 64 * 1024);
    esp_alloc::heap_allocator!(size: 160 * 1024);
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0, peripherals.FROM_CPU_INTR0);
    info!(
        "blit-demo: {}x{} ST7789, SPI at {} MHz",
        display::WIDTH,
        display::HEIGHT,
        SPI_MHZ
    );

    // the TF card shares the display's bus: kept deselected
    let _card = Output::new(peripherals.GPIO4, Level::High, OutputConfig::default());
    // off until the panel holds a frame
    let mut backlight = Output::new(peripherals.GPIO22, Level::Low, OutputConfig::default());
    let dc = Output::new(peripherals.GPIO15, Level::Low, OutputConfig::default());
    let reset = Output::new(peripherals.GPIO21, Level::High, OutputConfig::default());
    // copy buffers for data the DMA cannot read in place (the frame buffer it reads in place)
    let rx = esp_hal::dma_rx_buffer!(256).expect("DMA RX buffer");
    let tx = esp_hal::dma_tx_buffer!(256).expect("DMA TX buffer");
    let spi = Spi::new(
        peripherals.SPI2,
        SpiConfig::default()
            .with_frequency(Rate::from_mhz(SPI_MHZ))
            .with_mode(Mode::_0),
    )
    .expect("SPI2")
    .with_sck(peripherals.GPIO7)
    .with_mosi(peripherals.GPIO6)
    .with_cs(peripherals.GPIO14)
    .with_dma(peripherals.DMA_CH0)
    .with_buffers(rx, tx)
    .into_async();
    let display = Display::new(spi, dc, reset).await;
    let mut screen = Screen::new(display);

    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80))
        .expect("RMT")
        .into_async();
    let mut led: RmtSmartLeds<'_, { buffer_size::<RGB8>(1) }, _, RGB8, color_order::Grb> =
        RmtSmartLeds::new(
            WS2812_TIMING,
            rmt.channel0,
            peripherals.GPIO8,
            Rate::from_mhz(80),
        )
        .expect("RGB LED");

    let button = Input::new(
        peripherals.GPIO9,
        InputConfig::default().with_pull(Pull::Up),
    );
    spawner.spawn(boot_button(button).expect("BOOT button task"));

    let boot = Instant::now();
    let mut page = 0;
    let mut presses = 0;
    let mut shown_since = boot;
    let mut stats = FrameStats::default();
    let mut history = [0u32; HISTORY];
    let mut fps = 0.0f32;
    let mut previous = boot;
    let mut lit = false;
    let mut frames = 0u32;
    loop {
        let start = Instant::now();
        let period = (start - previous).as_micros();
        previous = start;
        if period > 0 {
            let rate = 1_000_000.0 / period as f32;
            fps = if fps == 0.0 {
                rate
            } else {
                fps * 0.9 + rate * 0.1
            };
        }
        let pressed = PRESSES.load(Ordering::Relaxed);
        if pressed != presses {
            page = (page + (pressed - presses) as usize) % PAGES.len();
            presses = pressed;
            shown_since = start;
        } else if start - shown_since >= PAGE_TIME {
            page = (page + 1) % PAGES.len();
            shown_since = start;
        }
        let time = (start - boot).as_micros() as f32 / 1e6;
        let hue = libm::fmodf(time * HUE_SPEED, 360.0);
        let used = esp_alloc::HEAP.used();
        let view = View {
            page,
            time,
            uptime: (start - boot).as_secs(),
            heap: (used, used + esp_alloc::HEAP.free()),
            hue,
            stats,
            fps,
            history: &history,
            presses,
        };
        stats = screen.draw(|ui: screen::Ui<'_>| gui::page(ui, &view)).await;
        if !lit {
            backlight.set_high();
            lit = true;
            info!(
                "first frame: {} us rendering, {} us sending, heap {} bytes used",
                stats.render_us,
                stats.send_us,
                esp_alloc::HEAP.used()
            );
        }
        history.copy_within(1.., 0);
        history[HISTORY - 1] = stats.render_us + stats.send_us;
        frames += 1;
        if frames % 64 == 0 {
            info!(
                "{}: {} fps, {} us rendering, {} us sending {} pixels, heap {} bytes used",
                PAGES[page],
                fps as u32,
                stats.render_us,
                stats.send_us,
                stats.pixels,
                esp_alloc::HEAP.used()
            );
        }

        let [r, g, b] = gui::hue_rgb(hue);
        let dim = |v: u8| (u16::from(v) * LED_LEVEL / 255) as u8;
        if led
            .write([RGB8::new(dim(r), dim(g), dim(b))])
            .await
            .is_err()
        {
            defmt::warn!("RGB LED: write failed");
        }
        Timer::at(start + FRAME).await;
    }
}
