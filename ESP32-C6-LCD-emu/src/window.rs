//! The window (BLIT): the board in 3D, the panel's picture on its face, turned by dragging it (in
//! its middle to tilt it, near its edge to spin it, as a trackball); beside it the emulation's
//! pace and buttons, the board's BOOT (held while pressed), RESET and orientations, its LED, the
//! firmware's log. The board runs in its own thread.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use blit::Sides;
use blit_desktop::{Application, Config, DesktopContext, EventLoopProxy, TaskScope, cpu};
use blit_gui::color::Color;
use blit_gui::image::{Image, ImageData, ImageFormat, ImagePixels, ImageSampling};
use blit_gui::rectangle::Rectangle;
use blit_gui::style::{Border, BorderRadius};
use blit_gui::text::{FontId, Text, TextStyle};
use blit_gui_widget::interact::{self, press};
use blit_gui_widget::layout::{Align, Sizing, flex};
use blit_text_parley::parley::{FontFamilyName, fontique::Blob};
use esp32_c6_lcd_emu::board::Kind;
use esp32_c6_lcd_emu::motion::{Motion, Quat, Vec3, normalize};
use esp32_c6_lcd_emu::render::{Faces, Model, Texture, View};
use esp32_c6_lcd_emu::texture;

use crate::Options;

type Ctx = DesktopContext<cpu::Backend>;
type Ui<'a> = blit::Ui<'a, Ctx>;

static FONT: &[u8] = include_bytes!(concat!(env!("BLIT_DEMO_FONTS"), "/DejaVuSans.ttf"));
static FONT_MONO: &[u8] = include_bytes!(concat!(env!("BLIT_DEMO_FONTS"), "/DejaVuSansMono.ttf"));
const MONO: FontId = FontId(1);

const BACKGROUND: Color = Color::rgb(0x12, 0x14, 0x18);
const BACKGROUND_RGBA: [u8; 4] = [0x12, 0x14, 0x18, 0xFF];
const PANEL: Color = Color::rgb(0x1c, 0x1f, 0x26);
const TEXT: Color = Color::rgb(0xe6, 0xe8, 0xee);
const MUTED: Color = Color::rgb(0x9a, 0xa3, 0xb3);
const ACCENT: Color = Color::rgb(0xf7, 0x93, 0x1a);
const BAD: Color = Color::rgb(0xff, 0x6b, 0x6b);
const HOVER: Color = Color::rgba(0xff, 0xff, 0xff, 0x28);
const PRESSED: Color = Color::rgba(0xf7, 0x93, 0x1a, 0x60);

const PS_PER_MS: u64 = 1_000_000_000;
/// Real time between two snapshots for the window.
const FRAME: Duration = Duration::from_millis(33);
const LOG_LINES: usize = 2000;
/// The 3D view's side, and the side panel's width.
const VIEW: usize = 620;
const SIDE: f32 = 450.0;
const GAP: f32 = 16.0;
/// The trackball's radius over half the view's side.
const BALL: f32 = 0.9;

#[derive(Clone)]
struct Snapshot {
    picture: Arc<Vec<u8>>,
    generation: u64,
    backlight: bool,
    showing: bool,
    led: [u8; 3],
    logs: VecDeque<String>,
    virtual_s: f64,
    /// Virtual time over real time, and millions of instructions a second, lately.
    speed: f64,
    mips: f64,
    paused: bool,
    realtime: bool,
    stopped: Option<String>,
}

impl Snapshot {
    fn new(kind: Kind) -> Self {
        let w = kind.window();
        Self {
            picture: Arc::new(vec![0; w.width * w.height * 4]),
            generation: u64::MAX,
            backlight: false,
            showing: false,
            led: [0; 3],
            logs: VecDeque::new(),
            virtual_s: 0.0,
            speed: 0.0,
            mips: 0.0,
            paused: false,
            realtime: true,
            stopped: None,
        }
    }
}

enum Command {
    Pause(bool),
    RealTime(bool),
    Boot(bool),
    /// The RESET button.
    Reset,
    /// The board again from power on.
    Restart,
    Quit,
}

