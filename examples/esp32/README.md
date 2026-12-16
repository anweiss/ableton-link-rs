# Ableton Link — ESP32 Example

The standalone firmware targets the original Xtensa ESP32, using ESP-IDF 5.3
and the board's default IPv4 Wi-Fi station. The `audio` feature and multi-interface
discovery are not supported on ESP-IDF. The hosted check verifies the
project structure and dependency resolution, not the firmware or Wi-Fi.

The timing-only core does build without `std`. From the repository root with
the Espressif Rust toolchain installed:

```bash
cargo +esp check -Z build-std=core,alloc --lib --locked --no-default-features --target xtensa-esp32-espidf
```

This is a port of the [C++ ESP32 example](https://github.com/Ableton/link/tree/master/examples/esp32).

## What it does

1. Initialises ESP-IDF (logging, NVS, networking, event loop)
2. Connects to a WiFi access point
3. Creates a `BasicLink` session at 120 BPM and enables Link discovery
4. Prints peer count, tempo and beat position once per second
5. Blinks GPIO2 (on-board LED on most dev-kits) when the Link phase is
   near the start of a bar (phase < 0.1)
6. Recreates the Link instance after a station disconnect or IPv4 address
   change, including reconnects that reuse the same address.

## Prerequisites

Use an ESP32 board with at least 2 MiB of flash.

| Tool | Install |
|------|---------|
| **espup** | `cargo install espup && espup install` |
| **ldproxy** | `cargo install ldproxy` |
| **espflash** | `cargo install espflash` |
| **Rust ESP toolchain** | Installed automatically by `espup install` |

> `espup install` downloads the Xtensa Rust toolchain. The first Cargo build
> downloads ESP-IDF and its tools.
> Make sure you source the generated export file (e.g. `. ~/export-esp.sh`)
> before building.

## Configure WiFi

Edit `src/main.rs` and set your network credentials:

```rust
const WIFI_SSID: &str = "your-ssid";
const WIFI_PASS: &str = "your-password";
```

## Build

```bash
cd examples/esp32
cargo build
```

The first build downloads and compiles ESP-IDF — this can take 10-20 minutes.
Subsequent builds are much faster.

Cargo generates a local lockfile. It is not checked in because updating the
library's version would also require updating the example's path dependency.

Keep the example and library on the same `esp-idf-svc` version series. The
example imports its HAL and system bindings through that crate, so Cargo uses
one ESP-IDF stack.

The dev profile optimizes for size to fit the ESP32 flash-mapped instruction
region. The checked-in `sdkconfig.defaults` sets main and pthread stack sizes,
VFS `select`, IPv4 and reusable UDP sockets. The example
mounts ESP-IDF `eventfd` before creating Link's Tokio reactor. Its station
guard retires discovery leases on disconnect and on live lwIP address changes,
even if DHCP restores the old address before ESP-IDF reports lost IP. The
firmware drops the old controller and sockets before attaching again. lwIP
restricts discovery, managed timing measurements, and shutdown announcements
to the station; the multicast socket is also bound to the Link group. ESP-IDF
uses these socket bindings rather than per-packet destination metadata. The
Linux, macOS and Windows packet-metadata paths do not change.

## Flash & Monitor

Use the checked-in partition table: its 1920 KiB factory app partition fits the
Rust image on 2 MiB of flash. `esp-idf-sys` generates an SDK partition table for
its own build; `espflash` must use `partitions.csv` instead.

```bash
espflash flash --partition-table partitions.csv \
  target/xtensa-esp32-espidf/debug/link-esp32-example --monitor
```

Or uncomment the `runner` line in `.cargo/config.toml` and use:

```bash
cargo run
```

## Expected behaviour

* **Serial output** (at 115200 baud):
  ```
  INFO  — Ableton Link ESP32 Example
  INFO  — Link enabled at 120 BPM
  INFO  — peers: 0 | tempo: 120.0 BPM | beat: 12.34 | phase: 0.34
  INFO  — peers: 1 | tempo: 120.0 BPM | beat: 16.78 | phase: 0.78
  ```
* **LED** on GPIO2 flashes briefly at the start of every 4-beat bar.
* Launch Ableton Live (or any Link-compatible app) on the same network:
  the peer count should increase and tempos should synchronise.

## On-device check

The firmware cross-build does not verify radio behavior. For [#228], flash an
ESP32 and check the following alongside a second Link peer on the same Wi-Fi:

1. Verify both peers see each other. Change tempo on the desktop and verify
   that the ESP32 reports the new tempo.
2. Capture traffic at the peer and verify the ESP32's discovery response and
   measurement reply use the address and port it advertised.
3. Interrupt Wi-Fi, then restore it. Verify the ESP32 reports a station
   restart, the peer count recovers without a board reset, and tempo sync works
   again. Repeat with the same DHCP address.

[#228]: https://github.com/anweiss/ableton-link-rs/issues/228

## Troubleshooting

* **Build fails with "esp toolchain not found"** — run `espup install` and
  source the export script.
* **WiFi won't connect** — double-check SSID/password; ensure the ESP32 is
  in range of a 2.4 GHz network.
* **No peers detected** — make sure the ESP32 and the other Link peers are
  on the same subnet and that multicast traffic is not blocked.
