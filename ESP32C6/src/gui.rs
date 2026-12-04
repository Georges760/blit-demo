//! What the display shows, drawn with BLIT: four pages under a header, the BOOT button or a
//! timer going from one to the next, their dots at the bottom.
//!
//! - Hello: the title on a gradient, the board, the heap, the uptime.
//! - Motion: a level meter, pulsing dots and a progress bar, a bouncing ball.
//! - Colour: a pointer going round a hue wheel, the colour the RGB LED shows.
//! - Frames: what the frames cost, and the frame times of the last seconds.

use alloc::format;
use alloc::string::String;

use blit::state::Open;
use blit::{AnimationOptions, LogicalRect, Sides, Spring};
use blit_gui::color::Color;
use blit_gui::rectangle::Rectangle;
use blit_gui::style::{Border, BorderRadius, ConicGradient, GradientStop, LinearGradient};
use blit_gui::text::{HorizontalAlign, Text, TextOptions, TextStyle};
use blit_widget::layout::{Align, Justify, Sizing};
use blit_widget::layout::{flex, rect};

use crate::display::{HEIGHT, WIDTH};
use crate::screen::{Context, FrameStats, MONO, Ui};

const BACKGROUND: Color = Color::rgb(0x0D, 0x11, 0x17);
const PANEL: Color = Color::rgb(0x16, 0x1B, 0x22);
const EDGE: Color = Color::rgb(0x30, 0x36, 0x3D);
const TEXT: Color = Color::rgb(0xE6, 0xED, 0xF3);
const MUTED: Color = Color::rgb(0x8B, 0x94, 0x9E);
const ORANGE: Color = Color::rgb(0xF7, 0x93, 0x1A);
const PINK: Color = Color::rgb(0xDB, 0x3A, 0x8C);
const GREEN: Color = Color::rgb(0x3F, 0xB9, 0x50);
const YELLOW: Color = Color::rgb(0xD2, 0x99, 0x22);
const RED: Color = Color::rgb(0xF8, 0x51, 0x49);
const BLUE: Color = Color::rgb(0x58, 0xA6, 0xFF);
const TRACK: Color = Color::rgb(0x26, 0x2C, 0x36);

pub const PAGES: [&str; 4] = ["Hello", "Motion", "Colour", "Frames"];

/// Frame times kept for the Frames page's chart.
pub const HISTORY: usize = 36;

/// Everything the pages show.
pub struct View<'a> {
    pub page: usize,
    /// Since boot, seconds: the animations' clock.
    pub time: f32,
    pub uptime: u64,
    /// Heap used and its size, bytes.
    pub heap: (usize, usize),
    /// The hue the LED shows, degrees.
    pub hue: f32,
    /// The last frame's costs.
    pub stats: FrameStats,
    pub fps: f32,
    /// Frame times, microseconds, oldest first.
    pub history: &'a [u32],
    pub presses: u32,
}

/// A node laid out as a flex column or row, open for children.
type Flex<'a> = blit::Ui<'a, Context, Open<flex::Layout<f32>>>;

/// A node whose children sit at exact rectangles, open for children.
type Canvas<'a> = blit::Ui<'a, Context, Open<rect::Layout>>;

fn sin(x: f32) -> f32 {
    libm::sinf(x)
}

/// Fully saturated colour of `hue` degrees.
pub fn hue_rgb(hue: f32) -> [u8; 3] {
    let h = libm::fmodf(hue, 360.0) / 60.0;
    let h = if h < 0.0 { h + 6.0 } else { h };
    let x = 1.0 - libm::fabsf(libm::fmodf(h, 2.0) - 1.0);
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    let byte = |v: f32| (v * 255.0 + 0.5) as u8;
    [byte(r), byte(g), byte(b)]
}

/// A duration as `4 h 05 min`, `5 min 07 s` or `7 s`.
fn duration(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if h > 0 {
        format!("{h} h {m:02} min")
    } else if m > 0 {
        format!("{m} min {s:02} s")
    } else {
        format!("{s} s")
    }
}

/// Microseconds as milliseconds with a decimal.
fn ms(us: u32) -> String {
    format!("{}.{} ms", us / 1000, us % 1000 / 100)
}

fn text(mut ui: Ui<'_>, s: &str, size: f32, color: Color) {
    ui.insert(Text::new(s).style(TextStyle::new().size(size).color(color)));
}

