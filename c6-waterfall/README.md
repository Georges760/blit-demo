# c6-waterfall

The 2.4 GHz band as an ESP32-C6's own radio hears it, on a 1.3" LCD, in `no_std` Rust: the
receiver's raw I and Q samples at 80 MS/s, their spectrum computed on the chip, drawn with
[BLIT](https://crates.io/crates/blit-ui). It never transmits.

The page shows 2400 to 2483 MHz, some 0.35 MHz a column:

- on top the last sweep's spectrum, in decibels above the noise floor, each column's strongest
  level held above it and falling slowly;
- the Wi-Fi channels' numbers, 1 to 13, at their centres, the busiest one lit;
- the waterfall, the last sweep on top, 9 rows a second, some 15 seconds in all, in the spectrum's
  colours: the brighter the stronger.

A Wi-Fi channel shows as a band of some 18 MHz, Bluetooth and Zigbee as narrow marks.

Runs on the Heemol ESP32-C6 board with a 1.3" LCD, wired as the Waveshare
[ESP32-C6-LCD-1.3](../ESP32-C6-LCD-1.3), which has not run it yet.

## How it works

- `src/radio.rs`: esp-phy powers and calibrates the radio, without the Wi-Fi driver; the PLL is
  tuned to any megahertz, the baseband filter opened to its widest (some 54 MHz), and the
  baseband's dump engine writes the converters' output to memory, 25.6 µs at a time.
- `src/scan.rs`: two tunings (2421 and 2462 MHz) cover the band; each capture goes through
  [sdr-core](https://github.com/offlabelsilicon/esp32-sdr-rs)'s 256-point FFTs, and a row keeps the
  strongest level of each column, above a noise floor that follows the quietest quarter of the band.
- `src/waterfall.rs`: the rows, and two elements of our own for BLIT's CPU renderer, which write
  their pixels straight from them; `src/channels.rs`: how busy each Wi-Fi channel is;
  `src/gui.rs`: the page.

A row takes about 110 ms: 85 listening and computing (16 captures), 15 drawing, 11 sending the
pixels to the panel. The log says so every 2 seconds.

The samples land at `0x40840000`, 64 KB at most, in a bank of RAM lent to the dump engine
meanwhile: `capture.x` fails the link if the statics reach it.

## Limits

- The levels are relative: the gain is the receiver's own automatic one, nothing is calibrated in
  dBm.
- It hears a small part of the time, in snapshots: a short packet between two is missed.
- A transmitter very close saturates the receiver: the whole tuning (42 MHz) then lights up.
- Thin lines stay at 2400, 2440 and 2480 MHz, multiples of the 40 MHz crystal, and a faint wide one
  at each tuning's centre: the receiver's own.

## Building and flashing

The devenv of the repository's root brings Rust and probe-rs. From this folder:

```sh
devenv shell -- cargo run --release
```

`cargo run` flashes through the board's USB Serial/JTAG with probe-rs and shows the log.

## Credits and licence

GPL-3.0-or-later. The receiver's set-up and capture sequence comes from
[ESP-SDR](https://github.com/ESPARGOS/esp-sdr) (ESPARGOS, GPL-3.0-or-later), the FFT and the band's
spectrum from [esp32-sdr-rs](https://github.com/offlabelsilicon/esp32-sdr-rs) (GPL-3.0-or-later).
