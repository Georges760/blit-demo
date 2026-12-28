//! mempool.space's WebSocket over an open TLS connection: its opening, what is asked, the
//! messages one by one.

use edge_http::ws::{MAX_BASE64_KEY_LEN, MAX_BASE64_KEY_RESPONSE_LEN, NONCE_LEN};
use edge_http::{Method, RequestHeaders, ResponseHeaders};
use edge_ws::{FrameHeader, FrameType};
use embassy_time::{Duration, with_timeout};
use embedded_io_async::{Read, Write};
use rand_core::RngCore;

use crate::mempool::{LONGEST_STRING, Message, Reader, WANT};

pub const HOST: &str = "mempool.space";
const PATH: &str = "/api/v1/ws";

/// How long an answer may take.
pub const PATIENCE: Duration = Duration::from_secs(20);
/// How long the server may stay silent: it speaks every few seconds.
pub const SILENCE: Duration = Duration::from_secs(60);

/// Why the connection failed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble {
    Name,
    Time,
    Unreachable,
    Certificate,
    Tls,
    Refused,
    Lost,
    Silent,
}

impl Trouble {
    pub fn words(self) -> &'static str {
        match self {
            Self::Name => "name not found",
            Self::Time => "no answer from the time server",
            Self::Unreachable => "server unreachable",
            Self::Certificate => "certificate refused",
            Self::Tls => "TLS failed",
            Self::Refused => "WebSocket refused",
            Self::Lost => "connection lost",
            Self::Silent => "server silent",
        }
    }
}

/// `work`, given up when an answer would have come.
async fn patiently<T, E>(work: impl Future<Output = Result<T, E>>) -> Result<T, Trouble> {
    within(PATIENCE, work).await
}

async fn within<T, E>(
    limit: Duration,
    work: impl Future<Output = Result<T, E>>,
) -> Result<T, Trouble> {
    match with_timeout(limit, work).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(_)) => Err(Trouble::Lost),
        Err(_) => Err(Trouble::Silent),
    }
}

/// Asks the HTTP server for the WebSocket, then for the messages wanted.
pub async fn open(
    tls: &mut (impl Read + Write),
    rng: &mut impl RngCore,
    buffer: &mut [u8],
) -> Result<(), Trouble> {
    let mut nonce = [0; NONCE_LEN];
    rng.fill_bytes(&mut nonce);
    let mut key = [0; MAX_BASE64_KEY_LEN];
    let mut request = RequestHeaders::<8>::new();
    request.method = Method::Get;
    request.path = PATH;
    request
        .headers
        .set_ws_upgrade_request_headers(Some(HOST), None, None, &nonce, &mut key);
    patiently(request.send(false, &mut *tls)).await?;
    patiently(tls.flush()).await?;

    let mut response = ResponseHeaders::<24>::new();
    patiently(response.receive(buffer, &mut *tls, true)).await?;
    if !response.is_ws_upgrade_accepted(&nonce, &mut [0; MAX_BASE64_KEY_RESPONSE_LEN]) {
        return Err(Trouble::Refused);
    }
    send(tls, rng, FrameType::Text(false), WANT.as_bytes()).await
}

/// Sends a frame, masked as a client's must be.
async fn send(
    tls: &mut (impl Read + Write),
    rng: &mut impl RngCore,
    kind: FrameType,
    data: &[u8],
) -> Result<(), Trouble> {
    patiently(edge_ws::io::send(
        &mut *tls,
        kind,
        Some(rng.next_u32()),
        data,
    ))
    .await?;
    patiently(tls.flush()).await
}

/// The next message, `None` if it is not the JSON expected, and its length.
pub async fn next(
    tls: &mut (impl Read + Write),
    rng: &mut impl RngCore,
    piece: &mut [u8],
    strings: &mut [u8; LONGEST_STRING],
) -> Result<(Option<Message>, usize), Trouble> {
    let mut reader = Reader::new(strings);
    let mut sound = true;
    let mut length = 0;
    loop {
        let header = within(SILENCE, FrameHeader::recv(&mut *tls)).await?;
        let kind = header.frame_type;
        if matches!(kind, FrameType::Ping | FrameType::Pong | FrameType::Close) {
            // they come between the message's frames, short
            let data = piece
                .get_mut(..header.payload_len as usize)
                .ok_or(Trouble::Lost)?;
            patiently(tls.read_exact(data)).await?;
            match kind {
                FrameType::Ping => send(tls, rng, FrameType::Pong, data).await?,
                FrameType::Close => return Err(Trouble::Lost),
                _ => {}
            }
            continue;
        }
        let mut left = header.payload_len as usize;
        while left > 0 {
            let size = left.min(piece.len());
            patiently(tls.read_exact(&mut piece[..size])).await?;
            sound = sound && reader.push(&piece[..size]).is_ok();
            length += size;
            left -= size;
        }
        if kind.is_final() {
            let message = if sound { reader.finish().ok() } else { None };
            return Ok((message, length));
        }
    }
}
