# blit-demo

[BLIT](https://crates.io/crates/blit-ui), the immediate-mode UI toolkit, without `std` on small
boards with a screen: one firmware per board, each in its own folder.

| Folder | Board | MCU | Screen |
|---|---|---|---|
| [`ESP32C6`](ESP32C6) | Waveshare ESP32-C6-LCD-1.47 | ESP32-C6 (RISC-V, 160 MHz) | 1.47" ST7789, 172 x 320 |

The devenv at this root serves every board: from a board's folder,
`devenv shell -- cargo run --release` builds, flashes and shows the log (direnv loads the devenv
on `cd`).
