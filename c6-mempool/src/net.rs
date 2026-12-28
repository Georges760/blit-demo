//! From the Wi-Fi network to mempool.space's messages: the time by NTP, TLS 1.3 with the server's
//! certificate checked, a WebSocket kept open.

use core::cell::RefCell;
use core::net::{IpAddr, SocketAddr};
use core::sync::atomic::{AtomicU32, Ordering};

use defmt::{info, warn};
use embassy_net::dns::DnsQueryType;
use embassy_net::tcp::TcpSocket;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpAddress, Runner, Stack};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use embedded_tls::pki::CertVerifier;
use embedded_tls::{
    Aes128GcmSha256, Certificate, CryptoProvider, CryptoRngCore, TlsClock, TlsConfig,
    TlsConnection, TlsContext, TlsError, TlsVerifier,
};
use esp_hal::rng::Rng;
use esp_radio::wifi::sta::StationConfig;
use esp_radio::wifi::{AuthenticationMethodConfig, Interface, WifiController};
use sntpc::{NtpContext, NtpTimestampGenerator};
use sntpc_net_embassy::UdpSocketWrapper;

use crate::feed::{self, HOST, PATIENCE, SILENCE, Trouble};
use crate::gui::Link;
use crate::mempool::{LONGEST_STRING, State};

/// The network to join, from the environment of the build; an open one without a password.
const SSID: Option<&str> = option_env!("WIFI_SSID");
const PASSWORD: Option<&str> = option_env!("WIFI_PASSWORD");

const TIME_HOST: &str = "pool.ntp.org";

/// The certificate authorities the server may be under. The chain it sends is checked from one of
/// them; after a refusal the next attempt takes the next one.
const ROOTS: [&[u8]; 3] = [
    include_bytes!("../certs/usertrust-rsa.der"),
    include_bytes!("../certs/sectigo-r46.der"),
    include_bytes!("../certs/isrg-root-x1.der"),
];

/// The wait before trying again.
const RETRY: Duration = Duration::from_secs(5);

/// What the network tells the page.
pub struct Shared {
    pub state: State,
    pub link: Link,
    pub trouble: Option<&'static str>,
    /// The first height seen.
    pub origin: u32,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            state: State::default(),
            link: match SSID {
                None | Some("") => Link::NoNetwork,
                _ => Link::Wifi,
            },
            trouble: None,
            origin: 0,
        }
    }
}

/// Raised when [`Shared`] changed.
pub static CHANGED: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// The Unix time at boot, seconds; 0 until known.
static BOOT: AtomicU32 = AtomicU32::new(0);

/// The time, Unix seconds, once known.
pub fn now() -> Option<u32> {
    match BOOT.load(Ordering::Relaxed) {
        0 => None,
        boot => Some(boot + Instant::now().as_secs() as u32),
    }
}

/// The buffers of the connection.
pub struct Buffers {
    receive: [u8; 8 * 1024],
    send: [u8; 1024],
    /// The largest TLS record, 16 KiB and its overhead: the server chooses their size.
    record: [u8; 16_640],
    record_out: [u8; 2048],
    piece: [u8; 512],
    strings: [u8; LONGEST_STRING],
}

impl Buffers {
    pub const fn new() -> Self {
        Self {
            receive: [0; 8 * 1024],
            send: [0; 1024],
            record: [0; 16_640],
            record_out: [0; 2048],
            piece: [0; 512],
            strings: [0; LONGEST_STRING],
        }
    }
}

/// The network to join.
pub fn station() -> StationConfig {
    let authentication = match PASSWORD {
        None | Some("") => AuthenticationMethodConfig::Open,
        Some(password) => {
            AuthenticationMethodConfig::WpaWpa2Personal(password.try_into().unwrap_or_default())
        }
    };
    StationConfig::default()
        .with_ssid(SSID.unwrap_or_default().try_into().unwrap_or_default())
        .with_authentication(authentication)
}

