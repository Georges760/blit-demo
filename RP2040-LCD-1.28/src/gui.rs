//! What the round display shows, drawn with BLIT: five pages, their title on top, their dots and
//! the frame rate at the bottom, everything inside the circle.
//!
//! - Hello: the title on a gradient, the board, the heap, the battery, the uptime.
//! - Level: a bubble the accelerometer moves, green inside the ring.
//! - Compass: a card the gyroscope turns under a fixed pointer, the heading in its middle.
//! - Sensors: the accelerometer and the gyroscope, axis by axis.
//! - Frames: what the frames cost, and the frame times of the last three seconds.

use alloc::format;

use blit::{LogicalRect, Sides};
use blit_demo_common::screen::{FrameStats, Ui};
use blit_demo_common::ui::*;
use blit_gui::color::Color;
use blit_gui::rectangle::Rectangle;
use blit_gui::style::{Border, BorderRadius, GradientStop, LinearGradient};
use blit_gui::text::{HorizontalAlign, Text, TextOptions, TextStyle};
use blit_widget::layout::{Align, Justify, Sizing};
use blit_widget::layout::{flex, rect};

pub const PAGES: [&str; 5] = ["Hello", "Level", "Compass", "Sensors", "Frames"];
const TITLES: [&str; 5] = ["HELLO", "LEVEL", "COMPASS", "SENSORS", "FRAMES"];

/// Frame times kept for the Frames page's chart.
pub const HISTORY: usize = 30;

/// What the IMU measured last.
#[derive(Clone, Copy)]
pub struct Motion {
    pub present: bool,
    /// Smoothed, g.
    pub accel: [f32; 3],
    /// Less its offset at rest, degrees per second.
    pub gyro: [f32; 3],
    /// Degrees clockwise, from the heading at start.
    pub heading: f32,
    /// °C.
    pub temperature: f32,
}

impl Motion {
    pub const NONE: Self = Self {
        present: false,
        accel: [0.0, 0.0, 1.0],
        gyro: [0.0; 3],
        heading: 0.0,
        temperature: 0.0,
    };
}

/// Everything the pages show.
pub struct View<'a> {
    pub page: usize,
    pub uptime: u64,
    /// Heap used and its size, bytes.
    pub heap: (usize, usize),
    /// The battery (the charger's output without one), volts.
    pub battery: f32,
    pub motion: Motion,
    /// The last frame's costs.
    pub stats: FrameStats,
    pub fps: f32,
    /// Frame times, microseconds, oldest first.
    pub history: &'a [u32],
}

/// The dials' size.
const DIAL: f32 = 164.0;
/// The panels' and rows' width.
const COLUMN: f32 = 156.0;

/// Text centred in its area, bold from `weight` 600.
fn centred(mut ui: Ui<'_>, s: &str, size: f32, weight: u16, color: Color) {
    ui.insert(
        Text::new(s)
            .style(TextStyle::new().size(size).weight(weight).color(color))
            .options(TextOptions::new().horizontal_align(HorizontalAlign::Center)),
    );
}

