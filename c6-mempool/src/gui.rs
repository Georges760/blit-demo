//! The page: the mined blocks and those to come on both sides of a line, in the order of time, as
//! mempool.space draws them, sliding across it when one is found; then the fee rates, the mempool and
//! the difficulty period.

use alloc::format;
use alloc::string::String;

use blit::{LogicalRect, Spring};
use blit_demo_common::lcd_1_3::{HEIGHT, WIDTH};
use blit_demo_common::screen::Ui;
use blit_demo_common::ui::*;
use blit_gui::color::Color;
use blit_gui::rectangle::Rectangle;
use blit_gui::style::{BorderRadius, GradientStop, LinearGradient};
use blit_widget::layout::rect;

use crate::mempool::{Block, Projected, State};

/// How the connection stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Link {
    /// Joining the Wi-Fi network.
    Wifi,
    /// Asking the time, which the server's certificate is checked against.
    Time,
    /// Opening the connection to mempool.space.
    Server,
    Live,
    /// The Wi-Fi network's name was not given when the firmware was built.
    NoNetwork,
}

/// What the page shows.
pub struct View<'a> {
    pub state: &'a State,
    pub link: Link,
    /// What went wrong last, while the connection is not back.
    pub trouble: Option<&'static str>,
    /// The time, Unix seconds, once known.
    pub now: Option<u32>,
    /// The height the blocks' slide is counted from: the first one seen.
    pub origin: u32,
}

const PAGE: f32 = WIDTH as f32;
const MARGIN: f32 = 8.0;
/// A block's side, and from one to the next.
const SIDE: f32 = 48.0;
const STEP: f32 = 56.0;
const BLOCKS_TOP: f32 = 42.0;

const TO_COME: [Color; 2] = [Color::rgb(0x2E, 0x7D, 0x32), Color::rgb(0x6B, 0x8E, 0x23)];
const MINED: [Color; 2] = [Color::rgb(0x7B, 0x2F, 0xD6), Color::rgb(0x10, 0x5F, 0xB0)];

fn area(x: f32, y: f32, width: f32, height: f32) -> LogicalRect {
    LogicalRect::new(x, y, width, height)
}

pub fn page(ui: Ui<'_>, view: &View<'_>) {
    let mut root = ui.layout(rect::new());
    root.insert(Rectangle::new().background(BACKGROUND));
    header(&mut root, view);
    if view.state.is_known() {
        blocks(&mut root, view);
        fees(&mut root, view.state);
        mempool(&mut root, view.state);
        difficulty(&mut root, view.state);
    } else {
        waiting(&mut root, view);
    }
}

fn header(root: &mut Canvas<'_>, view: &View<'_>) {
    let title = root.child().item(area(MARGIN, 4.0, 130.0, 18.0));
    bold(title.ui(), "mempool.space", 14.0, TEXT);
    let (color, words) = match view.link {
        Link::Live => (GREEN, format!("{} vB/s", grouped(view.state.inflow))),
        _ if view.state.is_known() => (YELLOW, "offline".into()),
        _ => (YELLOW, String::new()),
    };
    let right = root.child().item(area(134.0, 5.0, 84.0, 16.0));
    text_right(right.ui(), &words, 12.0, MUTED);
    let dot = Rectangle::new()
        .background(color)
        .radius(BorderRadius::all(4.0));
    place(root, PAGE - MARGIN - 8.0, 9.0, 8.0, 8.0, dot);
}