fn log(s: &mut Snapshot, line: String) {
    s.logs.push_back(line);
    while s.logs.len() > LOG_LINES {
        s.logs.pop_front();
    }
}

/// Runs the board: a millisecond of virtual time a step, in real time or as fast as it goes,
/// publishing a snapshot every `FRAME`.
fn emulate(o: Options, inbox: Receiver<Command>, shared: Arc<Mutex<Snapshot>>, wake: impl Fn()) {
    let mut board = crate::board(&o);
    let mut ms = 0u64;
    let (mut paused, mut realtime, mut boot) = (false, true, false);
    let mut stopped = board.as_ref().err().cloned();
    let mut pending: Vec<String> = Vec::new();
    // real time, and virtual ms, at the pace's start
    let mut pace = (Instant::now(), 0u64);
    let mut window = (Instant::now(), 0u64, 0u64);
    let mut last_frame = Instant::now();
    let mut generation = u64::MAX;
    let size = o.kind.window();
    loop {
        match inbox.try_recv() {
            Ok(Command::Quit) | Err(TryRecvError::Disconnected) => break,
            Ok(Command::Pause(on)) => paused = on,
            Ok(Command::RealTime(on)) => {
                realtime = on;
                pace = (Instant::now(), ms);
            }
            Ok(Command::Boot(held)) => boot = held,
            Ok(Command::Reset) => {
                if let Ok(b) = board.as_mut() {
                    b.reset();
                    generation = u64::MAX;
                }
            }
            Ok(Command::Restart) => {
                board = crate::board(&o);
                stopped = board.as_ref().err().cloned();
                ms = 0;
                pace = (Instant::now(), 0);
                window = (Instant::now(), 0, 0);
                generation = u64::MAX;
                pending.push("emu: restarted from power on".into());
            }
            Err(TryRecvError::Empty) => {}
        }
        match board.as_mut() {
            Ok(b) if stopped.is_none() && !paused => {
                b.set_boot(boot);
                if let Some(event) = b.run_for(PS_PER_MS) {
                    let e = format!("the board stopped at {ms} ms: {event:?}");
                    pending.push(format!("emu: {e}"));
                    stopped = Some(e);
                }
                ms += 1;
                let t = ms as f64 / 1000.0;
                pending.extend(b.take_log().into_iter().map(|l| format!("{t:>8.3} s  {l}")));
                if realtime {
                    let ahead = Duration::from_millis(ms - pace.1).saturating_sub(pace.0.elapsed());
                    std::thread::sleep(ahead.min(FRAME));
                }
            }
            _ => std::thread::sleep(FRAME),
        }
        if last_frame.elapsed() < FRAME && stopped.is_none() && !paused {
            continue;
        }
        last_frame = Instant::now();
        let mut s = shared.lock().unwrap();
        for line in pending.drain(..) {
            log(&mut s, line);
        }
        if let Ok(b) = &board {
            let panel = b.panel.lock().unwrap();
            if panel.generation != generation {
                generation = panel.generation;
                let mut picture = vec![0; size.width * size.height * 4];
                panel.picture(&mut picture);
                s.picture = Arc::new(picture);
                s.generation = generation;
            }
            s.showing = panel.showing();
            drop(panel);
            s.backlight = b.backlight;
            s.led = b.led;
            let real = window.0.elapsed().as_secs_f64();
            if real >= 1.0 {
                s.speed = (ms - window.1) as f64 / 1000.0 / real;
                s.mips = (b.chip.instructions - window.2) as f64 / real / 1e6;
                window = (Instant::now(), ms, b.chip.instructions);
            }
        }
        s.virtual_s = ms as f64 / 1000.0;
        s.paused = paused;
        s.realtime = realtime;
        s.stopped = stopped.clone();
        drop(s);
        wake();
    }
}

