# blit-demo: ESP32-C6-LCD-1.3

[BLIT](https://crates.io/crates/blit-ui), the immediate-mode UI toolkit, without `std` on the
Waveshare ESP32-C6-LCD-1.3: esp-hal 1.2 and embassy (through esp-rtos), BLIT's CPU renderer
drawing into a frame buffer in RAM, and only the rectangles that changed sent to the 1.3"
ST7789V2 over SPI with DMA. The same chip, pins and LED as the ESP32-C6-LCD-1.47, a square
screen: its pages are laid out for it.

Four pages, the BOOT button or an 8 s timer going from one to the next:

- **Hello**: the title on a gradient, the board, the heap, the uptime.
- **Motion**: a level meter, pulsing dots and a progress bar, a bouncing ball.
- **Colour**: a pointer going round a hue wheel, beside the colour the RGB LED shows.
- **Frames**: what each frame costs, the frame times of the last 3.6 seconds.

The header shows the frame rate; frames run as fast as they come.

| Hello | Motion | Colour | Frames |
|:-:|:-:|:-:|:-:|
| ![Hello](docs/hello.png) | ![Motion](docs/motion.png) | ![Colour](docs/colour.png) | ![Frames](docs/frames.png) |

Drawn on the PC by the firmware's own `gui.rs` and screen ([`screenshots`](../screenshots)), with
the frame rates and costs the ESP32-C6-LCD-1.47 logged (the same chip).

The firmware runs on the Heemol ESP32-C6 board with a 1.3" LCD, wired the same; the Waveshare board
itself has not run it yet.

## The board

| | |
|---|---|
| SoC | ESP32-C6FH4 (RISC-V RV32IMAC, 160 MHz, no FPU), 512 KB SRAM, 4 MB flash, no PSRAM |
| LCD | ST7789V2, 240 x 240 (rows 0 to 239 of its 320), RGB565, colours inverted, the vendor's porch, voltages and gamma |
| LCD bus | SPI2: SCLK GPIO7, MOSI GPIO6, CS GPIO14, DC GPIO15, RST GPIO21; backlight GPIO22 (high on) |
| TF card | on the same bus, CS GPIO4 (kept high), MISO GPIO5 |
| RGB LED | WS2812 (GRB) on GPIO8, driven by the RMT |
| BOOT | GPIO9, low when pressed |

## Building and flashing

The devenv of the repository's root brings Rust with the `riscv32imac-unknown-none-elf` target,
espflash, probe-rs and the DejaVu fonts the build renders the glyphs from (`BLIT_DEMO_FONTS`).
From this folder:

```sh
devenv shell -- cargo run --release
```

`cargo run` flashes through the board's USB Serial/JTAG with espflash and shows the defmt log,
a line every 64 frames with the frame rate and costs.

## Performance

The C6 has no FPU and no SIMD: BLIT's layout, gradients and anti-aliasing run in software
floating point. Damage tracking keeps the cost to what changes: a page redraws only the 16 x 16
tiles whose drawing differs from the frame before, and only those go to the panel (a full frame
is 110 KB, 11.6 ms at 80 MHz). Solid fills are cheap; a gradient costs several microseconds a
pixel, a conic one about 10, so gradients here stay still and are drawn once, and what moves
over them is small.
