//! The board in 3D, drawn by the CPU into an RGBA image: two slabs, the PCB (its outline the rear
//! photograph's, its back that photograph) and the LCD module on its front (its glass showing
//! the panel's picture in its window), with their edges, seen in perspective from the viewer, lit
//! from over their shoulder. Drawn at twice the size and
//! averaged down, so that its outline is smooth.

use crate::motion::{Quat, Vec3, normalize};

/// An RGBA picture.
#[derive(Clone)]
pub struct Texture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Texture {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            rgba: vec![0; width * height * 4],
        }
    }

    /// The colour at `u`, `v` (0 to 1 across, down), between its four nearest pixels.
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let x = (u * self.width as f32 - 0.5).clamp(0.0, (self.width - 1) as f32);
        let y = (v * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let px = |x: usize, y: usize| {
            let i = (y * self.width + x) * 4;
            let p = &self.rgba[i..i + 4];
            [
                f32::from(p[0]),
                f32::from(p[1]),
                f32::from(p[2]),
                f32::from(p[3]),
            ]
        };
        let (a, b, c, d) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
        let mut out = [0.0; 4];
        for i in 0..4 {
            let top = a[i] + (b[i] - a[i]) * fx;
            let bottom = c[i] + (d[i] - c[i]) * fx;
            out[i] = top + (bottom - top) * fy;
        }
        out
    }
}

/// A board's shape, in board units (half its longer side): the PCB along its outline, the LCD
/// module on its front along the glass's, their thicknesses, their edges' colours, each band down
/// to a share of its slab's thickness from its front.
pub struct Model {
    pub pcb: Outline,
    pub pcb_thickness: f64,
    pub pcb_edge: [f32; 4],
    pub glass: Outline,
    pub glass_thickness: f64,
    pub glass_bands: Vec<(f64, [f32; 4])>,
}

/// The outline's points, a degree apart.
const SEGMENTS: usize = 360;
/// The camera's distance, in board units.
const CAMERA: f64 = 7.0;
/// The board's half length face on, over half the picture's side.
const SPAN: f64 = 0.8;
const SUPERSAMPLE: usize = 2;

/// An outline: its edge's distance from the centre, in board units, a degree apart
/// counterclockwise from its right, in the board's axes (X right, Y up the screen).
pub struct Outline(Vec<f64>);

impl Outline {
    /// The board's outline in the alpha of `back`, the rear's texture (mirrored, as seen from
    /// behind), `extent` board units from its middle to its sides; 1 where it has none.
    pub fn of(back: &Texture, extent: f64) -> Self {
        let opaque = |x: f64, y: f64| {
            let u = 0.5 - x / (2.0 * extent);
            let v = 0.5 - y / (2.0 * extent);
            let (px, py) = (
                (u * back.width as f64) as usize,
                (v * back.height as f64) as usize,
            );
            px < back.width && py < back.height && back.rgba[(py * back.width + px) * 4 + 3] >= 128
        };
        let radii = (0..SEGMENTS)
            .map(|i| {
                let a = i as f64 / SEGMENTS as f64 * std::f64::consts::TAU;
                let (s, c) = a.sin_cos();
                let mut far = 0.0;
                let mut r = 0.0;
                while r < extent {
                    if opaque(r * c, r * s) {
                        far = r;
                    }
                    r += 0.002;
                }
                if far > 0.5 { far } else { 1.0 }
            })
            .collect::<Vec<f64>>();
        // the photograph's pixel steps smoothed: a median over 5°, then a mean over 3°
        let n = radii.len();
        let median: Vec<f64> = (0..n)
            .map(|i| {
                let mut around: Vec<f64> = (0..5).map(|k| radii[(i + n + k - 2) % n]).collect();
                around.sort_by(f64::total_cmp);
                around[2]
            })
            .collect();
        let mean = (0..n)
            .map(|i| (median[(i + n - 1) % n] + median[i] + median[(i + 1) % n]) / 3.0)
            .collect();
        Self(mean)
    }

    /// The outline of the shape whose inside `inside` tells (star-shaped about the centre),
    /// within `extent`.
    pub fn of_shape(extent: f64, inside: impl Fn(f64, f64) -> bool) -> Self {
        Self(
            (0..SEGMENTS)
                .map(|i| {
                    let (s, c) = (i as f64 / SEGMENTS as f64 * std::f64::consts::TAU).sin_cos();
                    let mut r = 0.0;
                    while r < extent && inside((r + 0.001) * c, (r + 0.001) * s) {
                        r += 0.001;
                    }
                    r
                })
                .collect(),
        )
    }

