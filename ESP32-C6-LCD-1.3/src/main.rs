//! BLIT on the Waveshare ESP32-C6-LCD-1.3: its immediate-mode UI drawn by the CPU renderer into a
//! frame buffer, the changed rectangles sent to the 1.3" ST7789V2 over SPI with DMA. Four pages,
//! the BOOT button (GPIO9) or a timer going from one to the next; the RGB LED (a WS2812 on GPIO8)
//! shows the colour of the Colour page.

#![no_std]
#![no_main]

extern crate alloc;

mod gui;

use core::sync::atomic::{AtomicU32, Ordering};

use defmt::info;
use defmt_rtt as _;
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
use smart_leds_trait::{RGB8, SmartLedsWriteAsync};

use crate::gui::{HISTORY, PAGES, View};
use blit_demo_common::lcd_1_3::{self as display, Display, HEIGHT, WIDTH};
use blit_demo_common::screen::{FrameStats, Rgb565, Screen, Ui};
use static_cell::ConstStaticCell;

esp_bootloader_esp_idf::esp_app_desc!();

/// The display's SPI clock.
const SPI_MHZ: u32 = 80;
/// The frame rate is counted over windows this long.
const FPS_WINDOW: Duration = Duration::from_millis(500);
/// How often the frame-time chart takes a sample.
const SAMPLE: Duration = Duration::from_millis(100);
/// How often the frame rate and costs are logged.
const LOG_PERIOD: Duration = Duration::from_secs(2);
/// How long a page shows before the next.
const PAGE_TIME: Duration = Duration::from_secs(8);
/// The LED's brightness, of 255: a WS2812 at full power dazzles.
const LED_LEVEL: u16 = 24;
/// The hue's turn, degrees a second.
const HUE_SPEED: f32 = 45.0;

/// BOOT presses since boot.
static PRESSES: AtomicU32 = AtomicU32::new(0);

/// The frame buffer, in internal RAM where the SPI's DMA reads it.
static FRAME_BUFFER: ConstStaticCell<[Rgb565; WIDTH * HEIGHT]> =
    ConstStaticCell::new([Rgb565::BLACK; WIDTH * HEIGHT]);
/// Rows of a rectangle narrower than the screen, gathered to go out in one transfer.
static STAGING: ConstStaticCell<[u8; 8 * 1024]> = ConstStaticCell::new([0; 8 * 1024]);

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
        "blit-demo: {}x{} ST7789V2, SPI at {} MHz",
        WIDTH, HEIGHT, SPI_MHZ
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
    let display = Display::new(spi, dc, reset, |e| defmt::warn!("display: SPI {}", e)).await;
    let mut screen = Screen::new(
        display,
        FRAME_BUFFER.take(),
        WIDTH,
        HEIGHT,
        STAGING.take(),
        16 * 1024,
    );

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
    let mut window_start = boot;
    let mut window_frames = 0u32;
    let mut sampled = boot;
    let mut logged = boot;
    let mut lit = false;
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
        };
        stats = screen.draw(|ui: Ui<'_>| gui::page(ui, &view)).await;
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
        if start - sampled >= SAMPLE {
            sampled = start;
            history.copy_within(1.., 0);
            history[HISTORY - 1] = stats.render_us + stats.send_us;
        }
        if start - logged >= LOG_PERIOD {
            logged = start;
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

        let [r, g, b] = blit_demo_common::ui::hue_rgb(hue);
        let dim = |v: u8| (u16::from(v) * LED_LEVEL / 255) as u8;
        if led
            .write([RGB8::new(dim(r), dim(g), dim(b))])
            .await
            .is_err()
        {
            defmt::warn!("RGB LED: write failed");
        }
        // frames as fast as they come, the other tasks run between them
        embassy_futures::yield_now().await;
    }
}