/// Joins the network, again each time it is lost.
#[embassy_executor::task]
pub async fn join(mut controller: WifiController<'static>) -> ! {
    loop {
        match controller.connect_async().await {
            Ok(_) => {
                info!("Wi-Fi: joined");
                let _ = controller.wait_for_disconnect_async().await;
                warn!("Wi-Fi: lost");
            }
            Err(e) => warn!("Wi-Fi: {}", e),
        }
        Timer::after(RETRY).await;
    }
}

#[embassy_executor::task]
pub async fn run(mut runner: Runner<'static, Interface>) -> ! {
    runner.run().await
}

/// Keeps a connection to mempool.space and takes in what it says.
#[embassy_executor::task]
pub async fn follow(
    stack: Stack<'static>,
    shared: &'static RefCell<Shared>,
    buffers: &'static mut Buffers,
) -> ! {
    let mut root = 0;
    let stage = |link: Link| {
        shared.borrow_mut().link = link;
        CHANGED.signal(());
    };
    loop {
        if !stack.is_config_up() {
            stage(Link::Wifi);
            stack.wait_config_up().await;
            if let Some(config) = stack.config_v4() {
                info!("Wi-Fi: address {}", config.address);
            }
        }
        let trouble = async {
            if now().is_none() {
                stage(Link::Time);
                ask_time(stack).await?;
            }
            stage(Link::Server);
            listen(stack, shared, buffers, ROOTS[root]).await
        }
        .await;
        let Err(trouble) = trouble;
        warn!("{}: {}", HOST, trouble.words());
        if trouble == Trouble::Certificate {
            root = (root + 1) % ROOTS.len();
        }
        shared.borrow_mut().trouble = Some(trouble.words());
        stage(Link::Server);
        Timer::after(RETRY).await;
    }
}

async fn resolve(stack: Stack<'static>, name: &str) -> Result<IpAddress, Trouble> {
    let addresses = with_timeout(PATIENCE, stack.dns_query(name, DnsQueryType::A)).await;
    match addresses {
        Ok(Ok(addresses)) => addresses.first().copied().ok_or(Trouble::Name),
        _ => Err(Trouble::Name),
    }
}

/// The time since boot, all the NTP client needs to time its request.
#[derive(Clone, Copy, Default)]
struct SinceBoot(Duration);

impl NtpTimestampGenerator for SinceBoot {
    fn init(&mut self) {
        self.0 = Duration::from_micros(Instant::now().as_micros());
    }

    fn timestamp_sec(&self) -> u64 {
        self.0.as_secs()
    }

    fn timestamp_subsec_micros(&self) -> u32 {
        (self.0.as_micros() % 1_000_000) as u32
    }
}

async fn ask_time(stack: Stack<'static>) -> Result<(), Trouble> {
    let address = resolve(stack, TIME_HOST).await?;
    let mut meta = ([PacketMetadata::EMPTY; 2], [PacketMetadata::EMPTY; 2]);
    let mut data = ([0; 128], [0; 128]);
    let mut socket = UdpSocket::new(stack, &mut meta.0, &mut data.0, &mut meta.1, &mut data.1);
    socket.bind(0).map_err(|_| Trouble::Time)?;
    let socket = UdpSocketWrapper::from(socket);
    let server = SocketAddr::new(IpAddr::from(address), 123);
    let context = NtpContext::new(SinceBoot::default());
    match with_timeout(PATIENCE, sntpc::get_time(server, &socket, context)).await {
        Ok(Ok(time)) => {
            let boot = time.sec().saturating_sub(Instant::now().as_secs());
            BOOT.store(boot as u32, Ordering::Relaxed);
            info!("time: {} s since 1970", time.sec());
            Ok(())
        }
        _ => Err(Trouble::Time),
    }
}

/// The hardware's random numbers, true ones while the radio is on.
struct HardwareRng(Rng);

impl rand_core::RngCore for HardwareRng {
    fn next_u32(&mut self) -> u32 {
        self.0.random()
    }