/// The steps up to the first message, the one under way marked.
fn waiting(root: &mut Canvas<'_>, view: &View<'_>) {
    const STEPS: [(&str, Link); 3] = [
        ("Wi-Fi", Link::Wifi),
        ("Time", Link::Time),
        ("mempool.space", Link::Server),
    ];
    if view.link == Link::NoNetwork {
        let line = root.child().item(area(0.0, 96.0, PAGE, 20.0));
        text_centre(line.ui(), "No Wi-Fi network", 14.0, TEXT);
        let line = root.child().item(area(0.0, 120.0, PAGE, 16.0));
        text_centre(line.ui(), "set WIFI_SSID and build again", 12.0, MUTED);
        return;
    }
    let current = STEPS
        .iter()
        .position(|(_, link)| *link == view.link)
        .unwrap_or(STEPS.len());
    for (i, (name, _)) in STEPS.iter().enumerate() {
        let y = 76.0 + 26.0 * i as f32;
        let (dot, words) = match i {
            _ if i < current => (GREEN, TEXT),
            _ if i == current => (ORANGE, TEXT),
            _ => (EDGE, MUTED),
        };
        let mark = Rectangle::new()
            .background(dot)
            .radius(BorderRadius::all(5.0));
        place(root, 66.0, y + 4.0, 10.0, 10.0, mark);
        let line = root.child().item(area(88.0, y, 140.0, 18.0));
        text(line.ui(), name, 14.0, words);
    }
    if let Some(trouble) = view.trouble {
        let line = root.child().item(area(0.0, 172.0, PAGE, 16.0));
        text_centre(line.ui(), trouble, 12.0, YELLOW);
    }
}

fn blocks(root: &mut Canvas<'_>, view: &View<'_>) {
    let state = view.state;
    // the newest block's place, sliding to it from the one before: the blocks follow
    let tip = state.blocks[0].height;
    let newest = tip.saturating_sub(view.origin) as f32;
    let shown = root.animate(newest, Spring::new(0.9, 0.15)).value();
    let late = newest - shown;
    let middle = PAGE / 2.0;
    // a block's left side from its place: 0 the newest mined, -1 the next to come; time goes to
    // the right, the line, now, has the same room on both sides
    let room = STEP - SIDE;
    let left = |place: f32| middle - STEP - place * STEP - room * place.clamp(-1.0, 0.0);

    for (i, block) in state.projected.iter().enumerate() {
        let x = left(-1.0 - i as f32 - late);
        if x > -SIDE && x < PAGE {
            to_come(root, x, block, state.adjustment.block_time, i as u32 + 1);
        }
    }
    for block in &state.blocks {
        let place = tip.saturating_sub(block.height) as f32 - late;
        let x = left(place);
        if x > -SIDE && x < PAGE {
            // it takes the mined blocks' colours as it crosses the line
            mined(root, x, block, (place + 1.0).clamp(0.0, 1.0), view.now);
        }
    }
    let mut y = BLOCKS_TOP - 14.0;
    while y < BLOCKS_TOP + SIDE + 26.0 {
        let dash = Rectangle::new().background(MUTED);
        place(root, middle - 1.0, y, 2.0, 4.0, dash);
        y += 8.0;
    }
}

/// A block's square at `x`, its colours from the bottom to the top, three lines inside.
fn square(root: &mut Canvas<'_>, x: f32, colors: [Color; 2], fee: f32, transactions: u32) {
    let stops = [
        GradientStop::new(0.0, colors[0]),
        GradientStop::new(1.0, colors[1]),
    ];
    let face = Rectangle::new()
        .background(LinearGradient::new(&stops).angle(90.0))
        .radius(BorderRadius::all(5.0));
    place(root, x, BLOCKS_TOP, SIDE, SIDE, face);
    let lines = [
        (format!("~{}", rate(fee)), 5.0),
        ("sat/vB".into(), 19.0),
        (format!("{transactions} tx"), 32.0),
    ];
    for (i, (words, y)) in lines.iter().enumerate() {
        let line = root.child().item(area(
            x,
            BLOCKS_TOP + y,
            SIDE,
            if i == 0 { 14.0 } else { 12.0 },
        ));
        text_centre(
            line.ui(),
            words,
            if i == 0 { 12.0 } else { 10.0 },
            Color::WHITE,
        );
    }
}