struct Session {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Session {
    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    fn stop(mut self) {
        self.send(Command::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Wakes the window after each snapshot.
pub struct Wake;

static HANDOFF: Mutex<Option<Options>> = Mutex::new(None);
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

struct App {
    kind: Kind,
    snapshot: Arc<Mutex<Snapshot>>,
    /// The board's orientation, turning toward the one dragged here.
    motion: Motion,
    last_build: Instant,
    firmware: String,
    front_base: Texture,
    pcb_front: Texture,
    back: Texture,
    model: Model,
    front: Texture,
    /// The panel's picture and backlight the front was made with.
    front_from: (u64, bool),
    view: View,
    /// The pointer's last place while dragging, in the view.
    drag_from: Option<(f32, f32)>,
    boot: bool,
}

/// The families of the font `data`, registered in `text`.
fn families(
    text: &mut blit_text_parley::Backend,
    data: &'static [u8],
) -> Vec<FontFamilyName<'static>> {
    let collection = &mut text.fonts.collection;
    let fonts = collection.register_fonts(Blob::new(Arc::new(data.to_vec())), None);
    let mut names = Vec::new();
    for (id, _) in fonts {
        if let Some(name) = collection.family_name(id) {
            names.push(FontFamilyName::Named(name.to_owned().into()));
        }
    }
    names
}

fn graphics() -> cpu::Backend {
    let mut text = blit_text_parley::Backend::default();
    let sans = families(&mut text, FONT);
    let mono = families(&mut text, FONT_MONO);
    let text = text.font(FontId::default(), sans).font(MONO, mono);
    cpu::Backend::new(text, cpu::Config::default())
}

fn text(mut ui: Ui<'_>, s: &str, size: f32, color: Color) {
    ui.insert(Text::new(s).style(TextStyle::new().size(size).color(color)));
}

fn mono(mut ui: Ui<'_>, s: &str, size: f32, color: Color) {
    ui.insert(Text::new(s).style(TextStyle::new().font(MONO).size(size).color(color)));
}

/// A button: its label in a frame, lit while `on`.
fn button(ui: Ui<'_>, label: &str, on: bool) -> press::Response {
    let mut b = ui
        .layout(flex::column())
        .pad(Sides::new().top(5.0).right(12.0).bottom(5.0).left(12.0));
    let press = b.interact(interact::press());
    b.insert(
        Rectangle::new()
            .background(if press.active {
                PRESSED
            } else if press.hovered {
                HOVER
            } else if on {
                Color::rgba(0xf7, 0x93, 0x1a, 0x38)
            } else {
                BACKGROUND
            })
            .border(Border::solid(1.5, ACCENT))
            .radius(BorderRadius::all(5.0)),
    );
    b.child().build(|ui: Ui<'_>| text(ui, label, 13.0, TEXT));
    press
}

/// A swatch of the LED's colour, its value beside it.
fn led(ui: Ui<'_>, rgb: [u8; 3]) {
    let mut row = ui.layout(flex::row().gap(8.0).align(Align::Center));
    row.child()
        .item(
            flex::item()
                .width(Sizing::fixed(18.0))
                .height(Sizing::fixed(18.0)),
        )
        .build(|mut ui: Ui<'_>| {
            ui.insert(
                Rectangle::new()
                    .background(Color::rgb(rgb[0], rgb[1], rgb[2]))
                    .border(Border::solid(1.0, MUTED))
                    .radius(BorderRadius::all(9.0)),
            );
        });
    let label = format!("RGB LED #{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
    row.child().build(|ui: Ui<'_>| mono(ui, &label, 12.0, TEXT));
}

/// A point of the view on the trackball: inside its circle on the sphere, outside on its rim.
fn ball(x: f32, y: f32) -> Vec3 {
    let r = BALL * VIEW as f32 / 2.0;
    let (bx, by) = (
        f64::from((x - VIEW as f32 / 2.0) / r),
        f64::from((VIEW as f32 / 2.0 - y) / r),
    );
    let d = bx * bx + by * by;
    if d <= 1.0 {
        [bx, by, (1.0 - d).sqrt()]
    } else {
        normalize([bx, by, 0.0])
    }
}

fn title(kind: Kind) -> String {
    format!("{} emulator", kind.name())
}

impl Application for App {
    type Input = Wake;
    type Graphics = cpu::Backend;
    type Context = Ctx;

    fn new(proxy: EventLoopProxy<Wake>, _: TaskScope<Self>, _: &mut Ctx) -> Self {
        let o = HANDOFF.lock().unwrap().take().expect("emulator handoff");
        let kind = o.kind;
        let elf = o.elf();
        let firmware = std::path::Path::new(&elf)
            .file_name()
            .map_or(elf.clone(), |f| f.to_string_lossy().into_owned());
        let snapshot = Arc::new(Mutex::new(Snapshot::new(kind)));
        let mut motion = Motion::default();
        motion.target = crate::orientation(&o);
        motion.current = motion.target;
        let (commands, inbox) = channel();
        let thread = {
            let snapshot = snapshot.clone();
            std::thread::spawn(move || {
                emulate(o, inbox, snapshot, move || {
                    let _ = proxy.send_event(Wake);
                })
            })
        };
        *SESSION.lock().unwrap() = Some(Session {
            commands,
            thread: Some(thread),
        });
        let front_base = texture::glass(kind);
        let back = texture::rear(kind);
        let model = texture::model(kind, &back);
        Self {
            kind,
            snapshot,
            motion,
            last_build: Instant::now(),
            firmware,
            front: front_base.clone(),
            front_base,
            pcb_front: texture::pcb_front(),
            back,
            model,
            front_from: (u64::MAX, false),
            view: View::new(VIEW, VIEW),
            drag_from: None,
            boot: false,
        }
    }

    fn input(&mut self, _: Wake) {}

    fn build(&mut self, ui: Ui<'_>) {
        let snap = self.snapshot.lock().unwrap().clone();
        let size = self.kind.window();
        let lit = snap.backlight && snap.showing;
        if self.front_from != (snap.generation, lit) {
            self.front = texture::with_picture(
                self.kind,
                &self.front_base,
                &snap.picture,
                (size.width, size.height),
                lit,
            );
            self.front_from = (snap.generation, lit);
        }
        self.motion.step(self.last_build.elapsed().as_secs_f64());
        self.last_build = Instant::now();
        self.view.draw(
            self.motion.current,
            &self.model,
            &Faces {
                glass: &self.front,
                pcb_front: &self.pcb_front,
                rear: &self.back,
                extent: f64::from(texture::EXTENT),
            },
            BACKGROUND_RGBA,
        );

        let mut root = ui.layout(flex::row().gap(GAP)).pad(GAP);
        root.insert(Rectangle::new().background(BACKGROUND));

        // The board, turned by dragging it.
        {
            let image = root.context_mut().create_image(ImageData::new(
                ImagePixels::Owned(self.view.rgba.clone().into_boxed_slice()),
                ImageFormat::Rgba8,
                VIEW as u32,
                VIEW as u32,
            ));
            let mut board = root.child().item(
                flex::item()
                    .width(Sizing::fixed(VIEW as f32))
                    .height(Sizing::fixed(VIEW as f32)),
            );
            let area = board.area();
            let drag = board.interact(interact::drag());
            if let Ok(image) = image {
                board.insert(Image::new(&image).sampling(ImageSampling::Nearest));
            }
            if let (true, Some(area)) = (drag.active, area) {
                let here = (drag.position.x - area.x, drag.position.y - area.y);
                if let Some(from) = self.drag_from {
                    let turn = Quat::between(ball(from.0, from.1), ball(here.0, here.1));
                    self.motion.target = turn.mul(self.motion.target).normalize();
                }
                self.drag_from = Some(here);
            } else {
                self.drag_from = None;
            }
        }

        // The emulation, the board's controls, its LED, the log.
        let (pause, realtime, restart, boot, reset, face_up, rear);
        {
            let mut side = root
                .child()
                .item(flex::item().width(Sizing::fixed(SIDE)).grow())
                .layout(flex::column().gap(8.0))
                .pad(12.0);
            side.insert(
                Rectangle::new()
                    .background(PANEL)
                    .radius(BorderRadius::all(8.0)),
            );
            let name = title(self.kind);
            side.child()
                .build(|ui: Ui<'_>| text(ui, &name, 16.0, ACCENT));
            let about = format!(
                "ESP32-C6 on esp32c6-rax, ST7789 {}x{}; {}",
                size.width, size.height, self.firmware
            );
            side.child()
                .build(|ui: Ui<'_>| text(ui, &about, 12.0, MUTED));
            let pace = format!(
                "{:.1} s virtual, x{:.2} real time, {:.0} MIPS{}",
                snap.virtual_s,
                snap.speed,
                snap.mips,
                if snap.paused { ", paused" } else { "" }
            );
            side.child().build(|ui: Ui<'_>| text(ui, &pace, 12.0, TEXT));
            if let Some(stopped) = &snap.stopped {
                side.child()
                    .build(|ui: Ui<'_>| text(ui, stopped, 13.0, BAD));
            }
            {
                let mut row = side
                    .child()
                    .layout(flex::row().gap(10.0).align(Align::Center));
                pause = row
                    .child()
                    .build(|ui: Ui<'_>| button(ui, "PAUSE", snap.paused));
                realtime = row
                    .child()
                    .build(|ui: Ui<'_>| button(ui, "REAL TIME", snap.realtime));
                restart = row.child().build(|ui: Ui<'_>| button(ui, "RESTART", false));
            }
            {
                let mut row = side
                    .child()
                    .layout(flex::row().gap(10.0).align(Align::Center));
                boot = row
                    .child()
                    .build(|ui: Ui<'_>| button(ui, "BOOT", self.boot));
                reset = row.child().build(|ui: Ui<'_>| button(ui, "RESET", false));
                face_up = row.child().build(|ui: Ui<'_>| button(ui, "FACE UP", false));
                rear = row.child().build(|ui: Ui<'_>| button(ui, "REAR", false));
            }
            side.child().build(|ui: Ui<'_>| {
                text(
                    ui,
                    "Drag the board: in its middle to tilt it, near its edge to spin it.",
                    12.0,
                    MUTED,
                )
            });
            let screen = format!(
                "screen {}, backlight {}",
                if snap.showing { "on" } else { "off" },
                if snap.backlight { "on" } else { "off" }
            );
            side.child()
                .build(|ui: Ui<'_>| mono(ui, &screen, 12.0, TEXT));
            side.child().build(|ui: Ui<'_>| led(ui, snap.led));
            side.child()
                .build(|ui: Ui<'_>| text(ui, "USB serial", 14.0, ACCENT));
            let mut log = side
                .child()
                .item(flex::item().grow())
                .layout(flex::column().gap(2.0))
                .clip(BorderRadius::all(4.0));
            for line in snap.logs.iter().rev().take(26).rev() {
                log.child().build(|ui: Ui<'_>| mono(ui, line, 11.0, MUTED));
            }
        }

        if boot.active != self.boot {
            self.boot = boot.active;
            send(Command::Boot(self.boot));
        }
        if reset.clicked {
            send(Command::Reset);
        }
        if pause.clicked {
            send(Command::Pause(!snap.paused));
        }
        if realtime.clicked {
            send(Command::RealTime(!snap.realtime));
        }
        if restart.clicked {
            send(Command::Restart);
        }
        if face_up.clicked {
            self.motion.target = Quat::IDENTITY;
        }
        if rear.clicked {
            self.motion.target = Quat::axis_angle([0.0, 1.0, 0.0], std::f64::consts::PI);
        }
    }
}

fn send(command: Command) {
    if let Some(session) = SESSION.lock().unwrap().as_ref() {
        session.send(command);
    }
}

/// Opens the window with the board of `o` running, until it closes.
pub fn run(o: Options) {
    let name = title(o.kind);
    *HANDOFF.lock().unwrap() = Some(o);
    let result = blit_desktop::run::<App>(Config {
        title: name,
        width: (VIEW as f32 + SIDE + 3.0 * GAP) as u32,
        height: (VIEW as f32 + 2.0 * GAP) as u32,
        context: DesktopContext::new(graphics()),
    });
    if let Some(session) = SESSION.lock().unwrap().take() {
        session.stop();
    }
    if let Err(e) = result {
        eprintln!("the window: {e}");
        std::process::exit(1);
    }
}
