# c6-mempool

The Bitcoin mempool on an ESP32-C6 with a 1.3" LCD, in `no_std` Rust: what
[mempool.space](https://mempool.space) sends on its WebSocket, over Wi-Fi and TLS 1.3, drawn with
[BLIT](https://crates.io/crates/blit-ui).

| Connecting | The page |
|:-:|:-:|
| ![Connecting](docs/connecting.png) | ![The page](docs/page.png) |

Drawn on the PC by the firmware's own `gui.rs` ([`screenshots`](../screenshots)), from messages
mempool.space sent.

- On top the virtual bytes entering the mempool each second; the dot is green while the connection
  is live.
- The blocks from the oldest to the latest to come, the line being now. The last two mined on its
  left: height, median fee rate, transactions, pool and age. The next two on its right, in green:
  when they should be found, their median fee rate, transactions, range of fee rates and fees. When
  a block is found, all of them slide to the left and it crosses the line.
- The fee rates advised to be mined in an hour, in half an hour, in the next block.
- The mempool's memory, of the server's limit, and its transactions.
- The difficulty period: the change expected at its end, the blocks left, how much of it is over.

Runs on the Heemol ESP32-C6 board with a 1.3" LCD, wired as the Waveshare
[ESP32-C6-LCD-1.3](../ESP32-C6-LCD-1.3), which has not run it yet.

## The Wi-Fi network

Its name and password come from the build's environment, `WIFI_SSID` and `WIFI_PASSWORD` (no
password: an open network). The devenv reads them from a `.env` file at the repository's root,
to keep out of git (`.git/info/exclude`):

```sh
WIFI_SSID="the network"
WIFI_PASSWORD="its password"
```

`devenv.nix` is tracked by git: not the place for a password. The ESP32-C6 only hears 2.4 GHz
networks, and the firmware holds the password in clear.

## Building and flashing

The devenv of the repository's root brings Rust and probe-rs. From this folder:

```sh
devenv shell -- cargo run --release
```

`cargo run` flashes through the board's USB Serial/JTAG with probe-rs and shows the log.

## How it works

- `src/net.rs`: joins the network, asks the time by NTP, opens TLS 1.3 (embedded-tls) and checks
  the server's certificate: its chain up to a root of `certs/`, its name, its dates. Any failure is
  written on the page, and tried again 5 seconds later.
- `src/feed.rs`: the WebSocket (edge-http, edge-ws). One request, `want` the blocks, the statistics
  and the blocks to come; the server then speaks by itself, every few seconds and at each block.
- `src/mempool.rs`: the messages' JSON, read as it comes (picojson): the first one is some 19 KB
  and is never held whole. Its tests run on the PC, on the messages of `messages/`:
  `cargo test --bin c6-mempool` in `screenshots`.
- `src/gui.rs`: the page.

mempool.space's certificate is under Sectigo today. If it moves to an authority `certs/` does not
hold, the page says "certificate refused": add the new root there and to `ROOTS`.
