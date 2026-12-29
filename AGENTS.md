# sparkle

A Bluetooth controller for Positive Grid Spark guitar amps, running on the
Raspberry Pi Pico 2 W (RP2350 + CYW43439). `no_std` Rust on Embassy, with
TrouBLE as the BLE host. See [TODO.md](TODO.md) for what's left.

**Status:** ported from an ESP32 version in December 2026. It works with a
Spark 2, but not yet with a Spark 40.

## Rules

- Don't commit or push in git.
- Pure Rust: no C dependencies, `bindgen`, or scripts in other languages. The
  only exception is the closed firmware in `cyw43-firmware/`, which runs on the
  wireless chip.

## Layout

- `crates/spark-protocol/`: the amp's message format. No hardware dependencies, so it
  is tested on the host.
- `crates/amp-list/`: which amps are nearby, and which is selected. Also tested on the
  host.
- `crates/touch-calibration/`: works out the touch calibration from four taps, and its
  stored format. Also tested on the host.
- `src/main.rs`: pin assignments, and the `COMMANDS`, `SELECTION` and `STATUS`
  that connect the tasks.
- `src/radio.rs`: brings up the CYW43439 as a BLE controller.
- `src/ble.rs`: scan, connect to the selected amp, exchange messages, reconnect.
  It keeps scanning a little while connected, to keep the list up to date.
- `src/ui.rs`: `Status`, the screen layout, and which button is where. Doesn't
  touch the hardware, so it can be rendered on a PC.
- `src/display.rs`: drives the 480x320 ST7796S over SPI0.
- `src/touch.rs`: reads the XPT2046 resistive touch controller over SPI1, and
  passes on taps on the buttons. Also runs the calibration, on
  the first start or if the screen is held during startup.
- `src/storage.rs`: keeps the calibration in flash.
- `cyw43-firmware/`: embedded at compile time. Keep it in git (flakes only see
  tracked files), along with its licence.

## Commands

Run these in the dev shell (`direnv allow`, or `nix develop`).

    cargo build --release
    cargo run --release     # flash and log through a debug probe
    cargo usb               # flash in BOOTSEL mode, no logs
    cargo clippy --workspace -- -D warnings
    cargo test -p amp-list -p spark-protocol -p touch-calibration \
        --target x86_64-unknown-linux-gnu
    nix flake check         # build, clippy, rustfmt and tests
    nix build               # result/sparkle.elf and result/sparkle.uf2

The default target is `thumbv8m.main-none-eabihf`, so host tests need
`--target`. Flakes can't see new files until they are added to git.

## Dependencies

The crates.io releases of `cyw43` and `trouble-host` need different versions of
`bt-hci`, so `[patch.crates-io]` pins git revisions. Update them together,
starting from `examples/rp-pico-2-w/Cargo.toml` in the TrouBLE repo. Don't copy
that example's `build.rs`: it downloads firmware from a moving branch, and one
of its URLs was a 404 when we ported.

If the firmware is updated, take it from the pinned Embassy revision.

`flake.nix` creates an empty `README.md` in the vendor directory because
`trouble-host` includes one from outside its crate.

## Hardware

- The wiring is in [README.md](README.md). Keep it in step with `src/main.rs`.
  It was chosen during the port and hasn't been checked on real hardware.
- Settings are kept in the last 4 KiB sector of flash, which `memory.x` leaves
  out of the program's space. Only write to it while the radio is off: flash
  writes stop everything else, interrupts included.
- GPIO 23, 24, 25 and 29 are wired to the wireless chip. PIO0 and DMA channels
  0 and 1 drive it.
- Display writes block the executor, for roughly 40 ms per full redraw
  (calculated from the SPI speed). After startup only the parts that
  changed are redrawn.

## Spark protocol

- BLE service `0xFFC0`; write commands to `0xFFC1`; notifications on `0xFFC2`.
- Block: `01 FE 00 00`, direction (`53 FE` to the amp, `41 FF` from it), total
  length, 9 zero bytes, then a chunk.
- Chunk: `F0 01`, sequence, checksum (XOR of the packed payload), command,
  subcommand, packed payload, `F7`.
- Packing: each group of up to 7 bytes follows a byte holding their high bits.
- The Spark 2 sometimes sends chunks without the block header.
- Known messages:
  - `02 11` gets the name, and `03 11` is the reply.
  - `02 10` gets the hardware preset, and `03 10` is the reply. `03 38` is sent
    when it's changed on the amp. The payload of both is a flag, 1 if the
    settings aren't a stored preset's, and `preset - 1`, or `7F` for none. This
    comes from the SparkIO and SparkBox projects, and we haven't tested it.
  - `01 38` sets the hardware preset, with payload `00, preset - 1`.
- The encoder matched the ESP32 version's output, which did work with an amp.
  Messages split over several chunks aren't supported.