fn bold(mut ui: Ui<'_>, s: &str, size: f32, color: Color) {
    ui.insert(Text::new(s).style(TextStyle::new().size(size).weight(700).color(color)));
}

fn mono(mut ui: Ui<'_>, s: &str, size: f32, color: Color) {
    ui.insert(Text::new(s).style(TextStyle::new().font(MONO).size(size).color(color)));
}

fn text_right(mut ui: Ui<'_>, s: &str, size: f32, color: Color) {
    ui.insert(
        Text::new(s)
            .style(TextStyle::new().size(size).color(color))
            .options(TextOptions::new().horizontal_align(HorizontalAlign::Right)),
    );
}

/// An empty child taking the room left.
fn spacer(parent: &mut Flex<'_>) {
    parent
        .child()
        .item(flex::item().grow())
        .build(|_: Ui<'_>| {});
}

/// A rectangle of a fixed size.
fn block(parent: &mut Flex<'_>, width: f32, height: f32, rectangle: Rectangle<'_>) {
    parent
        .child()
        .item(
            flex::item()
                .width(Sizing::fixed(width))
                .height(Sizing::fixed(height)),
        )
        .build(|mut ui: Ui<'_>| {
            ui.insert(rectangle);
        });
}

/// A panel: a rounded frame around a column, a title on top.
fn panel(parent: &mut Flex<'_>, title: &str, build: impl FnOnce(&mut Flex<'_>)) {
    let mut panel = parent
        .child()
        .layout(flex::column().gap(6.0).align(Align::Stretch))
        .pad(Sides::new().top(8.0).bottom(10.0).left(10.0).right(10.0));
    panel.insert(
        Rectangle::new()
            .background(PANEL)
            .border(Border::solid(1.0, EDGE))
            .radius(BorderRadius::all(10.0)),
    );
    panel
        .child()
        .build(|ui: Ui<'_>| bold(ui, title, 12.0, MUTED));
    build(&mut panel);
}

/// A label on the left, a value on the right.
fn row(parent: &mut Flex<'_>, label: &str, value: &str) {
    let mut row = parent.child().layout(flex::row().align(Align::Center));
    row.child().build(|ui: Ui<'_>| text(ui, label, 12.0, MUTED));
    spacer(&mut row);
    row.child()
        .build(|ui: Ui<'_>| text_right(ui, value, 12.0, TEXT));
}

/// A bar `width` wide filled to `fraction`.
fn bar(parent: &mut Flex<'_>, width: f32, height: f32, fraction: f32, color: Color) {
    let filled = width * fraction.clamp(0.0, 1.0);
    let mut track = parent
        .child()
        .item(
            flex::item()
                .width(Sizing::fixed(width))
                .height(Sizing::fixed(height)),
        )
        .layout(flex::row());
    track.insert(
        Rectangle::new()
            .background(TRACK)
            .radius(BorderRadius::all(height / 2.0)),
    );
    if filled >= 1.0 {
        block(
            &mut track,
            filled,
            height,
            Rectangle::new()
                .background(color)
                .radius(BorderRadius::all(height / 2.0)),
        );
    }
}

/// The page: header, the page's body, its dots.
pub fn page(ui: Ui<'_>, view: &View<'_>) {
    let mut root = ui.layout(flex::column().align(Align::Stretch));
    root.insert(Rectangle::new().background(BACKGROUND));
    header(&mut root, view);
    let mut body = root
        .child()
        .item(flex::item().grow())
        .layout(flex::column().gap(8.0).align(Align::Stretch))
        .pad(Sides::new().left(8.0).right(8.0).top(4.0));
    match view.page {
        0 => hello(&mut body, view),
        1 => motion(&mut body, view),
        2 => colour(&mut body, view),
        _ => frames(&mut body, view),
    }
    drop(body);
    dots(&mut root, view.page);
}

fn header(root: &mut Flex<'_>, view: &View<'_>) {
    let mut header = root
        .child()
        .item(flex::item().height(Sizing::fixed(34.0)))
        .layout(flex::row().gap(8.0).align(Align::Center))
        .pad(Sides::new().left(10.0).right(10.0));
    header
        .child()
        .build(|ui: Ui<'_>| bold(ui, "BLIT", 18.0, ORANGE));
    spacer(&mut header);
    let name = PAGES[view.page % PAGES.len()];
    header
        .child()
        .build(|ui: Ui<'_>| bold(ui, name, 14.0, TEXT));
}

/// The pages' dots, the current one a pill; the BOOT button goes to the next page.
fn dots(root: &mut Flex<'_>, current: usize) {
    let mut footer = root
        .child()
        .item(flex::item().height(Sizing::fixed(26.0)))
        .layout(
            flex::row()
                .gap(6.0)
                .align(Align::Center)
                .justify(Justify::Center),
        );
    for i in 0..PAGES.len() {
        let mut dot = footer.child();
        let active = i == current;
        let width = dot.animate(
            if active { 22.0 } else { 6.0 },
            Spring::new(0.35, 0.25),
            AnimationOptions::new(),
        );
        dot.item(
            flex::item()
                .width(Sizing::fixed(width))
                .height(Sizing::fixed(6.0)),
        )
        .build(|mut ui: Ui<'_>| {
            ui.insert(
                Rectangle::new()
                    .background(if active { ORANGE } else { EDGE })
                    .radius(BorderRadius::all(3.0)),
            );
        });
    }
}

fn hello(body: &mut Flex<'_>, view: &View<'_>) {
    const STOPS: [GradientStop; 2] = [GradientStop::new(0.0, ORANGE), GradientStop::new(1.0, PINK)];
    {
        let mut hero = body
            .child()
            .item(flex::item().height(Sizing::fixed(104.0)))
            .layout(
                flex::column()
                    .gap(2.0)
                    .align(Align::Center)
                    .justify(Justify::Center),
            );
        hero.insert(
            Rectangle::new()
                .background(LinearGradient::new(&STOPS).angle(45.0))
                .radius(BorderRadius::all(14.0)),
        );
        hero.child()
            .build(|ui: Ui<'_>| bold(ui, "BLIT", 44.0, Color::WHITE));
        hero.child()
            .build(|ui: Ui<'_>| text(ui, "immediate-mode UI", 12.0, Color::WHITE));
    }
    body.child()
        .item(flex::item().height(Sizing::fixed(2.0)))
        .build(|_: Ui<'_>| {});
    panel(body, "THIS BOARD", |panel| {
        row(panel, "Chip", "ESP32-C6");
        row(panel, "CPU", "RISC-V 160 MHz");
        let screen = format!("{WIDTH} x {HEIGHT}");
        row(panel, "Screen", &screen);
        let heap = format!("{} / {} kB", view.heap.0 / 1024, view.heap.1 / 1024);
        row(panel, "Heap", &heap);
        row(panel, "Up", &duration(view.uptime));
    });
    body.child().build(|mut ui: Ui<'_>| {
        ui.insert(
            Text::new("press BOOT for the next page")
                .style(TextStyle::new().size(10.0).color(MUTED))
                .options(TextOptions::new().horizontal_align(HorizontalAlign::Center)),
        );
    });
}

/// `a` to `b` by `t` (0 to 1).
fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = (t.clamp(0.0, 1.0) * 256.0) as u16;
    let channel = |a: u8, b: u8| ((u16::from(a) * (256 - t) + u16::from(b) * t) >> 8) as u8;
    Color::rgb(
        channel(a.red, b.red),
        channel(a.green, b.green),
        channel(a.blue, b.blue),
    )
}

/// A child of a `rect` layout at `x`, `y`, `width` x `height`.
fn place(
    parent: &mut Canvas<'_>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    rectangle: Rectangle<'_>,
) {
    parent
        .child()
        .item(LogicalRect::new(x, y, width, height))
        .build(|mut ui: Ui<'_>| {
            ui.insert(rectangle);
        });
}

fn motion(body: &mut Flex<'_>, view: &View<'_>) {
    let t = view.time;
    // a level meter: segments lit from the bottom, solid colours
    const SEGMENTS: usize = 9;
    panel(body, "EQUALIZER", |panel| {
        let mut bars = panel
            .child()
            .layout(flex::row().gap(2.0).justify(Justify::Center));
        for i in 0..10 {
            let f = i as f32;
            let level = 0.5
                + 0.3 * sin(t * (2.1 + 0.37 * f) + f * 1.3)
                + 0.2 * sin(t * (5.3 - 0.21 * f) + f * 0.7);
            let lit = (level.clamp(0.0, 1.0) * SEGMENTS as f32 + 0.5) as usize;
            let mut column = bars.child().layout(flex::column().gap(2.0));
            for segment in (0..SEGMENTS).rev() {
                let color = match segment {
                    _ if segment >= lit => TRACK,
                    0..=5 => GREEN,
                    6 | 7 => YELLOW,
                    _ => RED,
                };
                block(&mut column, 11.0, 5.0, Rectangle::new().background(color));
            }
        }
    });
    panel(body, "LOADING", |panel| {
        let mut line = panel
            .child()
            .layout(flex::row().gap(6.0).align(Align::Center));
        // three dots, a pulse running through them
        for k in 0..3 {
            let phase = libm::fmodf(t * 1.6 - k as f32 * 0.18 + 10.0, 1.0);
            let rise = 1.0 - libm::fabsf(phase * 2.0 - 1.0);
            let pulse = rise * rise;
            block(
                &mut line,
                10.0,
                10.0,
                Rectangle::new()
                    .background(mix(EDGE, BLUE, pulse))
                    .radius(BorderRadius::all(5.0)),
            );
        }
        line.child()
            .item(flex::item().width(Sizing::fixed(4.0)))
            .build(|_: Ui<'_>| {});
        let mut right = line
            .child()
            .item(flex::item().width(Sizing::grow()))
            .layout(flex::column().gap(5.0).align(Align::Stretch));
        let progress = libm::fmodf(t / 4.0, 1.0);
        let percent = format!("{} %", (progress * 100.0) as u32);
        {
            let mut label = right.child().layout(flex::row());
            label
                .child()
                .build(|ui: Ui<'_>| text(ui, "Assets", 12.0, TEXT));
            spacer(&mut label);
            label
                .child()
                .build(|ui: Ui<'_>| mono(ui, &percent, 12.0, MUTED));
        }
        bar(&mut right, 80.0, 8.0, progress, BLUE);
    });
    panel(body, "BOUNCE", |panel| {
        let track = WIDTH as f32 - 16.0 - 20.0;
        let ball = 18.0;
        // whole pixels: an edge between two pixels redraws both every frame
        let x = libm::roundf((track - ball) * libm::fabsf(sin(t * 1.7)));
        let mut lane = panel
            .child()
            .item(flex::item().height(Sizing::fixed(ball)))
            .layout(flex::row().align(Align::Center));
        lane.insert(
            Rectangle::new()
                .background(TRACK)
                .radius(BorderRadius::all(ball / 2.0)),
        );
        lane.child()
            .item(flex::item().width(Sizing::fixed(x)))
            .build(|_: Ui<'_>| {});
        block(
            &mut lane,
            ball,
            ball,
            Rectangle::new()
                .background(ORANGE)
                .radius(BorderRadius::all(ball / 2.0)),
        );
    });
}

fn colour(body: &mut Flex<'_>, view: &View<'_>) {
    const WHEEL: [GradientStop; 7] = [
        GradientStop::new(0.0, Color::rgb(255, 0, 0)),
        GradientStop::new(1.0 / 6.0, Color::rgb(255, 255, 0)),
        GradientStop::new(2.0 / 6.0, Color::rgb(0, 255, 0)),
        GradientStop::new(3.0 / 6.0, Color::rgb(0, 255, 255)),
        GradientStop::new(4.0 / 6.0, Color::rgb(0, 0, 255)),
        GradientStop::new(5.0 / 6.0, Color::rgb(255, 0, 255)),
        GradientStop::new(1.0, Color::rgb(255, 0, 0)),
    ];
    const SIZE: f32 = 120.0;
    const HOLE: f32 = 76.0;
    const POINTER: f32 = 14.0;
    let [r, g, b] = hue_rgb(view.hue);
    {
        let mut centre = body.child().layout(flex::row().justify(Justify::Center));
        // only the pointer moves over the wheel: a gradient is costly to redraw, without an FPU
        let mut wheel = centre
            .child()
            .item(
                flex::item()
                    .width(Sizing::fixed(SIZE))
                    .height(Sizing::fixed(SIZE)),
            )
            .layout(rect::new());
        // a sweep from red, pointing right, clockwise
        place(
            &mut wheel,
            0.0,
            0.0,
            SIZE,
            SIZE,
            Rectangle::new()
                .background(ConicGradient::new(&WHEEL))
                .radius(BorderRadius::all(SIZE / 2.0)),
        );
        let inset = (SIZE - HOLE) / 2.0;
        place(
            &mut wheel,
            inset,
            inset,
            HOLE,
            HOLE,
            Rectangle::new()
                .background(BACKGROUND)
                .radius(BorderRadius::all(HOLE / 2.0)),
        );
        // the pointer on the ring at the hue, on whole pixels
        let angle = view.hue * (core::f32::consts::PI / 180.0);
        let radius = (SIZE + HOLE) / 4.0;
        let x = libm::roundf(SIZE / 2.0 + radius * libm::cosf(angle) - POINTER / 2.0);
        let y = libm::roundf(SIZE / 2.0 + radius * sin(angle) - POINTER / 2.0);
        place(
            &mut wheel,
            x,
            y,
            POINTER,
            POINTER,
            Rectangle::new()
                .background(Color::WHITE)
                .border(Border::solid(2.0, BACKGROUND))
                .radius(BorderRadius::all(POINTER / 2.0)),
        );
    }
    panel(body, "RGB LED", |panel| {
        let mut line = panel
            .child()
            .layout(flex::row().gap(10.0).align(Align::Center));
        block(
            &mut line,
            40.0,
            40.0,
            Rectangle::new()
                .background(Color::rgb(r, g, b))
                .border(Border::solid(1.0, EDGE))
                .radius(BorderRadius::all(8.0)),
        );
        let mut right = line
            .child()
            .item(flex::item().width(Sizing::grow()))
            .layout(flex::column().gap(4.0).align(Align::Stretch));
        {
            let mut values = right.child().layout(flex::row().align(Align::Center));
            let hex = format!("#{r:02X}{g:02X}{b:02X}");
            values
                .child()
                .build(|ui: Ui<'_>| mono(ui, &hex, 12.0, TEXT));
            spacer(&mut values);
            let hue = format!("hue {}", view.hue as u32 % 360);
            values
                .child()
                .build(|ui: Ui<'_>| text(ui, &hue, 10.0, MUTED));
        }
        // the panel's inner width less the swatch and the gap
        let width = WIDTH as f32 - 16.0 - 20.0 - 50.0;
        for (value, color) in [(r, RED), (g, GREEN), (b, BLUE)] {
            bar(&mut right, width, 5.0, f32::from(value) / 255.0, color);
        }
    });
}

fn frames(body: &mut Flex<'_>, view: &View<'_>) {
    let stats = view.stats;
    {
        let mut big = body.child().layout(
            flex::row()
                .gap(6.0)
                .align(Align::End)
                .justify(Justify::Center),
        );
        let fps = format!("{}", (view.fps + 0.5) as u32);
        big.child().build(|ui: Ui<'_>| bold(ui, &fps, 44.0, ORANGE));
        // up from the bottom, near the figure's baseline
        let mut unit = big
            .child()
            .layout(flex::column())
            .pad(Sides::new().bottom(8.0));
        unit.child()
            .build(|ui: Ui<'_>| text(ui, "frames/s", 12.0, MUTED));
    }
    panel(body, "LAST FRAME", |panel| {
        row(panel, "Render", &ms(stats.render_us));
        row(panel, "Send", &ms(stats.send_us));
        let screen = (WIDTH * HEIGHT) as u32;
        let pixels = format!("{} %", stats.pixels * 100 / screen);
        row(panel, "Pixels sent", &pixels);
        bar(
            panel,
            WIDTH as f32 - 16.0 - 20.0,
            6.0,
            stats.pixels as f32 / screen as f32,
            ORANGE,
        );
    });
    panel(body, "FRAME TIMES", |panel| {
        let mut chart = panel
            .child()
            .item(flex::item().height(Sizing::fixed(40.0)))
            .layout(flex::row().gap(1.0).align(Align::End));
        // 50 ms at the top
        for &us in view.history {
            let height = (us as f32 / 50_000.0 * 40.0).clamp(1.0, 40.0);
            let color = if us < 33_334 { GREEN } else { YELLOW };
            block(&mut chart, 3.0, height, Rectangle::new().background(color));
        }
        drop(chart);
        let presses = format!("{} BOOT presses", view.presses);
        panel
            .child()
            .build(|ui: Ui<'_>| text(ui, &presses, 10.0, MUTED));
    });
}