/// A line of text centred on the block at `x`.
fn caption(root: &mut Canvas<'_>, x: f32, y: f32, words: &str, color: Color) {
    let line = root
        .child()
        .item(area(x - (STEP - SIDE) / 2.0, y, STEP, 12.0));
    text_centre(line.ui(), words, 10.0, color);
}

fn to_come(root: &mut Canvas<'_>, x: f32, block: &Projected, block_time: u32, rank: u32) {
    let minutes = (block_time / 1000 * rank + 30) / 60;
    caption(root, x, BLOCKS_TOP - 15.0, &format!("~{minutes} min"), TEXT);
    square(root, x, TO_COME, block.median_fee, block.transactions);
    let range = format!("{}-{}", rate(block.lowest_fee), rate(block.highest_fee));
    caption(root, x, BLOCKS_TOP + SIDE + 3.0, &range, MUTED);
    // thousandths of a bitcoin
    let fees = (block.fees + 50_000) / 100_000;
    let fees = format!("{}.{:03} BTC", fees / 1000, fees % 1000);
    caption(root, x, BLOCKS_TOP + SIDE + 15.0, &fees, MUTED);
}

fn mined(root: &mut Canvas<'_>, x: f32, block: &Block, crossed: f32, now: Option<u32>) {
    caption(
        root,
        x,
        BLOCKS_TOP - 15.0,
        &format!("{}", block.height),
        TEXT,
    );
    let colors = [
        mix(TO_COME[0], MINED[0], crossed),
        mix(TO_COME[1], MINED[1], crossed),
    ];
    square(root, x, colors, block.median_fee, block.transactions);
    caption(root, x, BLOCKS_TOP + SIDE + 3.0, short(&block.pool), TEXT);
    if let Some(now) = now {
        let age = age(now.saturating_sub(block.time));
        caption(root, x, BLOCKS_TOP + SIDE + 15.0, &age, MUTED);
    }
}

fn fees(root: &mut Canvas<'_>, state: &State) {
    const TOP: f32 = 124.0;
    let back = Rectangle::new()
        .background(PANEL)
        .radius(BorderRadius::all(8.0));
    place(root, MARGIN, TOP, PAGE - 2.0 * MARGIN, 40.0, back);
    let title = root.child().item(area(16.0, TOP + 5.0, 40.0, 14.0));
    bold(title.ui(), "Fees", 12.0, MUTED);
    let unit = root.child().item(area(16.0, TOP + 21.0, 40.0, 12.0));
    text(unit.ui(), "sat/vB", 10.0, MUTED);
    let rates = [
        ("1 hour", state.fees.hour),
        ("30 min", state.fees.half_hour),
        ("next", state.fees.fastest),
    ];
    for (i, (name, fee)) in rates.into_iter().enumerate() {
        let x = 58.0 + 57.0 * i as f32;
        let label = root.child().item(area(x, TOP + 4.0, 57.0, 12.0));
        text_centre(label.ui(), name, 10.0, MUTED);
        let value = root.child().item(area(x, TOP + 16.0, 57.0, 22.0));
        bold_centre(value.ui(), &rate(fee), 18.0, TEXT);
    }
}

/// A line of three texts over a bar.
fn gauge(root: &mut Canvas<'_>, top: f32, words: [(&str, Color); 3], fraction: f32, color: Color) {
    let width = PAGE - 2.0 * MARGIN;
    let title = root.child().item(area(MARGIN, top, 80.0, 14.0));
    bold(title.ui(), words[0].0, 12.0, words[0].1);
    let middle = root.child().item(area(76.0, top, 66.0, 14.0));
    text_right(middle.ui(), words[1].0, 12.0, words[1].1);
    let right = root
        .child()
        .item(area(142.0, top, PAGE - MARGIN - 142.0, 14.0));
    text_right(right.ui(), words[2].0, 12.0, words[2].1);
    let round = BorderRadius::all(3.0);
    let track = Rectangle::new().background(TRACK).radius(round);
    place(root, MARGIN, top + 18.0, width, 6.0, track);
    let filled = root
        .animate(width * fraction.clamp(0.0, 1.0), Spring::new(0.5, 0.0))
        .value();
    if filled >= 1.0 {
        let bar = Rectangle::new().background(color).radius(round);
        place(root, MARGIN, top + 18.0, filled, 6.0, bar);
    }
}

