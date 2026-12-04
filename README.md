# blit-demo

[BLIT](https://crates.io/crates/blit-ui), the immediate-mode UI toolkit, without `std` on small
boards with a screen: one firmware per board, each in its own folder, and [`common`](common),
what they share: the text system with its glyphs rendered at build time, the screen under BLIT
(a frame buffer in RAM, only the changed rectangles sent to the panel), widgets and colours.

| Folder | Board | MCU | Screen |
|---|---|---|---|
| [`ESP32C6`](ESP32C6) | Waveshare ESP32-C6-LCD-1.47 | ESP32-C6 (RISC-V, 160 MHz) | 1.47" ST7789, 172 x 320 |
| [`RP2040`](RP2040) | Waveshare RP2040-LCD-1.28 | RP2040 (Cortex-M0+, 125 MHz) | 1.28" GC9A01, 240 x 240 round; QMI8658 IMU |

The devenv at this root serves every board: from a board's folder,
`devenv shell -- cargo run --release` builds, flashes and shows the log (direnv loads the devenv
on `cd`).