    fn next_u64(&mut self) -> u64 {
        u64::from(self.0.random()) << 32 | u64::from(self.0.random())
    }

    fn fill_bytes(&mut self, bytes: &mut [u8]) {
        self.0.read(bytes);
    }

    fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), rand_core::Error> {
        self.0.read(bytes);
        Ok(())
    }
}

impl rand_core::CryptoRng for HardwareRng {}

struct Clock;

impl TlsClock for Clock {
    fn now() -> Option<u64> {
        now().map(u64::from)
    }
}

/// Room for the certificates the server sends.
const CHAIN: usize = 8 * 1024;

struct Provider<'a> {
    rng: HardwareRng,
    verifier: CertVerifier<'a, Aes128GcmSha256, Clock, CHAIN>,
}

impl CryptoProvider for Provider<'_> {
    type CipherSuite = Aes128GcmSha256;
    // the server does not ask who is calling
    type Signature = [u8; 0];

    fn rng(&mut self) -> impl CryptoRngCore {
        &mut self.rng
    }

    fn verifier(&mut self) -> Result<&mut impl TlsVerifier<Self::CipherSuite>, TlsError> {
        Ok(&mut self.verifier)
    }
}

/// Opens the WebSocket and takes in the messages until something fails.
async fn listen(
    stack: Stack<'static>,
    shared: &RefCell<Shared>,
    buffers: &mut Buffers,
    root: &[u8],
) -> Result<core::convert::Infallible, Trouble> {
    let address = resolve(stack, HOST).await?;
    let mut socket = TcpSocket::new(stack, &mut buffers.receive, &mut buffers.send);
    socket.set_timeout(Some(PATIENCE));
    socket
        .connect((address, 443))
        .await
        .map_err(|_| Trouble::Unreachable)?;
    socket.set_timeout(Some(SILENCE));

    let start = Instant::now();
    let mut tls = TlsConnection::new(socket, &mut buffers.record, &mut buffers.record_out);
    let config = TlsConfig::new()
        .with_server_name(HOST)
        .enable_rsa_signatures();
    {
        // on the heap: it holds the server's certificates for the handshake
        let mut provider = alloc::boxed::Box::new(Provider {
            rng: HardwareRng(Rng::new()),
            verifier: CertVerifier::new(Certificate::X509(root)),
        });
        let open = tls.open(TlsContext::new(&config, &mut *provider));
        match with_timeout(PATIENCE, open).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                warn!("TLS: {}", e);
                return Err(match e {
                    TlsError::InvalidCertificate | TlsError::InvalidSignature => {
                        Trouble::Certificate
                    }
                    _ => Trouble::Tls,
                });
            }
            Err(_) => return Err(Trouble::Silent),
        }
    }
    info!(
        "{}: TLS open in {} ms, certificate checked",
        HOST,
        start.elapsed().as_millis()
    );

    let mut rng = HardwareRng(Rng::new());
    feed::open(&mut tls, &mut rng, &mut buffers.piece).await?;

    let (mut messages, mut bytes) = (0u32, 0usize);
    loop {
        let (message, length) =
            feed::next(&mut tls, &mut rng, &mut buffers.piece, &mut buffers.strings).await?;
        messages += 1;
        bytes += length;
        let Some(message) = message else {
            warn!("a message of {} bytes left out: not as expected", length);
            continue;
        };
        let mut shared = shared.borrow_mut();
        let found = shared.state.apply(message);
        if !shared.state.is_known() {
            continue;
        }
        let tip = &shared.state.blocks[0];
        if found || messages % 100 == 1 {
            info!(
                "{} block {} by {}, {} transactions; {} messages, {} bytes",
                if found { "new" } else { "last" },
                tip.height,
                tip.pool.as_str(),
                tip.transactions,
                messages,
                bytes
            );
        }
        if shared.origin == 0 {
            shared.origin = tip.height;
        }
        shared.link = Link::Live;
        shared.trouble = None;
        CHANGED.signal(());
    }
}
