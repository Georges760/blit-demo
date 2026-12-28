# blit-demo

[BLIT](https://crates.io/crates/blit-ui), the immediate-mode UI toolkit, without `std` on small
boards with a screen: one firmware per board, each in the folder named after the product, and [`common`](common),
what they share: the text system with its glyphs rendered at build time, the screen under BLIT
(a frame buffer in RAM, only the changed rectangles sent to the panel), widgets and colours.

| Folder | Board | MCU | Screen |
|---|---|---|---|
| [`ESP32-C6-LCD-1.47`](ESP32-C6-LCD-1.47) | Waveshare ESP32-C6-LCD-1.47 | ESP32-C6 (RISC-V, 160 MHz) | 1.47" ST7789, 172 x 320 |
| [`ESP32-C6-LCD-1.3`](ESP32-C6-LCD-1.3) | Waveshare ESP32-C6-LCD-1.3 | ESP32-C6 (RISC-V, 160 MHz) | 1.3" ST7789V2, 240 x 240 |
| [`RP2040-LCD-1.28`](RP2040-LCD-1.28) | Waveshare RP2040-LCD-1.28 | RP2040 (Cortex-M0+, 125 MHz) | 1.28" GC9A01, 240 x 240 round; QMI8658 IMU |

Emulators, each a BLIT window with the board in 3D turned with the mouse, its panel showing the
firmware's, unmodified: [`RP2040-LCD-1.28-emu`](RP2040-LCD-1.28-emu), the RP2040-LCD-1.28 on
rp2040-rax, its IMU feeling the board turned; [`ESP32-C6-LCD-emu`](ESP32-C6-LCD-emu), the
ESP32-C6-LCD-1.47 and the ESP32-C6-LCD-1.3 (`--board 1.3`) on esp32c6-rax, their LED and BOOT
button.

[`c6-mempool`](c6-mempool): the Bitcoin mempool on the ESP32-C6-LCD-1.3's screen, the blocks, fees
and difficulty mempool.space sends on its WebSocket, over Wi-Fi and TLS.

[`c6-waterfall`](c6-waterfall): the 2.4 GHz band as the ESP32-C6's own radio hears it, receive only,
its spectrum and waterfall on the ESP32-C6-LCD-1.3's screen. Derived from GPL projects, it is under
the GPL-3.0-or-later ([its licence](c6-waterfall/LICENSE)), unlike the rest.

The pictures of the pages in the boards' READMEs: the RP2040's captured from its emulator, the
ESP32-C6 boards' drawn on the PC by their firmware's own code with
[`screenshots`](screenshots) (`cargo run --release --bin esp32-c6-lcd-1-47`, `--bin
esp32-c6-lcd-1-3`, `--bin c6-mempool`).

BLIT comes from its upstream `master` by git until its next release (its API changed since 0.1.0,
and the epoch source of targets without atomic read-modify-write, which the RP2040 needs, came
after it).

The devenv at this root serves every board: from a board's folder,
`devenv shell -- cargo run --release` builds, flashes and shows the log (direnv loads the devenv
on `cd`).
