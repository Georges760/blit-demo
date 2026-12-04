//! The pages' colours and widgets: texts, fixed blocks, panels, bars, the pages' dots.

use alloc::format;
use alloc::string::String;

use blit::state::Open;
use blit::{AnimationOptions, LogicalRect, Sides, Spring};
use blit_gui::color::Color;
use blit_gui::rectangle::Rectangle;
use blit_gui::style::{Border, BorderRadius};
use blit_gui::text::{HorizontalAlign, Text, TextOptions, TextStyle};
use blit_widget::layout::{Align, Justify, Sizing};
use blit_widget::layout::{flex, rect};

use crate::screen::{Context, MONO, Ui};

pub const BACKGROUND: Color = Color::rgb(0x0D, 0x11, 0x17);
pub const PANEL: Color = Color::rgb(0x16, 0x1B, 0x22);
pub const EDGE: Color = Color::rgb(0x30, 0x36, 0x3D);
pub const TEXT: Color = Color::rgb(0xE6, 0xED, 0xF3);
pub const MUTED: Color = Color::rgb(0x8B, 0x94, 0x9E);
pub const ORANGE: Color = Color::rgb(0xF7, 0x93, 0x1A);
pub const PINK: Color = Color::rgb(0xDB, 0x3A, 0x8C);
pub const GREEN: Color = Color::rgb(0x3F, 0xB9, 0x50);
pub const YELLOW: Color = Color::rgb(0xD2, 0x99, 0x22);
pub const RED: Color = Color::rgb(0xF8, 0x51, 0x49);
pub const BLUE: Color = Color::rgb(0x58, 0xA6, 0xFF);
pub const TRACK: Color = Color::rgb(0x26, 0x2C, 0x36);

/// A node laid out as a flex column or row, open for children.
pub type Flex<'a> = blit::Ui<'a, Context, Open<flex::Layout<f32>>>;

/// A node whose children sit at exact rectangles, open for children.
pub type Canvas<'a> = blit::Ui<'a, Context, Open<rect::Layout>>;

pub fn sin(x: f32) -> f32 {
    libm::sinf(x)
}

pub fn cos(x: f32) -> f32 {
    libm::cosf(x)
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

/// `a` to `b` by `t` (0 to 1).
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = (t.clamp(0.0, 1.0) * 256.0) as u16;
    let channel = |a: u8, b: u8| ((u16::from(a) * (256 - t) + u16::from(b) * t) >> 8) as u8;
    Color::rgb(
        channel(a.red, b.red),
        channel(a.green, b.green),
        channel(a.blue, b.blue),
    )
}

/// A duration as `4 h 05 min`, `5 min 07 s` or `7 s`.
pub fn duration(seconds: u64) -> String {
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
pub fn ms(us: u32) -> String {
    format!("{}.{} ms", us / 1000, us % 1000 / 100)
}

pub fn text(mut ui: Ui<'_>, s: &str, size: f32, color: Color) {
    ui.insert(Text::new(s).style(TextStyle::new().size(size).color(color)));
}

pub fn bold(mut ui: Ui<'_>, s: &str, size: f32, color: Color) {
    ui.insert(Text::new(s).style(TextStyle::new().size(size).weight(700).color(color)));
}

pub fn mono(mut ui: Ui<'_>, s: &str, size: f32, color: Color) {
    ui.insert(Text::new(s).style(TextStyle::new().font(MONO).size(size).color(color)));
}

pub fn text_right(mut ui: Ui<'_>, s: &str, size: f32, color: Color) {
    ui.insert(
        Text::new(s)
            .style(TextStyle::new().size(size).color(color))
            .options(TextOptions::new().horizontal_align(HorizontalAlign::Right)),
    );
}

pub fn text_centre(mut ui: Ui<'_>, s: &str, size: f32, color: Color) {
    ui.insert(
        Text::new(s)
            .style(TextStyle::new().size(size).color(color))
            .options(TextOptions::new().horizontal_align(HorizontalAlign::Center)),
    );
}

/// An empty child taking the room left.
pub fn spacer(parent: &mut Flex<'_>) {
    parent
        .child()
        .item(flex::item().grow())
        .build(|_: Ui<'_>| {});
}

/// An empty child of a fixed size.
pub fn gap(parent: &mut Flex<'_>, width: f32, height: f32) {
    parent
        .child()
        .item(
            flex::item()
                .width(Sizing::fixed(width))
                .height(Sizing::fixed(height)),
        )
        .build(|_: Ui<'_>| {});
}

/// A rectangle of a fixed size.
pub fn block(parent: &mut Flex<'_>, width: f32, height: f32, rectangle: Rectangle<'_>) {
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

/// A child of a `rect` layout at `x`, `y`, `width` x `height`.
pub fn place(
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

/// A panel: a rounded frame around a column, a title on top.
pub fn panel(parent: &mut Flex<'_>, title: &str, build: impl FnOnce(&mut Flex<'_>)) {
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
pub fn row(parent: &mut Flex<'_>, label: &str, value: &str) {
    let mut row = parent.child().layout(flex::row().align(Align::Center));
    row.child().build(|ui: Ui<'_>| text(ui, label, 12.0, MUTED));
    spacer(&mut row);
    row.child()
        .build(|ui: Ui<'_>| text_right(ui, value, 12.0, TEXT));
}

/// A bar `width` wide filled to `fraction`.
pub fn bar(parent: &mut Flex<'_>, width: f32, height: f32, fraction: f32, color: Color) {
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

/// The pages' dots, `count` of them, the current one a pill growing on a spring.
pub fn dots(parent: &mut Flex<'_>, count: usize, current: usize, height: f32) {
    let mut footer = parent
        .child()
        .item(flex::item().height(Sizing::fixed(height)))
        .layout(
            flex::row()
                .gap(6.0)
                .align(Align::Center)
                .justify(Justify::Center),
        );
    for i in 0..count {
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