/// Text centred on `x`, `y` of a `rect` layout.
fn label_at(
    canvas: &mut Canvas<'_>,
    x: f32,
    y: f32,
    s: &str,
    size: f32,
    weight: u16,
    color: Color,
) {
    canvas
        .child()
        .item(LogicalRect::new(
            x - 60.0,
            y - size * 0.6,
            120.0,
            size * 1.3,
        ))
        .build(|ui: Ui<'_>| centred(ui, s, size, weight, color));
}

/// A disc of `size` filling a `rect` layout of that size.
fn dial(canvas: &mut Canvas<'_>, size: f32) {
    place(
        canvas,
        0.0,
        0.0,
        size,
        size,
        Rectangle::new()
            .background(PANEL)
            .border(Border::solid(1.0, EDGE))
            .radius(BorderRadius::all(size / 2.0)),
    );
}

/// A bar `width` wide filled from its middle to `value` of `range` either way.
fn bipolar(parent: &mut Flex<'_>, width: f32, value: f32, range: f32, color: Color) {
    let half = width / 2.0;
    let length = libm::roundf((value / range).clamp(-1.0, 1.0) * half);
    let mut track = parent
        .child()
        .item(
            flex::item()
                .width(Sizing::fixed(width))
                .height(Sizing::fixed(6.0)),
        )
        .layout(flex::row());
    track.insert(
        Rectangle::new()
            .background(TRACK)
            .radius(BorderRadius::all(3.0)),
    );
    let (start, length) = if length >= 0.0 {
        (half, length)
    } else {
        (half + length, -length)
    };
    gap(&mut track, start, 6.0);
    if length >= 1.0 {
        block(
            &mut track,
            length,
            6.0,
            Rectangle::new()
                .background(color)
                .radius(BorderRadius::all(3.0)),
        );
    }
}

/// The page: its title, its body, its dots.
pub fn page(ui: Ui<'_>, view: &View<'_>) {
    let mut root = ui
        .layout(flex::column().gap(4.0).align(Align::Center))
        .pad(Sides::new().top(16.0).bottom(6.0));
    root.insert(Rectangle::new().background(BACKGROUND));
    let title = TITLES[view.page % TITLES.len()];
    root.child()
        .build(|ui: Ui<'_>| bold(ui, title, 12.0, MUTED));
    let body = root
        .child()
        .item(flex::item().height(Sizing::grow()))
        .layout(
            flex::column()
                .gap(6.0)
                .align(Align::Center)
                .justify(Justify::Center),
        );
    match view.page {
        0 => hello(body, view),
        1 => level(body, view),
        2 => compass(body, view),
        3 => sensors(body, view),
        _ => frames(body, view),
    }
    dots(&mut root, PAGES.len(), view.page, 14.0);
    let fps = format!("{} fps", (view.fps + 0.5) as u32);
    root.child().build(|ui: Ui<'_>| mono(ui, &fps, 10.0, MUTED));
}

fn hello(mut body: Flex<'_>, view: &View<'_>) {
    const STOPS: [GradientStop; 2] = [GradientStop::new(0.0, ORANGE), GradientStop::new(1.0, PINK)];
    {
        let mut hero = body
            .child()
            .item(
                flex::item()
                    .width(Sizing::fixed(150.0))
                    .height(Sizing::fixed(58.0)),
            )
            .layout(flex::column().align(Align::Center).justify(Justify::Center));
        hero.insert(
            Rectangle::new()
                .background(LinearGradient::new(&STOPS).angle(45.0))
                .radius(BorderRadius::all(29.0)),
        );
        hero.child()
            .build(|ui: Ui<'_>| bold(ui, "BLIT", 44.0, Color::WHITE));
    }
    body.child()
        .build(|ui: Ui<'_>| text(ui, "immediate-mode UI", 12.0, MUTED));
    let mut rows = body
        .child()
        .item(flex::item().width(Sizing::fixed(COLUMN)))
        .layout(flex::column().gap(1.0).align(Align::Stretch));
    row(&mut rows, "CPU", "Cortex-M0+ 125 MHz");
    let heap = format!("{} / {} kB", view.heap.0 / 1024, view.heap.1 / 1024);
    row(&mut rows, "Heap", &heap);
    let battery = format!("{:.2} V", view.battery);
    row(&mut rows, "Battery", &battery);
    row(&mut rows, "Up", &duration(view.uptime));
}

fn level(mut body: Flex<'_>, view: &View<'_>) {
    const BUBBLE: f32 = 28.0;
    const TARGET: f32 = 40.0;
    let motion = view.motion;
    let centre = DIAL / 2.0;
    let mut canvas = body
        .child()
        .item(
            flex::item()
                .width(Sizing::fixed(DIAL))
                .height(Sizing::fixed(DIAL)),
        )
        .layout(rect::new());
    dial(&mut canvas, DIAL);
    let line = Rectangle::new().background(EDGE);
    place(&mut canvas, 10.0, centre, DIAL - 20.0, 1.0, line);
    place(&mut canvas, centre, 10.0, 1.0, DIAL - 20.0, line);
    place(
        &mut canvas,
        centre - TARGET / 2.0,
        centre - TARGET / 2.0,
        TARGET,
        TARGET,
        Rectangle::new()
            .border(Border::solid(2.0, MUTED))
            .radius(BorderRadius::all(TARGET / 2.0)),
    );
    if !motion.present {
        label_at(&mut canvas, centre, centre + 40.0, "no IMU", 12.0, 400, RED);
        return;
    }
    let [ax, ay, az] = motion.accel;
    // the bubble goes to the high side: half a g (30°) reaches the rim
    let reach = centre - BUBBLE / 2.0 - 4.0;
    let (mut dx, mut dy) = (ax / 0.5 * reach, -ay / 0.5 * reach);
    let distance = libm::sqrtf(dx * dx + dy * dy);
    if distance > reach {
        dx *= reach / distance;
        dy *= reach / distance;
    }
    let flat = distance <= (TARGET - BUBBLE) / 2.0;
    place(
        &mut canvas,
        libm::roundf(centre + dx - BUBBLE / 2.0),
        libm::roundf(centre + dy - BUBBLE / 2.0),
        BUBBLE,
        BUBBLE,
        Rectangle::new()
            .background(if flat { GREEN } else { ORANGE })
            .radius(BorderRadius::all(BUBBLE / 2.0)),
    );
    let degrees = |a: f32| libm::atan2f(a, az) * (180.0 / core::f32::consts::PI);
    let tilt = format!("{:+.1}°  {:+.1}°", degrees(ax), degrees(ay));
    label_at(&mut canvas, centre, DIAL - 28.0, &tilt, 12.0, 400, TEXT);
}

fn compass(mut body: Flex<'_>, view: &View<'_>) {
    let motion = view.motion;
    let centre = DIAL / 2.0;
    let mut canvas = body
        .child()
        .item(
            flex::item()
                .width(Sizing::fixed(DIAL))
                .height(Sizing::fixed(DIAL)),
        )
        .layout(rect::new());
    dial(&mut canvas, DIAL);
    // the fixed pointer, on top
    place(
        &mut canvas,
        centre - 2.0,
        3.0,
        4.0,
        12.0,
        Rectangle::new()
            .background(ORANGE)
            .radius(BorderRadius::all(2.0)),
    );
    if !motion.present {
        label_at(&mut canvas, centre, centre, "no IMU", 12.0, 400, RED);
        return;
    }
    // a bearing's place on the card, turned by the heading: clockwise from the top
    let at = |bearing: f32, radius: f32| {
        let angle = (bearing - motion.heading) * (core::f32::consts::PI / 180.0);
        (
            libm::roundf(centre + radius * sin(angle)),
            libm::roundf(centre - radius * cos(angle)),
        )
    };
    for tick in 0..12 {
        if tick % 3 == 0 {
            continue;
        }
        let (x, y) = at(tick as f32 * 30.0, centre - 14.0);
        place(
            &mut canvas,
            x - 2.0,
            y - 2.0,
            4.0,
            4.0,
            Rectangle::new()
                .background(MUTED)
                .radius(BorderRadius::all(2.0)),
        );
    }
    for (bearing, name) in [(0.0, "N"), (90.0, "E"), (180.0, "S"), (270.0, "W")] {
        let (x, y) = at(bearing, centre - 16.0);
        let color = if name == "N" { ORANGE } else { TEXT };
        label_at(&mut canvas, x, y, name, 14.0, 700, color);
    }
    let heading = format!("{}°", libm::roundf(motion.heading) as u32 % 360);
    label_at(&mut canvas, centre, centre - 4.0, &heading, 24.0, 700, TEXT);
    let rate = format!("{:+.0} °/s", -motion.gyro[2]);
    label_at(&mut canvas, centre, centre + 20.0, &rate, 10.0, 400, MUTED);
}

fn sensors(mut body: Flex<'_>, view: &View<'_>) {
    let motion = view.motion;
    if !motion.present {
        body.child()
            .build(|ui: Ui<'_>| text(ui, "no IMU on I2C1", 12.0, RED));
        return;
    }
    let width = COLUMN - 16.0;
    let axes = |panel: &mut Flex<'_>, values: [f32; 3], range: f32, digits: usize| {
        for (name, value, color) in [
            ("X", values[0], RED),
            ("Y", values[1], GREEN),
            ("Z", values[2], BLUE),
        ] {
            let mut line = panel
                .child()
                .layout(flex::row().gap(6.0).align(Align::Center));
            line.child().build(|ui: Ui<'_>| bold(ui, name, 12.0, color));
            bipolar(&mut line, width - 64.0, value, range, color);
            // what rounds to zero shows as zero, without a sign
            let half = 0.5 / [1.0, 10.0, 100.0][digits.min(2)];
            let value = if value.abs() < half { 0.0 } else { value };
            let value = format!("{value:+.digits$}");
            line.child()
                .item(flex::item().width(Sizing::fixed(40.0)))
                .build(|ui: Ui<'_>| text_right(ui, &value, 12.0, TEXT));
        }
    };
    let mut column = body
        .child()
        .item(flex::item().width(Sizing::fixed(COLUMN)))
        .layout(flex::column().gap(4.0).align(Align::Stretch));
    let temperature = format!("{:.1} °C", motion.temperature);
    tight_panel(&mut column, "ACCELERATION, g", "", |panel| {
        axes(panel, motion.accel, 1.5, 2)
    });
    tight_panel(&mut column, "ROTATION, °/s", &temperature, |panel| {
        axes(panel, motion.gyro, 250.0, 0)
    });
}

/// A panel for the round screen, tighter than the square ones: its title on the left, `aside` on
/// the right.
fn tight_panel(parent: &mut Flex<'_>, title: &str, aside: &str, build: impl FnOnce(&mut Flex<'_>)) {
    let mut panel = parent
        .child()
        .layout(flex::column().gap(3.0).align(Align::Stretch))
        .pad(Sides::new().top(5.0).bottom(6.0).left(8.0).right(8.0));
    panel.insert(
        Rectangle::new()
            .background(PANEL)
            .border(Border::solid(1.0, EDGE))
            .radius(BorderRadius::all(10.0)),
    );
    {
        let mut head = panel.child().layout(flex::row().align(Align::Center));
        head.child()
            .build(|ui: Ui<'_>| bold(ui, title, 10.0, MUTED));
        spacer(&mut head);
        head.child()
            .build(|ui: Ui<'_>| text_right(ui, aside, 10.0, MUTED));
    }
    build(&mut panel);
}

fn frames(mut body: Flex<'_>, view: &View<'_>) {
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
        let mut unit = big
            .child()
            .layout(flex::column())
            .pad(Sides::new().bottom(8.0));
        unit.child()
            .build(|ui: Ui<'_>| text(ui, "frames/s", 12.0, MUTED));
    }
    {
        let mut rows = body
            .child()
            .item(flex::item().width(Sizing::fixed(COLUMN)))
            .layout(flex::column().gap(1.0).align(Align::Stretch));
        row(&mut rows, "Render", &ms(stats.render_us));
        row(&mut rows, "Send", &ms(stats.send_us));
        let screen = (crate::display::WIDTH * crate::display::HEIGHT) as u32;
        let pixels = format!("{} %", stats.pixels * 100 / screen);
        row(&mut rows, "Pixels sent", &pixels);
    }
    let mut chart = body
        .child()
        .item(flex::item().height(Sizing::fixed(32.0)))
        .layout(flex::row().gap(1.0).align(Align::End));
    // 40 ms at the top; green at 60 frames a second or more
    for &us in view.history {
        let height = (us as f32 / 40_000.0 * 32.0).clamp(1.0, 32.0);
        let color = if us <= 16_667 { GREEN } else { YELLOW };
        block(&mut chart, 4.0, height, Rectangle::new().background(color));
    }
}
