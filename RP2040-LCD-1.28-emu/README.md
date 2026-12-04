# RP2040-LCD-1.28 emulator

The Waveshare RP2040-LCD-1.28 on [rp2040-rax](https://github.com/GPTechinno/rp2040-rax), running
the firmware of [`RP2040-LCD-1.28`](../RP2040-LCD-1.28) unmodified, in a BLIT window: the board
drawn in 3D, the panel's picture on its face. Drag the board to turn it, in its middle to tilt it,
near its edge to spin it: its IMU feels it, so the Level's bubble rolls and the Compass turns.

| Front, on the Level page | Rear | Side |
|:-:|:-:|:-:|
| ![Front](docs/front.png) | ![Rear](docs/rear.png) | ![Side](docs/side.png) |

Drawn with `--headless --tilt X,Y --view-png FILE`.

## The board around the RP2040

- **GC9A01**, 240 x 240, on SPI1 (rp2040-rax's PL022 model): its commands decoded from the bytes,
  CS (GPIO9), DC (GPIO8) and RST (GPIO12, which resets it when low), the window, the memory write
  and its address order, the pixel format, inversion, sleep, display on and off; the panel wired
  BGR, true colours with inversion on.
- **QMI8658** on I2C1 at 0x6B: identity, control registers (auto-increment, endianness, ranges,
  enables) and samples from the board's motion: the table's reaction to gravity in its axes, and
  its rotation, the chip sitting on the board's back.
- The **battery** on GPIO29 (4.2 V through a divider by 2), the **backlight** on GPIO25, the
  **BOOT** button on the flash's chip select, and the **USB** port, whose serial port carries the
  firmware's log.

The board's orientation follows the one dragged at 360°/s at most, so that its gyroscope sees the
turn within its range and the Compass's heading adds up to what the window shows.

The rear is Waveshare's product photograph of the board (`assets/rear.png`, cut out of their
`rp2040-lcd-1.28-5_1_3.jpg`, ±1.25 board radii across): its alpha is the board's outline,
the USB-C's tab included, which gives the 3D model its shape; the IMU's silkscreened axes put the
USB-C under the screen's bottom. The board is two slabs, as Waveshare's other photographs show
it: the PCB (1.2 mm, blue edge) along that outline, and on its front the LCD module (2.6 mm, a
35.6 mm disc), its face black glass with the panel's picture in its 32.4 mm window, its edge the
glass's black over the backlight's white frame; in the tab, thinner, the PCB's front shows the
black ledge where the glass's flex is bonded and the flex's gold.

## Running

From this folder, in the devenv of the repository's root, with the firmware built
(`cargo build --release` in `../RP2040-LCD-1.28`) and the RP2040's B2 boot ROM in
`upstream/pico-bootrom-rp2040/release/b2.elf` of the workspace (`--rom` otherwise):

```sh
devenv shell -- cargo run --release
```

`--headless --ms N` runs N ms of virtual time and prints the log; `--tilt X,Y` and `--turn DEG`
orient the board (`--turn-at MS` starts the turn then, after the IMU's calibration for the
Compass to see it), `--press MS` presses BOOT, `--screen-png FILE` (the panel's picture, its
corners transparent) and `--view-png FILE` (the 3D view) save pictures at the end. The emulation runs at about 0.4 of real time (50
MIPS) on a desktop.
