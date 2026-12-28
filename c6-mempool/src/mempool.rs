//! What mempool.space's WebSocket tells, parsed as it comes: a message can be 20 KB long, only
//! the values the page shows are kept.

use core::str::FromStr;

use heapless::{String, Vec};
use picojson::PushParserHandler;
use picojson::{DefaultConfig, Event, JsonNumber, ParseError, PushParseError, PushParser};

/// Asks for the blocks, the mempool's figures and the blocks to come.
pub const WANT: &str = r#"{"action":"want","data":["blocks","stats","mempool-blocks"]}"#;

/// Mined blocks kept: those on the page, and those leaving it.
pub const BLOCKS: usize = 4;
/// Blocks to come kept.
pub const PROJECTED: usize = 3;
/// The longest string a message may hold.
pub const LONGEST_STRING: usize = 1024;

/// A mined block.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    pub height: u32,
    /// Its header's time, Unix seconds.
    pub time: u32,
    pub transactions: u32,
    /// The median fee rate, sat/vB.
    pub median_fee: f32,
    pub pool: String<16>,
}

/// A block to come, as the mempool stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Projected {
    pub transactions: u32,
    /// The median fee rate and the range, sat/vB.
    pub median_fee: f32,
    pub lowest_fee: f32,
    pub highest_fee: f32,
    /// All its fees, satoshis.
    pub fees: u32,
}

/// The fee rates advised, sat/vB: to be mined in an hour, in half an hour, in the next block.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fees {
    pub hour: f32,
    pub half_hour: f32,
    pub fastest: f32,
}

/// The mempool's figures.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Info {
    pub transactions: u32,
    /// The memory it takes, and may take, bytes.
    pub usage: u32,
    pub limit: u32,
}

/// The difficulty period under way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Adjustment {
    /// How much of the period is over, percent.
    pub progress: f32,
    /// The change expected at its end, percent.
    pub change: f32,
    pub blocks_left: u32,
    /// The time a block takes, milliseconds.
    pub block_time: u32,
}

/// All the page shows of the network.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Newest first.
    pub blocks: Vec<Block, BLOCKS>,
    /// The next one first.
    pub projected: Vec<Projected, PROJECTED>,
    pub fees: Fees,
    pub info: Info,
    pub adjustment: Adjustment,
    /// Virtual bytes entering the mempool each second.
    pub inflow: u32,
}

impl State {
    /// Whether the first message came.
    pub fn is_known(&self) -> bool {
        !self.blocks.is_empty()
    }

    /// Takes in what a message holds; tells whether it brought a new block.
    pub fn apply(&mut self, message: Message) -> bool {
        let tip = self.blocks.first().map(|b| b.height);
        for block in message.blocks {
            // a block takes the place of those at its height or above: the chain was reorganised
            while self
                .blocks
                .first()
                .is_some_and(|b| b.height >= block.height)
            {
                self.blocks.remove(0);
            }
            if self.blocks.is_full() {
                self.blocks.pop();
            }
            let _ = self.blocks.insert(0, block);
        }
        if !message.projected.is_empty() {
            self.projected = message.projected;
        }
        if let Some(fees) = message.fees {
            self.fees = fees;
        }
        if let Some(info) = message.info {
            self.info = info;
        }
        if let Some(adjustment) = message.adjustment {
            self.adjustment = adjustment;
        }
        if let Some(inflow) = message.inflow {
            self.inflow = inflow;
        }
        tip.is_some_and(|tip| self.blocks[0].height > tip)
    }
}

/// What one message brought.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    /// Oldest first.
    pub blocks: Vec<Block, BLOCKS>,
    pub projected: Vec<Projected, PROJECTED>,
    pub fees: Option<Fees>,
    pub info: Option<Info>,
    pub adjustment: Option<Adjustment>,
    pub inflow: Option<u32>,
}

/// Why a message was given up: it is not the JSON expected.
#[derive(Debug, PartialEq)]
pub struct Malformed;

