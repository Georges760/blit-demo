//! The boards' faces as textures, square, ±`EXTENT` board units across (a unit: half the board's
//! longer side), the board's centre in their middle: the LCD module's glass with the panel's
//! window, the PCB's front, the rear photographed (or drawn in flat colours), its outline in its
//! alpha; and the glass with the panel's picture in its window. With each board's shape.

use crate::board::Kind;
use crate::render::{Model, Outline, Texture};

/// The textures' side, pixels.
pub const SIDE: usize = 600;
/// The textures' half side, in board units.
pub const EXTENT: f32 = 1.1;

/// A board's look: its LCD module's glass and the panel's window in it (centre x, centre y, half
/// width, half height), in board units, and the rear's photograph.
pub struct Look {
    pub glass: (f64, f64, f64),
    pub window: (f32, f32, f32, f32),
    pub rear_png: &'static str,
}

pub fn look(kind: Kind) -> Look {
    match kind {
        // 46 mm long; its panel's 172 x 320 window the length of its glass but its ends
        Kind::Lcd147 => Look {
            glass: (0.545, 0.985, 0.14),
            window: (0.0, 0.0, 0.40, 0.745),
            rear_png: concat!(env!("CARGO_MANIFEST_DIR"), "/assets/rear-1.47.png"),
        },
        // 35 mm across its side buttons; the module square, its 240 x 240 window toward the top
        Kind::Lcd13 => Look {
            glass: (0.79, 0.84, 0.025),
            window: (0.0, 0.06, 0.67, 0.67),
            rear_png: concat!(env!("CARGO_MANIFEST_DIR"), "/assets/rear-1.3.png"),
        },
    }
}

/// The board's 3D shape: the PCB along the rear's outline, the LCD module on its front.
pub fn model(kind: Kind, rear: &Texture) -> Model {
    let (hw, hh, r) = look(kind).glass;
    let (pcb_thickness, glass_thickness, glass_bands) = match kind {
        // 1.6 mm of PCB under a 4 mm black module
        Kind::Lcd147 => (0.07, 0.17, vec![(1.0, [16.0, 17.0, 19.0, 255.0])]),
        // 1.6 mm of PCB under a 3.2 mm module, its glass's black on a steel frame
        Kind::Lcd13 => (
            0.09,
            0.18,
            vec![
                (0.3, [16.0, 17.0, 19.0, 255.0]),
                (1.0, [168.0, 170.0, 174.0, 255.0]),
            ],
        ),
    };
    Model {
        pcb: Outline::of(rear, f64::from(EXTENT)),
        pcb_thickness,
        pcb_edge: [30.0, 30.0, 32.0, 255.0],
        glass: Outline::rounded_rect(hw, hh, r),
        glass_thickness,
        glass_bands,
    }
}

fn square(mut paint: impl FnMut(f32, f32) -> [u8; 4]) -> Texture {
    let mut t = Texture::new(SIDE, SIDE);
    for y in 0..SIDE {
        for x in 0..SIDE {
            // board units, right and up
            let fx = ((x as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0) * EXTENT;
            let fy = (1.0 - (y as f32 + 0.5) / SIDE as f32 * 2.0) * EXTENT;
            let i = (y * SIDE + x) * 4;
            t.rgba[i..i + 4].copy_from_slice(&paint(fx, fy));
        }
    }
    t
}

fn inside(x: f32, y: f32, (cx, cy, w, h): (f32, f32, f32, f32)) -> bool {
    (x - cx).abs() <= w && (y - cy).abs() <= h
}

/// The PCB's black.
const PCB: [u8; 4] = [22, 22, 24, 255];

/// The glass: black, the panel's window a deeper black.
pub fn glass(kind: Kind) -> Texture {
    let window = look(kind).window;
    square(|x, y| {
        if inside(x, y, window) {
            [6, 6, 8, 255]
        } else {
            [16, 17, 20, 255]
        }
    })
}

/// The PCB's front, around the module.
pub fn pcb_front() -> Texture {
    square(|_, _| PCB)
}

/// The rear drawn: the board's black rectangle, the module in its middle, the USB-C at the bottom.
pub fn back(kind: Kind) -> Texture {
    let (hw, hh, _) = look(kind).glass;
    let (hw, hh) = (hw as f32 + 0.01, hh as f32 + 0.01);
    square(|x, y| {
        if x.abs() > hw || y.abs() > hh {
            [PCB[0], PCB[1], PCB[2], 0]
        } else if inside(x, y, (0.0, 0.1, 0.2, 0.2)) {
            [40, 40, 44, 255]
        } else if inside(x, y, (0.0, -hh + 0.1, 0.16, 0.1)) {
            [176, 180, 186, 255]
        } else {
            PCB
        }
    })
}

/// `base` with `picture` (the panel's, `width` x `height` RGBA) in its window, dimmed to the
/// glass's black without the backlight.
pub fn with_picture(
    kind: Kind,
    base: &Texture,
    picture: &[u8],
    (width, height): (usize, usize),
    backlight: bool,
) -> Texture {
    let (cx, cy, hw, hh) = look(kind).window;
    let mut t = base.clone();
    let side = t.width as f32;
    for y in 0..t.height {
        for x in 0..t.width {
            // board units, right and up
            let fx = ((x as f32 + 0.5) / side * 2.0 - 1.0) * EXTENT;
            let fy = (1.0 - (y as f32 + 0.5) / side * 2.0) * EXTENT;
            if !inside(fx, fy, (cx, cy, hw, hh)) {
                continue;
            }
            let u = (fx - cx + hw) / (2.0 * hw);
            let v = (cy + hh - fy) / (2.0 * hh);
            let px = ((u * width as f32) as usize).min(width - 1);
            let py = ((v * height as f32) as usize).min(height - 1);
            let s = (py * width + px) * 4;
            let o = (y * t.width + x) * 4;
            for c in 0..3 {
                let value = if backlight { picture[s + c] } else { 0 };
                // the glass's own black under the picture
                t.rgba[o + c] = value.max(6);
            }
        }
    }
    t
}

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

/// The rear: its photograph (square, ±`EXTENT` across, seen from behind, the USB-C at the bottom,
/// the outline in its alpha), drawn when it is missing.
pub fn rear(kind: Kind) -> Texture {
    let path = look(kind).rear_png;
    match from_png(path).and_then(|t| {
        (t.width == t.height)
            .then_some(t)
            .ok_or_else(|| format!("{path}: not square"))
    }) {
        Ok(t) => t,
        Err(e) => {
            if std::path::Path::new(path).exists() {
                eprintln!("the rear's photograph is not used: {e}");
            }
            back(kind)
        }
    }
}
