//! The RP2040-LCD-1.28 emulator: a window with the board in 3D (dragged to turn it, which its IMU
//! feels), the panel's picture on its face, its buttons and the firmware's log; or, with
//! `--headless`, a run of a given length printing the log, its pictures saved at the end.

mod window;

use std::time::Instant;

use rp2040_lcd_1_28_emu::board::Board;
use rp2040_lcd_1_28_emu::motion::Quat;
use rp2040_lcd_1_28_emu::panel::SIZE;
use rp2040_lcd_1_28_emu::{render, texture};

const PS_PER_MS: u64 = 1_000_000_000;
/// How long a press of BOOT lasts in a headless run, ms.
const PRESS_MS: u64 = 100;

#[derive(Clone)]
pub struct Options {
    pub rom: String,
    pub elf: String,
    pub headless: bool,
    /// Virtual time a headless run lasts, ms.
    pub ms: u64,
    /// The board's tilt about its X then its Y, and its turn about the vertical, degrees.
    pub tilt: (f64, f64),
    pub turn: f64,
    /// When the turn starts in a headless run, ms (after the IMU's calibration, for the firmware to
    /// see it).
    pub turn_at: u64,
    /// When BOOT is pressed in a headless run, ms.
    pub presses: Vec<u64>,
    pub screen_png: Option<String>,
    pub view_png: Option<String>,
    /// Run rax's fast loop (the same run, faster).
    pub fast: bool,
}

const USAGE: &str = "usage: rp2040-lcd-1-28-emu [--rom FILE] [--headless] [--ms N] [--tilt X,Y] [--turn DEG] [--turn-at MS] \
[--press MS]... [--screen-png FILE] [--view-png FILE] [--slow] [FIRMWARE.elf]";

fn options() -> Result<Options, String> {
    let mut o = Options {
        rom: concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../upstream/pico-bootrom-rp2040/release/b2.elf"
        )
        .into(),
        elf: concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../RP2040-LCD-1.28/target/thumbv6m-none-eabi/release/blit-demo-rp2040-lcd-1-28"
        )
        .into(),
        headless: false,
        ms: 3000,
        tilt: (0.0, 0.0),
        turn: 0.0,
        turn_at: 0,
        presses: Vec::new(),
        screen_png: None,
        view_png: None,
        fast: true,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        let number = |s: String| s.parse::<f64>().map_err(|e| format!("{s}: {e}"));
        match arg.as_str() {
            "--rom" => o.rom = value("--rom")?,
            "--headless" => o.headless = true,
            "--ms" => o.ms = number(value("--ms")?)? as u64,
            "--tilt" => {
                let v = value("--tilt")?;
                let (x, y) = v.split_once(',').ok_or("--tilt X,Y")?;
                o.tilt = (number(x.into())?, number(y.into())?);
            }
            "--turn" => o.turn = number(value("--turn")?)?,
            "--turn-at" => o.turn_at = number(value("--turn-at")?)? as u64,
            "--press" => o.presses.push(number(value("--press")?)? as u64),
            "--screen-png" => o.screen_png = Some(value("--screen-png")?),
            "--view-png" => o.view_png = Some(value("--view-png")?),
            "--slow" => o.fast = false,
            "-h" | "--help" => return Err(USAGE.into()),
            flag if flag.starts_with('-') => return Err(format!("{flag}?\n{USAGE}")),
            path => o.elf = path.into(),
        }
    }
    Ok(o)
}

/// The board of `o`, powered on.
pub fn board(o: &Options) -> Result<Board, String> {
    let elf = std::fs::read(&o.elf).map_err(|e| format!("{}: {e}", o.elf))?;
    let rom = std::fs::read(&o.rom).map_err(|e| format!("{}: {e}", o.rom))?;
    let rom = rp2040_rax::rom_image(&rom)?;
    let mut board = Board::new(rom, &elf)?;
    board.chip.set_fast(o.fast);
    Ok(board)
}

/// The orientation of `--tilt` and `--turn`: turned about the vertical, then tilted.
pub fn orientation(o: &Options) -> Quat {
    let (x, y) = o.tilt;
    Quat::axis_angle([1.0, 0.0, 0.0], x.to_radians())
        .mul(Quat::axis_angle([0.0, 1.0, 0.0], y.to_radians()))
        .mul(Quat::axis_angle([0.0, 0.0, 1.0], -o.turn.to_radians()))
}

fn save_png(path: &str, width: usize, height: usize, rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?;
    let mut encoder = png::Encoder::new(file, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| format!("{path}: {e}"))?;
    writer
        .write_image_data(rgba)
        .map_err(|e| format!("{path}: {e}"))
}

fn headless(o: &Options) -> Result<(), String> {
    let mut board = board(o)?;
    let tilted = orientation(&Options {
        turn: 0.0,
        ..o.clone()
    });
    board.motion.target = if o.turn_at == 0 {
        orientation(o)
    } else {
        tilted
    };
    let started = Instant::now();
    for ms in 0..o.ms {
        if ms == o.turn_at {
            board.motion.target = orientation(o);
        }
        let held = o.presses.iter().any(|&p| (p..p + PRESS_MS).contains(&ms));
        board.set_boot(held);
        if let Some(event) = board.run_for(PS_PER_MS) {
            return Err(format!("the board stopped at {ms} ms: {event:?}"));
        }
        for line in board.take_log() {
            println!("{:>8.3} s  {line}", ms as f64 / 1000.0);
        }
    }
    let real = started.elapsed().as_secs_f64();
    println!(
        "{:.3} s virtual in {real:.2} s ({:.2} of real time), {:.1} MIPS, panel {}, backlight {}",
        o.ms as f64 / 1000.0,
        o.ms as f64 / 1000.0 / real,
        board.chip.instructions as f64 / real / 1e6,
        if board.panel.lock().unwrap().showing() {
            "on"
        } else {
            "off or asleep"
        },
        if board.backlight { "on" } else { "off" },
    );
    let mut picture = vec![0u8; SIZE * SIZE * 4];
    board.panel.lock().unwrap().picture(&mut picture);
    if let Some(path) = &o.screen_png {
        // the panel is round: its corners transparent, its edge smoothed over a pixel
        let mut round = picture.clone();
        let c = SIZE as f64 / 2.0;
        for (i, px) in round.chunks_exact_mut(4).enumerate() {
            let (x, y) = ((i % SIZE) as f64 + 0.5 - c, (i / SIZE) as f64 + 0.5 - c);
            let inside = (c - (x * x + y * y).sqrt()).clamp(0.0, 1.0);
            px[3] = (inside * 255.0).round() as u8;
        }
        save_png(path, SIZE, SIZE, &round)?;
    }
    if let Some(path) = &o.view_png {
        let front = texture::with_picture(&texture::glass(), &picture, board.backlight);
        let mut view = render::View::new(600, 600);
        let back = texture::rear();
        let outline = render::Outline::of(&back, f64::from(texture::EXTENT));
        view.draw(
            board.motion.current,
            &outline,
            &render::Faces {
                glass: &front,
                pcb_front: &texture::pcb_front(),
                rear: &back,
                extent: f64::from(texture::EXTENT),
            },
            [18, 20, 24, 255],
        );
        save_png(path, view.width, view.height, &view.rgba)?;
    }
    Ok(())
}

fn main() {
    let o = match options() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    if o.headless {
        if let Err(e) = headless(&o) {
            eprintln!("{e}");
            std::process::exit(1);
        }
    } else {
        window::run(o);
    }
}