impl From<ParseError> for Malformed {
    fn from(_: ParseError) -> Self {
        Self
    }
}

impl From<PushParseError<Malformed>> for Malformed {
    fn from(_: PushParseError<Malformed>) -> Self {
        Self
    }
}

/// A message being received, piece by piece.
pub struct Reader<'s>(PushParser<'s, Collector, DefaultConfig>);

impl<'s> Reader<'s> {
    /// `strings` holds the string or number cut between two pieces.
    pub fn new(strings: &'s mut [u8; LONGEST_STRING]) -> Self {
        Self(PushParser::new(Collector::default(), strings))
    }

    pub fn push(&mut self, piece: &[u8]) -> Result<(), Malformed> {
        Ok(self.0.write::<Malformed>(piece)?)
    }

    pub fn finish(self) -> Result<Message, Malformed> {
        Ok(self.0.finish::<Malformed>()?.message)
    }
}

/// The objects and arrays the values wanted are in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Place {
    /// The message itself.
    Message,
    /// The array of blocks.
    Blocks,
    /// A block, of the array or alone.
    Block,
    BlockExtras,
    BlockPool,
    ProjectedBlocks,
    ProjectedBlock,
    ProjectedFeeRange,
    Fees,
    Info,
    Adjustment,
    /// Anywhere else.
    #[default]
    Elsewhere,
}

/// Keeps the values wanted as the parser goes through a message.
#[derive(Default)]
struct Collector {
    message: Message,
    /// Where the parser is, and the places around it; deeper than this nothing is wanted.
    places: Vec<Place, 6>,
    deeper: usize,
    /// The last key.
    key: String<20>,
}

impl Collector {
    fn place(&self) -> Option<Place> {
        match self.deeper {
            0 => self.places.last().copied(),
            _ => None,
        }
    }

    fn enter(&mut self) {
        let place = match (self.place(), self.key.as_str()) {
            (None, _) if self.places.is_empty() => Place::Message,
            (Some(Place::Message), "blocks") => Place::Blocks,
            (Some(Place::Message), "block") | (Some(Place::Blocks), _) => {
                if self.message.blocks.is_full() {
                    self.message.blocks.remove(0);
                }
                let _ = self.message.blocks.push(Block::default());
                Place::Block
            }
            (Some(Place::Block), "extras") => Place::BlockExtras,
            (Some(Place::BlockExtras), "pool") => Place::BlockPool,
            (Some(Place::Message), "mempool-blocks") => Place::ProjectedBlocks,
            (Some(Place::ProjectedBlocks), _) => {
                match self.message.projected.push(Projected::default()) {
                    Ok(()) => Place::ProjectedBlock,
                    Err(_) => Place::Elsewhere,
                }
            }
            (Some(Place::ProjectedBlock), "feeRange") => Place::ProjectedFeeRange,
            (Some(Place::Message), "fees") => Place::Fees,
            (Some(Place::Message), "mempoolInfo") => Place::Info,
            (Some(Place::Message), "da") => Place::Adjustment,
            _ => Place::Elsewhere,
        };
        if self.deeper > 0 || self.places.push(place).is_err() {
            self.deeper += 1;
        }
    }

    fn leave(&mut self) {
        if self.deeper > 0 {
            self.deeper -= 1;
        } else {
            self.places.pop();
        }
    }