    /// A rectangle `half_width` by `half_height` with corners of radius `radius`.
    pub fn rounded_rect(half_width: f64, half_height: f64, radius: f64) -> Self {
        Self::of_shape(2.0, |x, y| {
            let (dx, dy) = (
                x.abs() - (half_width - radius),
                y.abs() - (half_height - radius),
            );
            if dx <= 0.0 || dy <= 0.0 {
                x.abs() <= half_width && y.abs() <= half_height
            } else {
                dx * dx + dy * dy <= radius * radius
            }
        })
    }

    /// The outline's points, the first again at the end.
    fn points(&self) -> Vec<(f64, f64)> {
        (0..=self.0.len())
            .map(|i| {
                let r = self.0[i % self.0.len()];
                let a = i as f64 / self.0.len() as f64 * std::f64::consts::TAU;
                (r * a.cos(), r * a.sin())
            })
            .collect()
    }
}

/// The board's faces, ±`extent` board units across their textures.
pub struct Faces<'a> {
    /// The LCD's glass, the panel's picture in it.
    pub glass: &'a Texture,
    /// The PCB's front, seen around the LCD module.
    pub pcb_front: &'a Texture,
    /// The PCB's back.
    pub rear: &'a Texture,
    pub extent: f64,
}

/// A slab: its outline, between two depths, its faces (none where hidden), its edge's bands, each
/// down to a share of its thickness from its front.
struct Slab<'a> {
    outline: &'a Outline,
    front_z: f64,
    back_z: f64,
    front: Option<&'a Texture>,
    back: Option<&'a Texture>,
    bands: &'a [(f64, [f32; 4])],
}

/// A corner of a triangle on screen: its place, 1 / depth, and its texture coordinates over depth.
#[derive(Clone, Copy)]
struct Corner {
    x: f32,
    y: f32,
    iw: f32,
    u: f32,
    v: f32,
}

pub struct View {
    pub width: usize,
    pub height: usize,
    /// The picture, RGBA.
    pub rgba: Vec<u8>,
    /// Drawn at the supersampled size: colours and 1 / depth.
    color: Vec<[f32; 4]>,
    depth: Vec<f32>,
}

impl View {
    pub fn new(width: usize, height: usize) -> Self {
        let samples = width * height * SUPERSAMPLE * SUPERSAMPLE;
        Self {
            width,
            height,
            rgba: vec![0; width * height * 4],
            color: vec![[0.0; 4]; samples],
            depth: vec![0.0; samples],
        }
    }

    /// Draws the board of `model` turned by `q` (board to world) with its `faces`, over
    /// `background`: the PCB along its outline, the LCD module on its front.
    pub fn draw(&mut self, q: Quat, model: &Model, faces: &Faces, background: [u8; 4]) {
        self.color.fill(background.map(f32::from));
        self.depth.fill(0.0);
        let total = model.pcb_thickness + model.glass_thickness;
        let pcb_front = -total / 2.0 + model.pcb_thickness;
        let pcb_bands = [(1.0, model.pcb_edge)];
        let slabs = [
            Slab {
                outline: &model.pcb,
                front_z: pcb_front,
                back_z: -total / 2.0,
                front: Some(faces.pcb_front),
                back: Some(faces.rear),
                bands: &pcb_bands,
            },
            Slab {
                outline: &model.glass,
                front_z: total / 2.0,
                back_z: pcb_front,
                front: Some(faces.glass),
                back: None,
                bands: &model.glass_bands,
            },
        ];
        for slab in &slabs {
            self.slab(q, slab, faces.extent);
        }
        self.resolve();
    }

