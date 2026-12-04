# ESP32-C6-LCD emulator

Waveshare's ESP32-C6-LCD-1.47 and ESP32-C6-LCD-1.3 on
[esp32c6-rax](https://github.com/GPTechinno/esp32c6-rax), running the firmware of
[`ESP32-C6-LCD-1.47`](../ESP32-C6-LCD-1.47) or [`ESP32-C6-LCD-1.3`](../ESP32-C6-LCD-1.3)
unmodified, in a BLIT window: the board drawn in 3D, the panel's picture on its face, turned by
dragging it (in its middle to tilt it, near its edge to spin it), its BOOT and RESET buttons, its
RGB LED's colour, the firmware's defmt log.

| ESP32-C6-LCD-1.47 | ESP32-C6-LCD-1.3 |
|:-:|:-:|
| ![The 1.47's window](docs/window-1.47.png) | ![The 1.3's window](docs/window-1.3.png) |

![The 1.47 from behind](docs/rear-1.47.png)

## The boards around the ESP32-C6

The two boards are the same but their panel: the ESP32-C6, its flash (8 MB on the 1.47, 4 MB on
the 1.3), and

- the **ST7789** on SPI2 (esp32c6-rax's model, its GDMA): its commands decoded from the bytes of
  each transfer, DC (GPIO15) and RST (GPIO21, which resets it when low), the window, the memory
  write and its address order, inversion, sleep, display on and off, in its 240 x 320 memory; the
  panel shows 172 x 320 of it from column 34 on the 1.47, 240 x 240 on the 1.3, wired RGB, true
  colours with inversion on;
- the **backlight** on GPIO22, the **WS2812** on GPIO8, its colour read from the RMT's pulses (a
  long high a 1), the **BOOT** button on GPIO9, **RESET** (the chip and the panel restart);
- the **USB** port, whose Serial/JTAG port carries esp-println's defmt frames, decoded with the
  firmware's table.

The rears are Waveshare's product photographs (`assets/rear-1.47.png` and `assets/rear-1.3.png`,
cut out of their `esp32-c6-touch-lcd-1.47-5.jpg` and `esp32-c6-lcd-1.3-4.jpg`, ±1.1 board units
across, a unit half the board's longer side; the 1.47's is of the ESP32-C6-Touch-LCD-1.47, the
touch version of the board): their alpha is the board's outline, which gives the 3D model its
shape, the USB-C at the screen's bottom. On the PCB's front sits the LCD module: on the 1.47 a
black module as large as the board, on the 1.3 a square one, its glass black on a steel frame.

## Running

From this folder, in the devenv of the repository's root, with the board's firmware built
(`cargo build --release` in `../ESP32-C6-LCD-1.47` or `../ESP32-C6-LCD-1.3`) and the ESP32-C6's
ROM, `esp32c6-rom.bin` of Espressif's QEMU, in `upstream/qemu-espressif/pc-bios/` of the workspace
(`--rom` otherwise):

```sh
devenv shell -- cargo run --release                   # the ESP32-C6-LCD-1.47
devenv shell -- cargo run --release -- --board 1.3    # the ESP32-C6-LCD-1.3
```

A firmware's ELF can follow instead of the board's build. `--headless --ms N` runs N ms of virtual
time and prints the log; `--tilt X,Y` and `--turn DEG` orient the board, `--press MS` presses BOOT,
`--screen-png FILE` (the panel's picture) and `--view-png FILE` (the 3D view) save pictures at the
end. The emulation runs at about 0.45 of real time (55 to 60 MIPS) on a desktop: the frames take
the firmware twice as long as on the board.
