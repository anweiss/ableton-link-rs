# Development

[Documentation index](README.md) | [Project README](../README.md)

Repository paths and shell commands below are relative to the repository root.

## Features

* **Link Classic**: Synchronizes tempo, beat and phase, with optional start/stop sync. Arrangement sync is not supported; see the [README](../README.md#architecture-at-a-glance) for mixed-peer limits
* **`no_std` Support**: Core types (`Beats`, `Tempo`, `Timeline`, `GhostXForm`, `StartStopState`, `NodeId`, phase math) work in `no_std` environments with `alloc`
* **Async/Await**: Built on Tokio for efficient asynchronous network operations
* **Cross-Platform**: Works on macOS, Linux, and Windows with platform-specific optimizations
* **Platform-Specific Timing**: High-resolution clocks using `mach_absolute_time` (macOS), `clock_gettime` (Linux), and `QueryPerformanceCounter` (Windows)
* **Session Management**: Automatic peer discovery, session state synchronization, and callbacks for tempo and peer audio-endpoint changes
* **Memory Safe**: Uses Rust's ownership system for safe concurrent networking. The package sets `unsafe_code = "deny"` in `[lints.rust]`, covering examples and tests as well as the library. Unix indexed multicast egress uses safe `rustix` APIs; Windows example console mode uses the dev-only `crossterm` wrapper. Darwin memberships use libc 0.2.191's native RFC 3678 types/constants instead of a repository-maintained ABI layout. Remaining narrowly scoped exceptions cover unicast egress options, Darwin indexed memberships, Unix topology descriptor registration and Windows topology notifications; this is not yet an entirely safe-Rust codebase
* **Ingress-Aware Discovery**: On Linux, macOS and Windows, managed discovery receives the OS interface index with each datagram and selects that interface's registered response socket, not a source-address prefix match. Raw topology notifications invalidate older leases even when the final interface snapshot is unchanged. Address-keyed groups retain duplicate-address adapters; memberships and egress select the interface by index. Optional `std` dependencies include `socket-pktinfo`, Unix `nix`, and Windows SDK bindings. See [discovery interface behavior and evidence](discovery-ingress.md) for platform fixtures and remaining limits
* **LinkAudio (optional)**: Stream PCM audio between Link peers, aligned to the shared beat grid. The `audio` feature implements this streaming path in safe Rust

## Architecture

Start with the [component and network diagrams](architecture.md) for how the
public API, managed discovery, clock measurement and optional audio transport
fit together. The tree below maps those components to source files.

```
ableton-link-rs
├── encoding.rs              # Wire encoding traits and primitives (no_std)
├── sync.rs                  # Poison-tolerant lock helpers (std)
├── link/                    # Core Link types and API
│   ├── mod.rs               # BasicLink, SessionState, ApiState
│   ├── beats.rs             # Beat position type (no_std)
│   ├── tempo.rs             # Tempo type (no_std)
│   ├── timeline.rs          # Timeline mapping (no_std)
│   ├── ghostxform.rs        # Ghost time transform (no_std)
│   ├── state.rs             # StartStopState, ClientState (no_std)
│   ├── node.rs              # NodeId (no_std), NodeState (std)
│   ├── encoding.rs          # Shared PayloadEntryHeader (no_std)
│   ├── phase.rs             # Phase calculations (no_std)
│   ├── median.rs            # Median filter (no_std)
│   ├── linear_regression.rs # Clock sync regression (no_std)
│   ├── error.rs             # Error types (no_std)
│   ├── controller.rs        # Session controller (std)
│   ├── sessions.rs          # Session management (std)
│   ├── measurement.rs       # Clock measurement (std)
│   ├── payload.rs           # Protocol encoding (std)
│   ├── pingresponder.rs     # Ping/pong responder (std)
│   ├── clock.rs             # Platform clocks (std); includes EspClock on target_os = "espidf"
│   └── ...
├── discovery/               # Peer discovery (std)
│   ├── gateway.rs           # Peer gateway
│   ├── messages.rs          # Protocol messages
│   ├── messenger.rs         # UDP messaging
│   ├── ingress_espidf.rs    # IPv4 UDP sockets bound to one ESP-IDF station
│   └── peers.rs             # Peer tracking
├── link_audio/              # LinkAudio subsystem (feature = "audio", no unsafe code)
│   ├── mod.rs               # Module docs and re-exports
│   ├── api.rs               # LinkAudio, LinkAudioSink, LinkAudioSource
│   ├── engine.rs            # UDP messenger, sink/source/main processors
│   ├── messages.rs          # v1 message framing ("chnnlsv" + 1)
│   ├── payload.rs           # Payload entries (__pi, chid, auca, aucb, _abu, sess, __ht)
│   ├── encoding.rs          # LinkAudio byte stream primitives
│   ├── channels.rs          # Discovered channel registry
│   ├── receivers.rs         # Peers requesting a sink's channel
│   ├── sink.rs              # Published channel + buffer handles
│   ├── source.rs            # Channel subscription
│   ├── codec.rs             # PCM encode/decode
│   ├── resizer.rs           # Chunking into message-sized buffers
│   ├── queue.rs             # Safe SPSC buffer pool
│   ├── buffer.rs            # Audio buffers and metadata
│   ├── beat_time_mapping.rs # Local ↔ session-global beat mapping
│   └── network_metrics.rs   # Ping/pong link quality filter
└── platform/                # Platform abstractions (std), including ESP-IDF Wi-Fi lifetime
```

On ESP-IDF, a lwIP callback retires the station lifetime on live IPv4 changes.
The portable 64-bit counters used by Link's tasks on Xtensa take
priority-inheriting ESP-IDF mutexes, not spin locks. The session peer count
uses a native atomic, and LinkAudio remains disabled on ESP-IDF.

## Feature Flags

| Feature | Default | Description |
|---------|---------|-------------|
| `std` | ✅ | Networking, peer discovery, and the async Link API |
| `audio` | ❌ | LinkAudio: publish and receive PCM audio channels over the Link session. Implies `std`. |

Without `std`, core timing types, math and wire encoding are available (requires `alloc`).

## Build Requirements

| Requirement | Version |
|-------------|---------|
| Rust | 1.87+ to use the library (enforced by `rust-version`); 1.88+ to run the test suite, which pulls `console-subscriber` |
| Tokio | 1.53.3+ with `std`, for `AsyncFd::register` (the replacement for the deprecated `AsyncFd::new`) |
| macOS | 10.15+ |
| Linux | glibc 2.28+; `libasound2-dev` for repository tests and examples that build Rodio |
| Windows | Windows 10+ |
| ESP32 timing core (`no_std`) | Espressif Rust toolchain |
| ESP32 standalone firmware | Espressif Rust toolchain, `ldproxy` and ESP-IDF; see [example settings and validation](../examples/esp32/README.md) |

Rodio is a development dependency for the RustHut and LinkAudio examples and
their shared playback helpers. Normal library builds, including those with the
`audio` feature, do not pull in Rodio, CPAL or ALSA through this crate. Repository
tests and example builds still resolve development dependencies, so Linux
contributors need `libasound2-dev` for those commands. The legacy `rodio` feature
is retained as an empty compatibility alias; it enables no library API or backend.

The `std` feature requires tokio 1.53.3 or newer. Discovery registers its
interface-change socket with `AsyncFd::register`, which older tokio releases do
not provide; it replaces the now-deprecated `AsyncFd::new`.

Linux and macOS networking enable both the `net` and `time` features of `rustix`,
including the time types used by its socket timeout helpers. This dependency
remains optional under `std`; `no_std` builds do not enable it.
Unused direct `async-trait`, `winapi`, and `mach2` dependencies have been removed.
The removed implicit `async-trait` and `triple_buffer` features require downstream
changes; see [source migration](migration.md).
`winapi` and `mach2` were non-optional
target dependencies and did not expose corresponding implicit crate features.
Platform implementations retain their used safe wrappers and Windows SDK
bindings; transitive dependencies of those wrappers are managed separately.

## Contributing

Contributions are welcome! This project uses [conventional commits](https://www.conventionalcommits.org/) for automated releases.

`Cargo.lock` is committed, and every dependency-resolving CI cargo invocation passes
`--locked`, so CI builds exactly the dependency versions in the lock file. A new upstream release
cannot change what CI compiles or turn an unrelated pull request red. A build that
would need to modify the lock file fails instead. If your change needs newer
dependencies, run `cargo update` (or `cargo update -p <crate>`) deliberately and
commit the resulting `Cargo.lock` in the same pull request so the bump is reviewed.

```bash
# Format
cargo fmt --all -- --check

# Lint
cargo clippy --all-targets --all-features --locked -- -D warnings

# Test (must be serial — tests share multicast port 20808)
# --all-features is required to exercise the optional `audio` (LinkAudio) module
cargo test --all --all-features --locked -- --nocapture --test-threads=1

# Verify no_std
cargo check --lib --no-default-features --locked

# Verify the default build (audio off) still compiles
cargo check --all-targets --locked

# Deterministic LinkAudio playback tests (no audio device or network needed)
cargo test --example link_audio --features audio --locked

# Validate the upstream porting backlog (stdlib only; watermark checks need the submodule)
python3 .github/scripts/validate-upstream-backlog.py
```

All CI checks must pass before merging to `main`.

The backlog validator requires Python 3.11+ for the standard-library `tomllib`
module. When changing Windows fixture scripts or automation, also run the
corresponding checks:

```bash
pwsh -NoLogo -NoProfile -File .github/scripts/test-discovery-ingress-windows-parser.ps1
node --test .github/scripts/test-upstream-automation.cjs
```

For agentic workflow source changes, use the pinned compiler and
[lock-file verification procedure](upstream-automation.md); never edit generated
locks by hand.

## Arrangement transport interoperability

The [stock-controller probe](../tests/fixtures/arrangement_transport.cpp)
reproduces the blockers in [#214](https://github.com/anweiss/ableton-link-rs/issues/214).
The expanded probe passed against Ableton/link `Link-5.0b3`
(`8f9252413a71008ed3aa3ecb466be2ae492e3352`) and upstream `master` at
`d24f3ed8c989ebb3620d10d2981ebde2e1169f80`, both using Asio
`8806a6803cde7054c3049d3666d3ec36786568c5`.

Given a newer Classic stop and an older arrangement-authorized play, an
arrangement-enabled observer ends stopped if the Classic command arrives first
but playing if the arrangement command arrives first. Repeating the same valid announcements does
not reconcile the observers. Two relay workarounds converge by changing playback
semantics:

| Relay workaround | Stock behavior in both arrival orders |
| --- | --- |
| Attach an arrangement with the same timestamp as the unchanged Classic stop | Arrangement observers accept the stop they would otherwise ignore. |
| Replay the arrangement play and its timeline with a newer timestamp than the Classic stop | Classic observers restart, overwriting the later user-issued stop. |

Separately, moving only the arrangement timestamp can move the mapped beat
origin when the clock rates differ. Matching the wire bytes does not fix the
transport ordering or anchor mapping.

Run this controller-level probe from the Rust repository root on macOS with
Apple Clang. The command uses the macOS SDK's `htonll`/`ntohll` definitions;
it has not been validated on Linux or Windows. Use one of the verified
Ableton/link revisions and initialize the Asio revision it pins:

```bash
(
  set -eu
  link=/path/to/Ableton/link
  revision=d24f3ed8c989ebb3620d10d2981ebde2e1169f80
  git -C "$link" switch --detach "$revision"
  git -C "$link" submodule update --init --checkout modules/asio-standalone
  test "$(git -C "$link" rev-parse HEAD)" = "$revision"
  test "$(git -C "$link/modules/asio-standalone" rev-parse HEAD)" = 8806a6803cde7054c3049d3666d3ec36786568c5
  git -C "$link" diff --exit-code HEAD --
  git -C "$link/modules/asio-standalone" diff --exit-code HEAD --
  asio="$link/modules/asio-standalone/asio/include"
  mkdir -p target/arrangement-probe
  c++ -std=c++17 -DASIO_STANDALONE -DCATCH_CONFIG_NO_POSIX_SIGNALS \
    -Wno-multichar -I"$link" -I"$link/include" -I"$link/third_party/catch" -I"$asio" \
    tests/fixtures/arrangement_transport.cpp "$link/src/ableton/test/catch/CatchMain.cpp" \
    -pthread -o target/arrangement-probe/transport
  target/arrangement-probe/transport '[rust-port-probe]'
)
```

Passing reproduces the upstream limitations; it does not validate network
transport or a Rust port. Revisit the port when the mixed ordering and anchor
behavior can be tested without relying on changes to an unmodified peer.
