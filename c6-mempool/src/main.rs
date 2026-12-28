//! The Bitcoin mempool on the 1.3" LCD of the ESP32-C6-LCD-1.3: mempool.space's blocks, fees and
//! figures as its WebSocket sends them, drawn with BLIT.

#![no_std]
#![no_main]

extern crate alloc;

mod feed;
mod gui;
mod mempool;
mod net;

use core::cell::RefCell;

use blit_demo_common::lcd_1_3::{Display, HEIGHT, WIDTH};
use blit_demo_common::screen::{Rgb565, Screen, Ui};
use defmt::info;
use defmt_rtt as _;
use embassy_executor::Spawner;
use embassy_futures::select::{Either, select};
use embassy_net::StackResources;
use embassy_time::{Duration, Instant, Timer};
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::gpio::{Level, Output, OutputConfig};
use esp_hal::rng::Rng;
use esp_hal::spi::Mode;
use esp_hal::spi::master::{Config as SpiConfig, Spi};
use esp_hal::time::Rate;
use esp_hal::timer::timg::TimerGroup;
use esp_radio::wifi::{Config, ControllerConfig, Interface, WifiController};
use static_cell::{ConstStaticCell, StaticCell};

use crate::gui::{Link, View};
use crate::net::{Buffers, CHANGED, Shared};

esp_bootloader_esp_idf::esp_app_desc!();

/// The display's SPI clock.
const SPI_MHZ: u32 = 80;
/// Between two frames while something moves: after a change, the time its animation takes.
const FRAME: Duration = Duration::from_millis(33);
const MOVING: Duration = Duration::from_millis(2500);
/// Between two frames otherwise, for the blocks' ages.
const STILL: Duration = Duration::from_secs(5);
/// How often the costs are logged.
const LOG_PERIOD: Duration = Duration::from_secs(30);

/// The frame buffer, in internal RAM where the SPI's DMA reads it.
static FRAME_BUFFER: ConstStaticCell<[Rgb565; WIDTH * HEIGHT]> =
    ConstStaticCell::new([Rgb565::BLACK; WIDTH * HEIGHT]);
/// Rows of a rectangle narrower than the screen, gathered to go out in one transfer.
static STAGING: ConstStaticCell<[u8; 4 * 1024]> = ConstStaticCell::new([0; 4 * 1024]);
static BUFFERS: ConstStaticCell<Buffers> = ConstStaticCell::new(Buffers::new());
static SOCKETS: ConstStaticCell<StackResources<4>> = ConstStaticCell::new(StackResources::new());
static SHARED: StaticCell<RefCell<Shared>> = StaticCell::new();

#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 64 * 1024);
    esp_alloc::heap_allocator!(size: 112 * 1024);
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0);

    info!(
        "reset: {}",
        defmt::Debug2Format(&esp_hal::system::reset_reason())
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
        8 * 1024,
    );

    let shared: &'static RefCell<Shared> = SHARED.init(RefCell::new(Shared::new()));
    if shared.borrow().link == Link::NoNetwork {
        info!("no Wi-Fi network: set WIFI_SSID and WIFI_PASSWORD and build again");
    } else {
        let interface = Interface::station();
        let controller = WifiController::new(
            peripherals.WIFI,
            ControllerConfig::default().with_initial_config(Config::Station(net::station())),
        )
        .expect("Wi-Fi");
        let rng = Rng::new();
        let seed = u64::from(rng.random()) << 32 | u64::from(rng.random());
        let (stack, runner) = embassy_net::new(
            interface,
            embassy_net::Config::dhcpv4(Default::default()),
            SOCKETS.take(),
            seed,
        );
        spawner.spawn(net::join(controller).expect("Wi-Fi task"));
        spawner.spawn(net::run(runner).expect("network task"));
        spawner.spawn(net::follow(stack, shared, BUFFERS.take()).expect("mempool.space task"));
    }

    let mut lit = false;
    let mut moving = Instant::now() + MOVING;
    let mut logged = Instant::now();
    let (mut frames, mut slowest) = (0u32, 0u32);
    loop {
        let start = Instant::now();
        let stats = {
            // a copy: the other tasks change the original while the pixels go out
            let (state, link, trouble, origin) = {
                let shared = shared.borrow();
                (
                    shared.state.clone(),
                    shared.link,
                    shared.trouble,
                    shared.origin,
                )
            };
            let view = View {
                state: &state,
                link,
                trouble,
                now: net::now(),
                origin,
            };
            screen.draw(|ui: Ui<'_>| gui::page(ui, &view)).await
        };
        if !lit {
            backlight.set_high();
            lit = true;
        }
        frames += 1;
        slowest = slowest.max(stats.render_us + stats.send_us);
        if logged.elapsed() >= LOG_PERIOD {
            info!(
                "{} frames, the slowest {} us, heap {} bytes used, {} free",
                frames,
                slowest,
                esp_alloc::HEAP.used(),
                esp_alloc::HEAP.free()
            );
            logged = Instant::now();
            (frames, slowest) = (0, 0);
        }
        let next = start + if start < moving { FRAME } else { STILL };
        if let Either::First(()) = select(CHANGED.wait(), Timer::at(next)).await {
            moving = Instant::now() + MOVING;
        }
    }
}
