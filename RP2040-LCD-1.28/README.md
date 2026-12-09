# blit-demo: RP2040-LCD-1.28

[BLIT](https://crates.io/crates/blit-ui) without `std` on the Waveshare RP2040-LCD-1.28: embassy,
BLIT's CPU renderer drawing into a frame buffer in RAM, only the rectangles that changed sent to
the round 1.28" GC9A01 over SPI with DMA, and the QMI8658 accelerometer and gyroscope.

Five pages, an 8 s timer going from one to the next until BOOT is first pressed, then BOOT:

- **Hello**: the title on a gradient, the board, the heap, the battery, the uptime.
- **Level**: a bubble the accelerometer moves to the high side, green inside the ring.
- **Compass**: a card the gyroscope turns under a fixed pointer, the heading in its middle (from
  the start, without a magnetometer: it drifts slowly).
- **Sensors**: the accelerometer and the gyroscope, axis by axis in the screen's frame (X right,
  Y up, Z out of the screen).
- **Frames**: what each frame costs, the frame times of the last three seconds.

| Hello | Level | Compass | Sensors | Frames |
|:-:|:-:|:-:|:-:|:-:|
| ![Hello](docs/hello.png) | ![Level](docs/level.png) | ![Compass](docs/compass.png) | ![Sensors](docs/sensors.png) | ![Frames](docs/frames.png) |

Captured from the firmware running on its emulator
([`RP2040-LCD-1.28-emu`](../RP2040-LCD-1.28-emu), `--screen-png`): the board tilted for the Level
and the Sensors (caught while turning), turned 50° for the Compass.

## The board

| | |
|---|---|
| MCU | RP2040 (two Cortex-M0+, no FPU; one used, 125 MHz), 264 KB SRAM, 2 MB flash |
| LCD | GC9A01, 240 x 240 round, RGB565, colours inverted, memory in BGR order |
| LCD bus | SPI1 in mode 3: CLK GPIO10, MOSI GPIO11, CS GPIO9 (low for each transfer), DC GPIO8, RST GPIO12 (held high: released, it falls to its pull-down and resets the panel); backlight GPIO25 (high on) |
| IMU | QMI8658 on I2C1 (SDA GPIO6, SCL GPIO7) at 0x6B or 0x6A, on the board's back |
| Battery | GPIO29 (ADC3) through a divider by 2 |
| BOOT | the QSPI chip select, read through embassy-rp's `bootsel` |

## Building and flashing

The devenv of the repository's root brings Rust with the `thumbv6m-none-eabi` target,
elf2uf2-rs and picotool. With the RP2040 in its USB boot loader (reset with BOOT held, BOOT held
2 s while the demo runs, or `B` sent to its serial port), from this folder:

```sh
devenv shell -- cargo run --release
```

elf2uf2-rs copies the firmware onto the RPI-RP2 drive. The log goes out on a USB serial port
(`c0de:cafe`): a line every 64 frames with the frame rate and costs, the acceleration, the
heading and the battery; a panic's message, kept across the reset that follows it, comes out in
the next run's log.

## BLIT on the Cortex-M0+

The M0+ has atomic loads and stores but no read-modify-write, which BLIT's frame stores count
their epochs with: on such a target the binary gives them their epoch source, here with
`blit::frame_epoch!` over portable-atomic's `AtomicU32` (`critical-section`, from embassy-rp).
The float arithmetic goes through the RP2040's ROM routines (embassy-rp's `intrinsics`
features), much faster than compiler-builtins' on the M0+.