    fn slab(&mut self, q: Quat, slab: &Slab, extent: f64) {
        let (w, h) = (self.width * SUPERSAMPLE, self.height * SUPERSAMPLE);
        let half = (w.min(h) as f64) / 2.0;
        let focal = SPAN * half * CAMERA;
        let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
        let project = |p: Vec3, u: f64, v: f64| {
            let [x, y, z] = q.rotate(p);
            let depth = CAMERA - z;
            Corner {
                x: (cx + focal * x / depth) as f32,
                y: (cy - focal * y / depth) as f32,
                iw: (1.0 / depth) as f32,
                u: (u / depth) as f32,
                v: (v / depth) as f32,
            }
        };
        let light = normalize([-0.35, 0.45, 1.0]);
        let lit = |n: Vec3, ambient: f64| {
            let [x, y, z] = q.rotate(n);
            let d = (x * light[0] + y * light[1] + z * light[2]).max(0.0);
            (ambient + (1.0 - ambient) * d) as f32
        };
        let ring = slab.outline.points();
        // the front, its texture upright; the back, mirrored, as seen from behind
        for (z, normal, texture, mirror) in [
            (slab.front_z, 1.0, slab.front, 1.0),
            (slab.back_z, -1.0, slab.back, -1.0),
        ] {
            let Some(texture) = texture else {
                continue;
            };
            let shade = lit([0.0, 0.0, normal], 0.6);
            let centre = project([0.0, 0.0, z], 0.5, 0.5);
            for pair in ring.windows(2) {
                let corner = |(x, y): (f64, f64)| {
                    project(
                        [x, y, z],
                        0.5 + mirror * x / (2.0 * extent),
                        0.5 - y / (2.0 * extent),
                    )
                };
                let (a, b) = (corner(pair[0]), corner(pair[1]));
                self.triangle([centre, a, b], Some(texture), [0.0; 4], shade);
            }
        }
        let n = ring.len() - 1;
        let thickness = slab.front_z - slab.back_z;
        for (i, pair) in ring.windows(2).enumerate() {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            // outward, the outline going counterclockwise; its direction over a few degrees, so
            // that the outline's pixel steps do not stripe the light
            let ((ax, ay), (bx, by)) = (ring[(i + n - 2) % n], ring[(i + 3) % n]);
            let shade = lit(normalize([by - ay, ax - bx, 0.0]), 0.35);
            let mut top = slab.front_z;
            for &(down_to, colour) in slab.bands {
                let bottom = slab.front_z - thickness * down_to;
                let a = project([x0, y0, top], 0.0, 0.0);
                let b = project([x1, y1, top], 0.0, 0.0);
                let c = project([x1, y1, bottom], 0.0, 0.0);
                let d = project([x0, y0, bottom], 0.0, 0.0);
                self.triangle([a, b, c], None, colour, shade);
                self.triangle([a, c, d], None, colour, shade);
                top = bottom;
            }
        }
    }

    fn triangle(&mut self, v: [Corner; 3], texture: Option<&Texture>, color: [f32; 4], shade: f32) {
        let (w, h) = (self.width * SUPERSAMPLE, self.height * SUPERSAMPLE);
        let area = (v[1].x - v[0].x) * (v[2].y - v[0].y) - (v[2].x - v[0].x) * (v[1].y - v[0].y);
        if area.abs() < 1e-6 {
            return;
        }
        let x0 = v
            .iter()
            .map(|c| c.x)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as usize;
        let x1 = v
            .iter()
            .map(|c| c.x)
            .fold(f32::MIN, f32::max)
            .ceil()
            .min(w as f32) as usize;
        let y0 = v
            .iter()
            .map(|c| c.y)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as usize;
        let y1 = v
            .iter()
            .map(|c| c.y)
            .fold(f32::MIN, f32::max)
            .ceil()
            .min(h as f32) as usize;
        let edge = |a: Corner, b: Corner, x: f32, y: f32| {
            (b.x - a.x) * (y - a.y) - (x - a.x) * (b.y - a.y)
        };
        for y in y0..y1 {
            let py = y as f32 + 0.5;
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let b0 = edge(v[1], v[2], px, py) / area;
                let b1 = edge(v[2], v[0], px, py) / area;
                let b2 = 1.0 - b0 - b1;
                if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                    continue;
                }
                let iw = b0 * v[0].iw + b1 * v[1].iw + b2 * v[2].iw;
                let i = y * w + x;
                if iw <= self.depth[i] {
                    continue;
                }
                let base = match texture {
                    Some(t) => {
                        let u = (b0 * v[0].u + b1 * v[1].u + b2 * v[2].u) / iw;
                        let tv = (b0 * v[0].v + b1 * v[1].v + b2 * v[2].v) / iw;
                        t.sample(u, tv)
                    }
                    None => color,
                };
                self.depth[i] = iw;
                self.color[i] = [base[0] * shade, base[1] * shade, base[2] * shade, 255.0];
            }
        }
    }

    /// The supersampled picture averaged down into `rgba`.
    fn resolve(&mut self) {
        let w = self.width * SUPERSAMPLE;
        let n = (SUPERSAMPLE * SUPERSAMPLE) as f32;
        for y in 0..self.height {
            for x in 0..self.width {
                let mut sum = [0.0f32; 4];
                for dy in 0..SUPERSAMPLE {
                    for dx in 0..SUPERSAMPLE {
                        let c = self.color[(y * SUPERSAMPLE + dy) * w + x * SUPERSAMPLE + dx];
                        for i in 0..4 {
                            sum[i] += c[i];
                        }
                    }
                }
                let o = (y * self.width + x) * 4;
                for i in 0..4 {
                    self.rgba[o + i] = (sum[i] / n).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}
