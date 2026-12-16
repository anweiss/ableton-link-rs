# Changelog

## [0.4.2](https://github.com/anweiss/ableton-link-rs/compare/v0.4.1...v0.4.2) (2026-12-16)


### Bug Fixes

* restore the ESP32 Wi-Fi example build and discovery ([bf9d18e](https://github.com/anweiss/ableton-link-rs/commit/bf9d18e2bbd2338451a1d1d8528da1a7718aeeca))


### Documentation

* define discovery ingress support boundaries ([#237](https://github.com/anweiss/ableton-link-rs/issues/237)) ([06b4383](https://github.com/anweiss/ableton-link-rs/commit/06b438343dc5fa3a55fa95e9e13d20990522d007))


### Tests

* reproduce stock arrangement transport disagreement ([#238](https://github.com/anweiss/ableton-link-rs/issues/238)) ([76af485](https://github.com/anweiss/ableton-link-rs/commit/76af4856cd2216583c5bf67321e4f7044f0f83ff))
* verify stock arrangement relay tradeoffs ([#248](https://github.com/anweiss/ableton-link-rs/issues/248)) ([bbf09d6](https://github.com/anweiss/ableton-link-rs/commit/bbf09d6530d981621931885b0223603c9ea610ae))


### CI/CD

* **deps:** bump dtolnay/rust-toolchain from 683b588c487a69d01f6c6ddf40f036ff682cc2c8 to d915a31d3cb64096b97269d1c7dd6373c82e7d31 ([#242](https://github.com/anweiss/ableton-link-rs/issues/242)) ([8ce4d17](https://github.com/anweiss/ableton-link-rs/commit/8ce4d17f0e01b4704b2fe761ae7a28fde7067d9e))
* **deps:** bump googleapis/release-please-action from 5.0.0 to 5.0.3 ([#241](https://github.com/anweiss/ableton-link-rs/issues/241)) ([89a95a7](https://github.com/anweiss/ableton-link-rs/commit/89a95a7fce7cbcd2f3b55ad6b7696683efa19784))

## [0.4.1](https://github.com/anweiss/ableton-link-rs/compare/v0.4.0...v0.4.1) (2026-12-15)


### Bug Fixes

* **deps:** keep rodio out of library consumers ([#217](https://github.com/anweiss/ableton-link-rs/issues/217)) ([71b6962](https://github.com/anweiss/ableton-link-rs/commit/71b6962dc1ace0801319c39467cee350eeed608b))
* **deps:** replace yanked lockfile entries ([#236](https://github.com/anweiss/ableton-link-rs/issues/236)) ([10f9425](https://github.com/anweiss/ableton-link-rs/commit/10f942599c65232814c6033b9fa9b22b82de2703))
* **deps:** restore ESP32 timing-core builds ([#219](https://github.com/anweiss/ableton-link-rs/issues/219)) ([34a60e6](https://github.com/anweiss/ableton-link-rs/commit/34a60e6c0dc6443d846f78f69a8ee8607b7d13a9))
* keep measurement receivers alive after transient errors ([#234](https://github.com/anweiss/ableton-link-rs/issues/234)) ([504516d](https://github.com/anweiss/ableton-link-rs/commit/504516ddf12150dcc6ef87e1163ada0a4429cf35)), closes [#229](https://github.com/anweiss/ableton-link-rs/issues/229)
* preserve Classic transport and harden discovery ([#235](https://github.com/anweiss/ableton-link-rs/issues/235)) ([20b14ee](https://github.com/anweiss/ableton-link-rs/commit/20b14ee76230a0d6e9cf96a3f082e329253babad)), closes [#230](https://github.com/anweiss/ableton-link-rs/issues/230) [#231](https://github.com/anweiss/ableton-link-rs/issues/231)
* restore the required Cargo audit ([#225](https://github.com/anweiss/ableton-link-rs/issues/225)) ([7563953](https://github.com/anweiss/ableton-link-rs/commit/7563953371c9732f5e492556a7b43d95affb458d))


### Documentation

* add architecture and network diagrams ([#207](https://github.com/anweiss/ableton-link-rs/issues/207)) ([0c99c98](https://github.com/anweiss/ableton-link-rs/commit/0c99c98547cd12aa0335b2211bcef7cb478e1501))


### CI/CD

* apply the same wire-proof rule when selecting upstream ports ([#226](https://github.com/anweiss/ableton-link-rs/issues/226)) ([c8b3201](https://github.com/anweiss/ableton-link-rs/commit/c8b32017c1d6d3c9729e9231465b3f1a8846ba82))
* **deps:** Bump actions/create-github-app-token from 3.3.0 to 3.4.0 ([#216](https://github.com/anweiss/ableton-link-rs/issues/216)) ([60b95de](https://github.com/anweiss/ableton-link-rs/commit/60b95de3ea78bd33a1768d67a9e64d5819f058f3))

## [0.4.0](https://github.com/anweiss/ableton-link-rs/compare/v0.3.0...v0.4.0) (2026-11-10)

### Highlights

- More reliable discovery, reconnects and session handoffs on multi-interface networks.
- Safer state capture and commits, with explicit audio-commit acknowledgments and owned background tasks.
- Better LinkAudio playback buffering, recovery fades and diagnostics.
- Fixes for clock, tempo and beat-boundary edge cases.

### Upgrading

This release includes source-breaking API changes and requires Rust 1.87+.
See the [migration guide](https://github.com/anweiss/ableton-link-rs/blob/d69ea3e562f434e2b800f13270e0df83b436e925/docs/migration.md)
and [API reference](https://github.com/anweiss/ableton-link-rs/blob/d69ea3e562f434e2b800f13270e0df83b436e925/docs/api.md)
before upgrading from 0.3.

## [0.3.0](https://github.com/anweiss/ableton-link-rs/compare/v0.2.0...v0.3.0) (2026-08-10)


### ⚠ BREAKING CHANGES

* crate no longer re-exports bincode types. Bumping version to 0.3.0.

### Features

* add ESP32 example and platform support ([#28](https://github.com/anweiss/ableton-link-rs/issues/28)) ([3e50dbf](https://github.com/anweiss/ableton-link-rs/commit/3e50dbf0f2d3d82615459e5339d2b641aa9704ce))
* **audio:** port the upstream LinkAudio subsystem behind an optional `audio` feature ([#70](https://github.com/anweiss/ableton-link-rs/issues/70)) ([9354d0e](https://github.com/anweiss/ableton-link-rs/commit/9354d0eb5e7e783bf61794ff2e5f113648ac3b38))
* **ci:** add agentic workflows to track upstream Ableton Link ([#53](https://github.com/anweiss/ableton-link-rs/issues/53)) ([6a2d128](https://github.com/anweiss/ableton-link-rs/commit/6a2d128dc9b234148c578bafd6196679401f4480))


### Bug Fixes

* add conventional commit prefixes to dependabot config ([#29](https://github.com/anweiss/ableton-link-rs/issues/29)) ([61ac355](https://github.com/anweiss/ableton-link-rs/commit/61ac355b174d5bf3472bdee29e621887082c6024))
* add explicit permissions to CI and conventional-commits workflows ([#12](https://github.com/anweiss/ableton-link-rs/issues/12)) ([ed03e71](https://github.com/anweiss/ableton-link-rs/commit/ed03e713c67b94a7cc50009231f6fcaf3a54f2c8))
* **ci:** let the port workflow actually push the submodule bump ([#58](https://github.com/anweiss/ableton-link-rs/issues/58)) ([e22588b](https://github.com/anweiss/ableton-link-rs/commit/e22588be0484a2213c279a6c25f2edfccc492dd9))
* **ci:** make port PR titles pass the conventional commit check ([#60](https://github.com/anweiss/ableton-link-rs/issues/60)) ([7575f52](https://github.com/anweiss/ableton-link-rs/commit/7575f5294f3e7eeb9e47217abca78509b14b5ece))
* **ci:** make the triage coverage check mechanical instead of asserted ([#63](https://github.com/anweiss/ableton-link-rs/issues/63)) ([4c97a8f](https://github.com/anweiss/ableton-link-rs/commit/4c97a8fea0104c92aa06fb23f1d80d2af54ca94e))
* **ci:** retrigger CI/audit/convcommit on release-please PRs via workflow_dispatch ([#37](https://github.com/anweiss/ableton-link-rs/issues/37)) ([88fd478](https://github.com/anweiss/ableton-link-rs/commit/88fd478256df74ddea3e3dc13cbfd7d089e104ea))
* **ci:** revert retrigger to PAT-based close/reopen for bot PRs ([#38](https://github.com/anweiss/ableton-link-rs/issues/38)) ([ac55037](https://github.com/anweiss/ableton-link-rs/commit/ac5503759c04f3141487a69f8a37c6040dee9098))
* **ci:** stop the watermark retiring commits that were never ported ([#61](https://github.com/anweiss/ableton-link-rs/issues/61)) ([63eb49a](https://github.com/anweiss/ableton-link-rs/commit/63eb49af2702d31d9b18fe72c33b5c233bca0de9))
* **ci:** stop upstream drift script dying with SIGPIPE ([#55](https://github.com/anweiss/ableton-link-rs/issues/55)) ([fa7993a](https://github.com/anweiss/ableton-link-rs/commit/fa7993ad7a6e76502850b212d881e4c229355b55))
* correct dependabot package ecosystems ([#16](https://github.com/anweiss/ableton-link-rs/issues/16)) ([9112dc7](https://github.com/anweiss/ableton-link-rs/commit/9112dc7abd22ad29b49f21c2c82df4b58837b1b7))
* **discovery:** propagate socket bind errors instead of panicking ([#43](https://github.com/anweiss/ableton-link-rs/issues/43)) ([a20616d](https://github.com/anweiss/ableton-link-rs/commit/a20616dd79dff954f6c526e344ae783d948d6b5b)), closes [#42](https://github.com/anweiss/ableton-link-rs/issues/42)
* enable SO_REUSEPORT on multicast discovery sockets ([3655b93](https://github.com/anweiss/ableton-link-rs/commit/3655b935c6c26e9a5f8c61327aae122d97643b94))
* handle UDP send failures when announcing peer state ([#69](https://github.com/anweiss/ableton-link-rs/issues/69)) ([8af0c42](https://github.com/anweiss/ableton-link-rs/commit/8af0c4280cac62065ca0003f4ee3443351e9aa26))
* iterate map values to satisfy clippy::for_kv_map ([#52](https://github.com/anweiss/ableton-link-rs/issues/52)) ([2b39845](https://github.com/anweiss/ableton-link-rs/commit/2b39845be0c1483a9b7345d8515f0993d3b58210))
* join and send discovery on every usable IPv4 interface ([#51](https://github.com/anweiss/ableton-link-rs/issues/51)) ([abcf815](https://github.com/anweiss/ableton-link-rs/commit/abcf81591777c479b55b22a145b33280c52a8ddf))
* output NodeId bytes as hex with 0x prefix in Display ([#64](https://github.com/anweiss/ableton-link-rs/issues/64)) ([9d51950](https://github.com/anweiss/ableton-link-rs/commit/9d5195055b00ebe0a1d21a5fb791115ca30cf651))
* pin 3rd party actions to commit SHAs ([95106d0](https://github.com/anweiss/ableton-link-rs/commit/95106d08829fe4b0fcfadae299802404b9f239d1))
* remove custom CodeQL workflow (default setup already configured) ([34f3c45](https://github.com/anweiss/ableton-link-rs/commit/34f3c453172bb52ec0a5f9dc2671000ae907feef))
* resolve CI failures (clippy, security-audit, codeql) ([b5fdfdd](https://github.com/anweiss/ableton-link-rs/commit/b5fdfdd4c8eb84c468350e4af7096e291f23b8b0))
* suppress panic output in null-byte thread name test ([#15](https://github.com/anweiss/ableton-link-rs/issues/15)) ([3ea6152](https://github.com/anweiss/ableton-link-rs/commit/3ea61523bab012e6086a75ddf3ff196fa4e6837d))


### Miscellaneous Chores

* release 0.3.0 ([f82f72c](https://github.com/anweiss/ableton-link-rs/commit/f82f72c4ab9c29ab83213cffa6f89eeaff25dd00))


### Code Refactoring

* replace sunset bincode with internal encoding module ([#36](https://github.com/anweiss/ableton-link-rs/issues/36)) ([be70eef](https://github.com/anweiss/ableton-link-rs/commit/be70eef3664ba4ad9bff1f9a0c58457859cc243c))

## [0.2.0](https://github.com/anweiss/ableton-link-rs/compare/v0.1.2...v0.2.0) (2026-04-07)


### Features

* add no_std support with alloc ([8cb0d91](https://github.com/anweiss/ableton-link-rs/commit/8cb0d9109ae948d5d3e47a485158d864ecf8a8af))
* add no_std support with alloc ([#9](https://github.com/anweiss/ableton-link-rs/issues/9)) ([8cb0d91](https://github.com/anweiss/ableton-link-rs/commit/8cb0d9109ae948d5d3e47a485158d864ecf8a8af))


### Bug Fixes

* auto-retrigger CI for release-please PRs ([#11](https://github.com/anweiss/ableton-link-rs/issues/11)) ([10b42cd](https://github.com/anweiss/ableton-link-rs/commit/10b42cd3a3cb222636729d82fd8de70d8212e306))