    fn number(&mut self, number: &JsonNumber<'_, '_>) {
        let Some(place) = self.place() else {
            return;
        };
        let key = self.key.as_str();
        let message = &mut self.message;
        match place {
            Place::Message if key == "vBytesPerSecond" => message.inflow = Some(whole(number)),
            Place::Block => {
                let Some(block) = message.blocks.last_mut() else {
                    return;
                };
                match key {
                    "height" => block.height = whole(number),
                    "timestamp" => block.time = whole(number),
                    "tx_count" => block.transactions = whole(number),
                    _ => {}
                }
            }
            Place::BlockExtras if key == "medianFee" => {
                if let Some(block) = message.blocks.last_mut() {
                    block.median_fee = decimal(number);
                }
            }
            Place::ProjectedBlock => {
                let Some(block) = message.projected.last_mut() else {
                    return;
                };
                match key {
                    "nTx" => block.transactions = whole(number),
                    "totalFees" => block.fees = whole(number),
                    "medianFee" => block.median_fee = decimal(number),
                    _ => {}
                }
            }
            Place::ProjectedFeeRange => {
                if let Some(block) = message.projected.last_mut() {
                    // from the lowest to the highest
                    let fee = decimal(number);
                    if block.lowest_fee == 0.0 {
                        block.lowest_fee = fee;
                    }
                    block.highest_fee = fee;
                }
            }
            Place::Fees => {
                let fees = message.fees.get_or_insert_default();
                match key {
                    "hourFee" => fees.hour = decimal(number),
                    "halfHourFee" => fees.half_hour = decimal(number),
                    "fastestFee" => fees.fastest = decimal(number),
                    _ => {}
                }
            }
            Place::Info => {
                let info = message.info.get_or_insert_default();
                match key {
                    "size" => info.transactions = whole(number),
                    "usage" => info.usage = whole(number),
                    "maxmempool" => info.limit = whole(number),
                    _ => {}
                }
            }
            Place::Adjustment => {
                let adjustment = message.adjustment.get_or_insert_default();
                match key {
                    "progressPercent" => adjustment.progress = decimal(number),
                    "difficultyChange" => adjustment.change = decimal(number),
                    "remainingBlocks" => adjustment.blocks_left = whole(number),
                    "adjustedTimeAvg" => adjustment.block_time = whole(number),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// A number's whole part, within the 32 bits.
fn whole(number: &JsonNumber<'_, '_>) -> u32 {
    match number.as_int() {
        Some(value) => value.clamp(0, i64::from(u32::MAX)) as u32,
        None => decimal(number) as u32,
    }
}

fn decimal(number: &JsonNumber<'_, '_>) -> f32 {
    f32::from_str(number.as_str()).unwrap_or(0.0)
}

/// `text` cut to what fits.
fn cut<const N: usize>(text: &str) -> String<N> {
    let mut kept = String::new();
    for c in text.chars() {
        if kept.push(c).is_err() {
            break;
        }
    }
    kept
}

impl<'i, 's> PushParserHandler<'i, 's, Malformed> for Collector {
    fn handle_event(&mut self, event: Event<'i, 's>) -> Result<(), Malformed> {
        match event {
            Event::StartObject | Event::StartArray => self.enter(),
            Event::EndObject | Event::EndArray => self.leave(),
            Event::Key(key) => self.key = cut(key.as_ref()),
            Event::Number(number) => self.number(&number),
            Event::String(text) => {
                if self.place() == Some(Place::BlockPool)
                    && self.key == "name"
                    && let Some(block) = self.message.blocks.last_mut()
                {
                    block.pool = cut(text.as_ref());
                }
            }
            _ => {}
        }
        Ok(())
    }
}

// run on the PC, by `screenshots`: `cargo test --bin c6-mempool`
#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &[u8] = include_bytes!("../messages/first.json");
    const UPDATE: &[u8] = include_bytes!("../messages/update.json");
    const BLOCK: &[u8] = include_bytes!("../messages/block.json");

    /// The message, received by pieces of `size` bytes.
    fn read(bytes: &[u8], size: usize) -> Result<Message, Malformed> {
        let mut strings = [0; LONGEST_STRING];
        let mut reader = Reader::new(&mut strings);
        for piece in bytes.chunks(size) {
            reader.push(piece)?;
        }
        reader.finish()
    }

    #[test]
    fn first_message() {
        let mut state = State::default();
        assert!(!state.is_known());
        // the first message brings blocks, not one just found
        assert!(!state.apply(read(FIRST, 512).unwrap()));
        assert!(state.is_known());
        assert_eq!(state.blocks.len(), BLOCKS);
        assert_eq!(state.projected.len(), PROJECTED);
        for pair in state.blocks.windows(2) {
            assert_eq!(pair[0].height, pair[1].height + 1);
        }
        assert!(state.blocks.iter().all(|b| b.time > 1_700_000_000
            && b.transactions > 0
            && b.median_fee > 0.0
            && !b.pool.is_empty()));
        assert!(state.projected.iter().all(|b| b.transactions > 0
            && b.fees > 0
            && b.lowest_fee <= b.median_fee
            && b.median_fee <= b.highest_fee));
        assert!(state.fees.hour <= state.fees.half_hour);
        assert!(state.fees.half_hour <= state.fees.fastest);
        assert_eq!(state.info.limit, 300_000_000);
        assert!(state.info.transactions > 1000 && state.info.usage > 1_000_000);
        assert!(state.adjustment.blocks_left < 2016 && state.adjustment.block_time > 0);
        assert!(state.inflow > 0);
    }

    #[test]
    fn any_pieces() {
        for message in [FIRST, UPDATE, BLOCK] {
            let whole = read(message, message.len()).unwrap();
            for size in [1, 2, 7, 64, 511, 4096] {
                assert_eq!(
                    read(message, size).unwrap(),
                    whole,
                    "pieces of {size} bytes"
                );
            }
        }
    }

    #[test]
    fn update_keeps_the_blocks() {
        let mut state = State::default();
        state.apply(read(FIRST, 512).unwrap());
        let blocks = state.blocks.clone();
        let update = read(UPDATE, 512).unwrap();
        assert!(update.blocks.is_empty());
        assert!(!state.apply(update.clone()));
        assert_eq!(state.blocks, blocks);
        assert_eq!(state.info, update.info.unwrap());
        assert_eq!(state.projected, update.projected);
    }

    #[test]
    fn block_found() {
        let mut state = State::default();
        state.apply(read(FIRST, 512).unwrap());
        let before = state.blocks[0].clone();
        assert!(state.apply(read(BLOCK, 512).unwrap()));
        let block = &state.blocks[0];
        assert_eq!((block.height, block.transactions), (982_028, 3648));
        assert_eq!(block.pool, "ViaBTC");
        assert_eq!(state.blocks[1], before);
        assert_eq!(state.projected.len(), PROJECTED);
    }

    #[test]
    fn new_block_then_reorganisation() {
        let mut state = State::default();
        state.apply(read(FIRST, 512).unwrap());
        let tip = state.blocks[0].height;
        let block = |height: u32, pool: &str| {
            let json = format!(
                r#"{{"block":{{"height":{height},"timestamp":1798474000,"tx_count":3,"extras":{{"medianFee":2.5,"pool":{{"id":1,"name":"{pool}"}},"orphans":[{{"height":1}}]}}}}}}"#
            );
            read(json.as_bytes(), 10).unwrap()
        };
        assert!(state.apply(block(tip + 1, "One")));
        assert_eq!(state.blocks.len(), BLOCKS);
        assert_eq!(
            (state.blocks[0].height, state.blocks[1].height),
            (tip + 1, tip)
        );
        assert_eq!(
            (state.blocks[0].median_fee, state.blocks[0].transactions),
            (2.5, 3)
        );
        // another block at the same height takes its place
        assert!(!state.apply(block(tip + 1, "Another, whose name is long")));
        assert_eq!(
            (state.blocks[0].height, state.blocks[1].height),
            (tip + 1, tip)
        );
        assert_eq!(state.blocks[0].pool, "Another, whose n");
    }

    #[test]
    fn broken_messages() {
        assert!(read(&FIRST[..FIRST.len() / 2], 512).is_err());
        assert!(read(b"not json", 512).is_err());
        let long = format!(r#"{{"a":"{}"}}"#, "x".repeat(3 * LONGEST_STRING));
        assert!(read(long.as_bytes(), 512).is_err());
        assert_eq!(read(br#"{"pong":true}"#, 512).unwrap(), Message::default());
    }
}
