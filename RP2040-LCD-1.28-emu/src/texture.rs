//! The board's faces as textures, square, ±`EXTENT` board radii across, the board's centre in
//! their middle: the front with the panel's window, the rear photographed (or drawn in flat
//! colours), its outline in its alpha; and the front with the panel's picture in its window.

use crate::panel::SIZE;
use crate::render::Texture;

/// The textures' side, pixels.
pub const SIDE: usize = 750;
/// The textures' half side, in board radii (18.25 mm): room for the USB-C's tab.
pub const EXTENT: f32 = 1.25;
/// The panel's window: its radius over the board's (a 32.4 mm active area, 18.25 mm radius).
pub const WINDOW: f32 = 16.2 / 18.25;

fn square(side: usize, mut paint: impl FnMut(f32, f32) -> [u8; 4]) -> Texture {
    let mut t = Texture::new(side, side);
    for y in 0..side {
        for x in 0..side {
            // board radii, right and up
            let fx = ((x as f32 + 0.5) / side as f32 * 2.0 - 1.0) * EXTENT;
            let fy = (1.0 - (y as f32 + 0.5) / side as f32 * 2.0) * EXTENT;
            let i = (y * side + x) * 4;
            t.rgba[i..i + 4].copy_from_slice(&paint(fx, fy));
        }
    }
    t
}

fn inside(x: f32, y: f32, (cx, cy, w, h): (f32, f32, f32, f32)) -> bool {
    (x - cx).abs() <= w / 2.0 && (y - cy).abs() <= h / 2.0
}

/// The PCB's blue, at its edge.
pub const PCB: [u8; 4] = [26, 90, 154, 255];

/// The LCD's glass: black, the panel's window a deeper black.
pub fn glass() -> Texture {
    square(SIDE, |x, y| {
        if (x * x + y * y).sqrt() > WINDOW {
            [16, 17, 20, 255]
        } else {
            [6, 6, 8, 255]
        }
    })
}

/// The PCB's front, seen around the LCD in the USB-C's tab: its blue, the black ledge where the
/// glass's flex is bonded, the flex's gold below it.
pub fn pcb_front() -> Texture {
    square(SIDE, |x, y| {
        if inside(x, y, (0.0, -1.0, 0.64, 0.14)) {
            [10, 10, 12, 255]
        } else if inside(x, y, (0.0, -1.1, 0.58, 0.06)) {
            [176, 128, 52, 255]
        } else {
            PCB
        }
    })
}

/// The rear drawn: a disc, the RP2040 in its middle, its flash, the IMU, the USB-C connector at the
/// bottom, the pads around.
pub fn back() -> Texture {
    // centre x, centre y, width, height, all in board radii, with their colours
    let parts: [((f32, f32, f32, f32), [u8; 4]); 5] = [
        ((0.0, 0.05, 0.36, 0.36), [34, 34, 36, 255]),
        ((-0.42, 0.25, 0.26, 0.2), [30, 30, 32, 255]),
        ((0.38, 0.3, 0.13, 0.11), [40, 40, 44, 255]),
        ((0.0, -0.78, 0.46, 0.2), [176, 180, 186, 255]),
        ((0.42, -0.25, 0.22, 0.14), [44, 44, 48, 255]),
    ];
    square(SIDE, |x, y| {
        let r = (x * x + y * y).sqrt();
        if r > 1.0 {
            return [PCB[0], PCB[1], PCB[2], 0];
        }
        for (rect, color) in parts {
            if inside(x, y, rect) {
                return color;
            }
        }
        // gold pads near the edge, every 30°
        let a = y.atan2(x).to_degrees().rem_euclid(30.0);
        if (0.86..0.95).contains(&r) && (12.0..18.0).contains(&a) {
            return [196, 160, 72, 255];
        }
        PCB
    })
}

/// `base` with `picture` (the panel's, `SIZE` x `SIZE` RGBA) in its window, dimmed to the glass's
/// black without the backlight.
pub fn with_picture(base: &Texture, picture: &[u8], backlight: bool) -> Texture {
    let mut t = base.clone();
    let side = t.width as f32;
    for y in 0..t.height {
        for x in 0..t.width {
            // board radii, right and down
            let fx = ((x as f32 + 0.5) / side * 2.0 - 1.0) * EXTENT;
            let fy = ((y as f32 + 0.5) / side * 2.0 - 1.0) * EXTENT;
            if fx * fx + fy * fy > WINDOW * WINDOW {
                continue;
            }
            let px = (((fx / WINDOW + 1.0) / 2.0) * SIZE as f32).clamp(0.0, SIZE as f32 - 1.0);
            let py = (((fy / WINDOW + 1.0) / 2.0) * SIZE as f32).clamp(0.0, SIZE as f32 - 1.0);
            let s = (py as usize * SIZE + px as usize) * 4;
            let o = (y * t.width + x) * 4;
            for c in 0..3 {
                let v = if backlight { picture[s + c] } else { 0 };
                // the glass's own black under the picture
                t.rgba[o + c] = v.max(6);
            }
        }
    }
    t
}

/// The rear's photograph: square, ±`EXTENT` board radii across, the board's outline in its alpha,
/// the USB-C's tab to the right.
pub const REAR_PNG: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/rear.png");

/// A face from a PNG file.
pub fn from_png(path: &str) -> Result<Texture, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| format!("{path}: {e}"))?;
    let mut rgba = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader
        .next_frame(&mut rgba)
        .map_err(|e| format!("{path}: {e}"))?;
    rgba.truncate(info.buffer_size());
    let (width, height) = (info.width as usize, info.height as usize);
    if info.color_type != png::ColorType::Rgba || rgba.len() != width * height * 4 {
        return Err(format!("{path}: not RGBA after decoding"));
    }
    Ok(Texture {
        width,
        height,
        rgba,
    })
}

/// The rear: its photograph if there is one (square), drawn otherwise. The photograph has the USB-C
/// to its right; on the board it is at the bottom, under the screen's bottom (the IMU's
/// silkscreened axes, X toward the USB-C, as the firmware reads them), so it turns a quarter turn
/// clockwise.
pub fn rear() -> Texture {
    match from_png(REAR_PNG).and_then(|t| {
        (t.width == t.height)
            .then_some(t)
            .ok_or_else(|| format!("{REAR_PNG}: not square"))
    }) {
        Ok(t) => {
            let n = t.width;
            let mut turned = Texture::new(n, n);
            for y in 0..n {
                for x in 0..n {
                    // what was on the right comes to the bottom
                    let from = ((n - 1 - x) * n + y) * 4;
                    let to = (y * n + x) * 4;
                    turned.rgba[to..to + 4].copy_from_slice(&t.rgba[from..from + 4]);
                }
            }
            turned
        }
        Err(e) => {
            if std::path::Path::new(REAR_PNG).exists() {
                eprintln!("the rear's photograph is not used: {e}");
            }
            back()
        }
    }
}