fn mempool(root: &mut Canvas<'_>, state: &State) {
    let info = &state.info;
    let used = info.usage as f32 / info.limit.max(1) as f32;
    let megabytes = format!("{} MB", (info.usage + 500_000) / 1_000_000);
    let transactions = format!("{} tx", grouped(info.transactions));
    let color = match used {
        _ if used < 0.6 => GREEN,
        _ if used < 0.95 => YELLOW,
        _ => RED,
    };
    let words = [
        ("Mempool", MUTED),
        (megabytes.as_str(), TEXT),
        (transactions.as_str(), TEXT),
    ];
    gauge(root, 172.0, words, used, color);
}

fn difficulty(root: &mut Canvas<'_>, state: &State) {
    let adjustment = &state.adjustment;
    // hundredths of a percent
    let change = (adjustment.change * 100.0) as i32;
    let sign = if change < 0 { '-' } else { '+' };
    let change = change.unsigned_abs();
    let change = format!("{sign}{}.{:02}%", change / 100, change % 100);
    let left = format!("{} blocks", grouped(adjustment.blocks_left));
    let words = [
        ("Difficulty", MUTED),
        (change.as_str(), TEXT),
        (left.as_str(), TEXT),
    ];
    gauge(
        root,
        HEIGHT as f32 - 34.0,
        words,
        adjustment.progress / 100.0,
        BLUE,
    );
}

/// A fee rate, two decimals under 10.
fn rate(fee: f32) -> String {
    let hundredths = (fee * 100.0 + 0.5) as u32;
    match hundredths {
        1000.. => format!("{}", (hundredths + 50) / 100),
        _ if hundredths.is_multiple_of(100) => format!("{}", hundredths / 100),
        _ => format!("{}.{:02}", hundredths / 100, hundredths % 100),
    }
}

/// A number, its thousands apart.
fn grouped(value: u32) -> String {
    match value {
        1_000_000.. => format!(
            "{} {:03} {:03}",
            value / 1_000_000,
            value / 1000 % 1000,
            value % 1000
        ),
        1000.. => format!("{} {:03}", value / 1000, value % 1000),
        _ => format!("{value}"),
    }
}

fn age(seconds: u32) -> String {
    match seconds {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        _ => format!("{} h {:02} ago", seconds / 3600, seconds % 3600 / 60),
    }
}

/// A pool's name as a caption holds it: whole words of the first ten characters, or those.
fn short(name: &str) -> &str {
    let Some((end, _)) = name.char_indices().nth(10) else {
        return name;
    };
    let cut = &name[..end];
    cut.rfind(' ').map_or(cut, |space| &cut[..space])
}

// run on the PC, by `screenshots`
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        for (name, shown) in [
            ("AntPool", "AntPool"),
            ("SpiderPool", "SpiderPool"),
            ("Foundry USA", "Foundry"),
            ("Mining Squared", "Mining"),
            ("Averylongname", "Averylongn"),
            ("", ""),
        ] {
            assert_eq!(short(name), shown);
        }
        assert_eq!(
            [0.169, 0.5, 1.0, 1.996, 9.999, 44.25].map(rate),
            ["0.17", "0.50", "1", "2", "10", "44"]
        );
        assert_eq!(
            [7, 1782, 144_726, 1_002_003].map(grouped),
            ["7", "1 782", "144 726", "1 002 003"]
        );
        assert_eq!(
            [59, 60, 3599, 3900].map(age),
            ["just now", "1 min ago", "59 min ago", "1 h 05 ago"]
        );
    }
}
