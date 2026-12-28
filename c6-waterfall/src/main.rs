//! The 2.4 GHz band as the ESP32-C6's own radio hears it, on the 1.3" LCD of the
//! ESP32-C6-LCD-1.3: the spectrum and its waterfall, drawn with BLIT. It never transmits.

#![no_std]
#![no_main]

extern crate alloc;

mod channels;
mod gui;
mod radio;
mod scan;
mod waterfall;

use core::cell::RefCell;

use blit_demo_common::lcd_1_3::{Display, HEIGHT, WIDTH};
use blit_demo_common::screen::{Rgb565, Screen, Ui};
use defmt::info;
use defmt_rtt as _;
use embassy_executor::Spawner;
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::gpio::{Level, Output, OutputConfig};
use esp_hal::spi::Mode;
use esp_hal::spi::master::{Config as SpiConfig, Spi};
use esp_hal::time::{Duration, Instant, Rate};
use esp_hal::timer::timg::TimerGroup;
use sdr_core::fft::Complex32;
use static_cell::ConstStaticCell;

use crate::channels::Activity;
use crate::gui::View;
use crate::scan::Scanner;
use crate::waterfall::Waterfall;

esp_bootloader_esp_idf::esp_app_desc!();

/// The display's SPI clock.
const SPI_MHZ: u32 = 80;
/// How long a row listens at least.
const ROW: Duration = Duration::from_millis(60);
/// How often the rate and costs are logged.
const LOG_PERIOD: Duration = Duration::from_secs(2);

/// The frame buffer, in internal RAM where the SPI's DMA reads it.
static FRAME_BUFFER: ConstStaticCell<[Rgb565; WIDTH * HEIGHT]> =
    ConstStaticCell::new([Rgb565::BLACK; WIDTH * HEIGHT]);
/// Rows of a rectangle narrower than the screen, gathered to go out in one transfer.
static STAGING: ConstStaticCell<[u8; 4 * 1024]> = ConstStaticCell::new([0; 4 * 1024]);
static WATERFALL: ConstStaticCell<RefCell<Waterfall>> =
    ConstStaticCell::new(RefCell::new(Waterfall::new()));
static FFT: ConstStaticCell<[Complex32; 256]> = ConstStaticCell::new([Complex32::ZERO; 256]);

#[esp_rtos::main]
async fn main(_spawner: Spawner) -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 64 * 1024);
    esp_alloc::heap_allocator!(size: 48 * 1024);
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0);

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
        8 * 1024,
    );

    info!("c6-waterfall: starting the radio");
    let mut scanner = Scanner::new(FFT.take());
    let data = WATERFALL.take();
    data.get_mut().colour();
    let data: &'static RefCell<Waterfall> = data;
    let mut activity = Activity::default();

    let mut lit = false;
    let mut logged = Instant::now();
    let mut rows = 0u32;
    loop {
        let start = Instant::now();
        let (row, heard) = scanner.sweep(ROW);
        let listened = start.elapsed();
        data.borrow_mut().push(&row);
        activity.push(&row);
        let view = View {
            data,
            busiest: activity.busiest(),
        };
        let stats = screen.draw(|ui: Ui<'_>| gui::page(ui, &view)).await;
        rows += 1;
        if !lit {
            backlight.set_high();
            lit = true;
        }
        let since = logged.elapsed();
        if since >= LOG_PERIOD {
            info!(
                "{} rows in {} ms, the last: {} captures ({} failed) in {} us, gain {} to {}, floor {} dB, loudest {} dB over, busiest channel {}; {} us rendering, {} us sending {} pixels, heap {} bytes used",
                rows,
                since.as_millis(),
                heard.captures,
                heard.failed,
                listened.as_micros(),
                heard.gain.0,
                heard.gain.1,
                heard.floor / 16,
                usize::from(row.iter().copied().max().unwrap_or(0)) / waterfall::PER_DB,
                view.busiest,
                stats.render_us,
                stats.send_us,
                stats.pixels,
                esp_alloc::HEAP.used()
            );
            logged = Instant::now();
            rows = 0;
        }
    }
}
