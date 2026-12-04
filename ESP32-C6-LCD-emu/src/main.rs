//! The ESP32-C6-LCD-1.47 and ESP32-C6-LCD-1.3 emulator: a window with the board in 3D (dragged to
//! turn it), the panel's picture on its face, its buttons, its LED and the firmware's log; or,
//! with `--headless`, a run of a given length printing the log, its pictures saved at the end.

mod window;

use std::time::Instant;

use esp32_c6_lcd_emu::board::{Board, Kind};
use esp32_c6_lcd_emu::motion::Quat;
use esp32_c6_lcd_emu::{render, texture};

const PS_PER_MS: u64 = 1_000_000_000;
/// How long a press of BOOT lasts in a headless run, ms.
const PRESS_MS: u64 = 100;

#[derive(Clone)]
pub struct Options {
    pub kind: Kind,
    pub rom: String,
    /// The firmware, the board's build of blit-demo by default.
    pub elf: Option<String>,
    pub headless: bool,
    /// Virtual time a headless run lasts, ms.
    pub ms: u64,
    /// The board's tilt about its X then its Y, and its turn about the vertical, degrees.
    pub tilt: (f64, f64),
    pub turn: f64,
    /// When BOOT is pressed in a headless run, ms.
    pub presses: Vec<u64>,
    pub screen_png: Option<String>,
    pub view_png: Option<String>,
}

impl Options {
    pub fn elf(&self) -> String {
        self.elf.clone().unwrap_or_else(|| {
            format!(
                "{}/../{}/target/riscv32imac-unknown-none-elf/release/{}",
                env!("CARGO_MANIFEST_DIR"),
                self.kind.name(),
                self.kind.firmware()
            )
        })
    }
}

const USAGE: &str = "usage: esp32-c6-lcd-emu [--board 1.47|1.3] [--rom FILE] [--headless] [--ms N] [--tilt X,Y] \
[--turn DEG] [--press MS]... [--screen-png FILE] [--view-png FILE] [FIRMWARE.elf]";

fn options() -> Result<Options, String> {
    let mut o = Options {
        kind: Kind::Lcd147,
        rom: concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../upstream/qemu-espressif/pc-bios/esp32c6-rom.bin"
        )
        .into(),
        elf: None,
        headless: false,
        ms: 3000,
        tilt: (0.0, 0.0),
        turn: 0.0,
        presses: Vec::new(),
        screen_png: None,
        view_png: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        let number = |s: String| s.parse::<f64>().map_err(|e| format!("{s}: {e}"));
        match arg.as_str() {
            "--board" => {
                let v = value("--board")?;
                o.kind = Kind::parse(&v).ok_or(format!("--board {v}: 1.47 or 1.3"))?;
            }
            "--rom" => o.rom = value("--rom")?,
            "--headless" => o.headless = true,
            "--ms" => o.ms = number(value("--ms")?)? as u64,
            "--tilt" => {
                let v = value("--tilt")?;
                let (x, y) = v.split_once(',').ok_or("--tilt X,Y")?;
                o.tilt = (number(x.into())?, number(y.into())?);
            }
            "--turn" => o.turn = number(value("--turn")?)?,
            "--press" => o.presses.push(number(value("--press")?)? as u64),
            "--screen-png" => o.screen_png = Some(value("--screen-png")?),
            "--view-png" => o.view_png = Some(value("--view-png")?),
            "-h" | "--help" => return Err(USAGE.into()),
            flag if flag.starts_with('-') => return Err(format!("{flag}?\n{USAGE}")),
            path => o.elf = Some(path.into()),
        }
    }
    Ok(o)
}

/// The board of `o`, powered on.
pub fn board(o: &Options) -> Result<Board, String> {
    let path = o.elf();
    let elf = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    let rom = std::fs::read(&o.rom).map_err(|e| format!("{}: {e}", o.rom))?;
    Board::new(o.kind, rom, &elf)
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
    let started = Instant::now();
    for ms in 0..o.ms {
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
    let window = o.kind.window();
    println!(
        "{:.3} s virtual in {real:.2} s ({:.2} of real time), {:.1} MIPS, panel {}, backlight {}, LED #{:02x}{:02x}{:02x}",
        o.ms as f64 / 1000.0,
        o.ms as f64 / 1000.0 / real,
        board.chip.instructions as f64 / real / 1e6,
        if board.panel.lock().unwrap().showing() {
            "on"
        } else {
            "off or asleep"
        },
        if board.backlight { "on" } else { "off" },
        board.led[0],
        board.led[1],
        board.led[2],
    );
    let mut picture = vec![0u8; window.width * window.height * 4];
    board.panel.lock().unwrap().picture(&mut picture);
    if let Some(path) = &o.screen_png {
        save_png(path, window.width, window.height, &picture)?;
    }
    if let Some(path) = &o.view_png {
        let front = texture::with_picture(
            o.kind,
            &texture::glass(o.kind),
            &picture,
            (window.width, window.height),
            board.backlight,
        );
        let back = texture::rear(o.kind);
        let model = texture::model(o.kind, &back);
        let mut view = render::View::new(600, 600);
        view.draw(
            orientation(o),
            &model,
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
