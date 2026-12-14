# Building and running examples

[Documentation index](README.md) | [Project README](../README.md)

Repository paths and shell commands below are relative to the repository root.

```bash
# Clone the repository
git clone https://github.com/anweiss/ableton-link-rs.git
cd ableton-link-rs

# Build the project
cargo build

# Run the RustHut example
cargo run --example rusthut

# Run the LinkAudio example (requires the optional audio feature).
# The second argument selects which remote channel to subscribe to by
# (case-insensitive) substring; it defaults to "main".
cargo run --features audio --example link_audio -- my-peer-name main

# Run the platform optimizations demo
cargo run --example platform_demo
```

For LinkAudio playback, latency settings and receive-only mode, see
[LinkAudio integration and playback](api.md#linkaudio-feature--audio).
For platform dependencies, see [build requirements](development.md#build-requirements).

## Running RustHut in Docker

```bash
docker build -t rusthut-app .
docker run -it --network host rusthut-app
```

Host networking is required for Ableton Link peer discovery across the network.

## ESP32

The timing core builds without `std` on ESP32. The standalone Wi-Fi demo is
blocked on ESP-IDF support in managed discovery.
See [`examples/esp32/README.md`](../examples/esp32/README.md) for the core check
and the firmware setup notes.

## RustHut Controls

| Key | Action |
|-----|--------|
| `a` | Enable/disable Link |
| `space` | Start/stop playback |
| `w` / `e` | Decrease / increase tempo |
| `r` / `t` | Decrease / increase quantum |
| `s` | Enable/disable start/stop sync |
| `q` | Quit |
