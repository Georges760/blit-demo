//! What the display shows, drawn with BLIT: four pages under a header (the page, the frame rate),
//! the BOOT button or a timer going from one to the next, their dots at the bottom.
//!
//! - Hello: the title on a gradient, the board, the heap, the uptime.
//! - Motion: a level meter, pulsing dots and a progress bar, a bouncing ball.
//! - Colour: a pointer going round a hue wheel, the colour the RGB LED shows.
//! - Frames: what the frames cost, and the frame times of the last 3.6 seconds.

use alloc::format;

use blit::Sides;
use blit_demo_common::screen::{FrameStats, Ui};
use blit_demo_common::ui::*;
use blit_gui::color::Color;
use blit_gui::rectangle::Rectangle;
use blit_gui::style::{Border, BorderRadius, ConicGradient, GradientStop, LinearGradient};
use blit_gui::text::{HorizontalAlign, Text, TextOptions, TextStyle};
use blit_widget::layout::{Align, Justify, Sizing};
use blit_widget::layout::{flex, rect};

use crate::display::{HEIGHT, WIDTH};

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

/// The page: header, the page's body, its dots.
pub fn page(ui: Ui<'_>, view: &View<'_>) {
    let mut root = ui.layout(flex::column().align(Align::Stretch));
    root.insert(Rectangle::new().background(BACKGROUND));
    header(&mut root, view);
    let body = root
        .child()
        .item(flex::item().grow())
        .layout(flex::column().gap(8.0).align(Align::Stretch))
        .pad(Sides::new().left(8.0).right(8.0).top(4.0));
    match view.page {
        0 => hello(body, view),
        1 => motion(body, view),
        2 => colour(body, view),
        _ => frames(body, view),
    }
    dots(&mut root, PAGES.len(), view.page, 26.0);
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
    let name = PAGES[view.page % PAGES.len()];
    header
        .child()
        .build(|ui: Ui<'_>| bold(ui, name, 14.0, TEXT));
    spacer(&mut header);
    let fps = format!("{} fps", (view.fps + 0.5) as u32);
    header
        .child()
        .build(|ui: Ui<'_>| mono(ui, &fps, 12.0, MUTED));
}

fn hello(mut body: Flex<'_>, view: &View<'_>) {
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
    panel(&mut body, "THIS BOARD", |panel| {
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

fn motion(mut body: Flex<'_>, view: &View<'_>) {
    let t = view.time;
    // a level meter: segments lit from the bottom, solid colours
    const SEGMENTS: usize = 9;
    panel(&mut body, "EQUALIZER", |panel| {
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
    panel(&mut body, "LOADING", |panel| {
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
    panel(&mut body, "BOUNCE", |panel| {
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

fn colour(mut body: Flex<'_>, view: &View<'_>) {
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
    panel(&mut body, "RGB LED", |panel| {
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
        // up from the bottom, near the figure's baseline
        let mut unit = big
            .child()
            .layout(flex::column())
            .pad(Sides::new().bottom(8.0));
        unit.child()
            .build(|ui: Ui<'_>| text(ui, "frames/s", 12.0, MUTED));
    }
    panel(&mut body, "LAST FRAME", |panel| {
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
    panel(&mut body, "FRAME TIMES", |panel| {
        let mut chart = panel
            .child()
            .item(flex::item().height(Sizing::fixed(40.0)))
            .layout(flex::row().gap(1.0).align(Align::End));
        // 40 ms at the top; green at 60 frames a second or more
        for &us in view.history {
            let height = (us as f32 / 40_000.0 * 40.0).clamp(1.0, 40.0);
            let color = if us <= 16_667 { GREEN } else { YELLOW };
            block(&mut chart, 3.0, height, Rectangle::new().background(color));
        }
        drop(chart);
        let presses = format!("{} BOOT presses", view.presses);
        panel
            .child()
            .build(|ui: Ui<'_>| text(ui, &presses, 10.0, MUTED));
    });
}
