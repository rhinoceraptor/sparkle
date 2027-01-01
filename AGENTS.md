# sparkle

A Bluetooth controller for Positive Grid Spark guitar amps, running on the
Raspberry Pi Pico 2 W (RP2350 + CYW43439). `no_std` Rust on Embassy, with
TrouBLE as the BLE host. See [TODO.md](TODO.md) for what's left.

**Status:** ported from an ESP32 version in December 2026. It works with a
Spark 2 and a Spark 40. [TODO.md](TODO.md) has what hasn't been tried yet.

## Rules

- Don't commit or push in git.
- Pure Rust: no C dependencies, `bindgen`, or scripts in other languages. The
  only exception is the closed firmware in `cyw43-firmware/`, which runs on the
  wireless chip.

## Layout

- `crates/spark-protocol/`: the amp's message format. No hardware dependencies, so it
  is tested on the host.
- `crates/amp-list/`: which amps are nearby, which is selected, and which two have a
  link: a connection that's kept open. Also tested on the host.
- `crates/ui/`: what's on the screen, and what tapping it, the footswitches and the
  knob do. Doesn't touch the hardware, so it's tested on the host, and can be rendered
  there. `lib.rs` has `Ui`, the state for one amp, which doesn't draw anything.
  `screens.rs` keeps one for each link. `views.rs`, `dials.rs` and `tuner.rs` turn it
  into [Buoyant](https://crates.io/crates/buoyant) views, always for the whole screen.
  `button.rs` records where the layout puts the buttons, to find what's touched.
  `canvas.rs` draws in memory and only sends what's different to the display.
  `symbols/` has a BMP for every model. The user draws these, so don't overwrite
  them. New models need one too, and a line in `symbols.rs`.
- `src/main.rs`: pin assignments, and the `REQUESTS`, `SELECTION`, `STATUS` and
  `INPUTS` that connect the tasks. Also binds the interrupt that all GPIO pins share.
- `src/commands.rs`: the queue of commands for the amp on each link. Turning a dial further
  replaces what's still waiting.
- `src/radio.rs`: brings up the CYW43439 as a BLE controller.
- `src/ble.rs`: one task scans and connects, as only one of those is possible at a
  time, and one for each link exchanges messages. It keeps scanning a little while
  connected, to keep the list up to date.
- `src/display.rs`: drives the 480x320 ST7796S over SPI0, and runs the user
  interface on it.
- `src/touch.rs`: reads the FT6336U capacitive touch controller over I2C1, and
  passes on touches. Its positions are in portrait pixels, so turning them has to match
  the orientation in `display.rs`.
- `src/leds.rs`: drives the footswitches' LEDs. `Screens::lights` says which are on.
- `src/controls.rs`: reads the footswitches and the knob, and tells short presses
  from long ones.
- `cyw43-firmware/`: embedded at compile time. Keep it in git (flakes only see
  tracked files), along with its licence.

## Commands

Run these in the dev shell (`direnv allow`, or `nix develop`).

    cargo build --release
    cargo run --release     # flash and log through a debug probe
    cargo usb               # flash in BOOTSEL mode, no logs
    cargo clippy --workspace -- -D warnings
    cargo test -p amp-list -p spark-protocol -p ui \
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
  It was chosen during the port, and works on real hardware, except that the
  footswitches, their LEDs and the knob haven't been tried yet. Only GP28 is free.
- Power comes from USB, or from a 5V supply on VSYS, but never both at once: there's no
  diode between them.
- The display module runs on VSYS, about 5V, for a brighter backlight. It pulls the I2C pins up to
  its supply, so each needs a 22 kΩ resistor to ground. Without those, it has to run on
  3.3V.
- GPIO 23, 24, 25 and 29 are wired to the wireless chip. PIO0 and DMA channels
  0 and 1 drive it. PIO1 follows the knob, whose CLK and DT need consecutive pins.
- Drawing and display writes block the executor. Each time, everything is drawn in
  memory, in bands of 64 lines, and only the 16x16 tiles that changed are sent. How long
  that takes hasn't been measured on the hardware yet.
- A framebuffer for the whole screen (300 KB) doesn't fit: `main` alone needs about
  92 KB of stack, and the Bluetooth host another 34 KB.

## Spark protocol

- BLE service `0xFFC0`; write commands to `0xFFC1`; notifications on `0xFFC2`.
- Block: `01 FE 00 00`, direction (`53 FE` to the amp, `41 FF` from it), total
  length, 9 zero bytes, then chunks. The Spark 40 fills blocks up: they can hold
  several chunks, and end or start in the middle of one.
- Chunk: `F0 01`, sequence, checksum (XOR of the packed payload), command,
  subcommand, packed payload, `F7`.
- Packing: each group of up to 7 bytes follows a byte holding their high bits.
- The Spark 2 sends chunks without the block header.
- We send one command at a time, and wait for the reply. `04 xx` confirms `01 xx`.
- Strings are their length, then a MessagePack string, except in tones.
- Known messages:
  - `02 11` gets the name, and `03 11` is the reply.
  - `02 10` gets the hardware preset, and `03 10` is the reply. `03 38` is sent
    when it's changed on the amp. The payload of both is a flag, 1 if the
    settings aren't a stored preset's, and `preset - 1`, or `7F` for none. This
    comes from the SparkIO and SparkBox projects. It works
    on a Spark 2 and a Spark 40.
  - `01 38` sets the hardware preset, with payload `00, preset - 1`.
  - `02 01` gets a tone: 1 for the one in use, then 31 zeros. The reply is several
    `03 01`, each with the number of parts, its index, its length and data. See
    `Tone::parse`.
  - `01 15` turns a model on or off: its name, `C3` or `C2`, 0. `03 15` is sent
    when that's done on the amp.
  - `01 06` replaces a model: the old name, the new one, 0. `03 06` is sent when
    that's done on the amp. The app then turns the new one on, so we do too.
  - `01 04` sets a parameter: name, number, float, 0. There's no confirmation, so
    we get the tone a second after the last one. `03 37` is sent when a dial is
    turned on the amp. The type of reverb is parameter 6 of `bias.reverb`, in
    tenths. `models.rs` has the names of the others. The projects disagree about
    parameters 2 to 5 of the reverb, and we haven't checked by ear.
  - `02 01` with 0 and `preset - 1` gets the tone of a stored preset.
  - `01 01` stores a tone: 0, `preset - 1`, the tone as we got it, and the sum of
    its bytes. It's sent in parts of 128 bytes, with the same header as those of
    `03 01`. The amp confirms each with `05 01` or `04 01`. On a Spark 2, all parts
    have the same sequence number. On a Spark 40 they count up, or else it's said to
    confirm them without storing anything. We check that it was stored before
    selecting it, as that replaces the settings in use.
  - `01 65` turns the tuner on or off, with payload `C3` or `C2`. `03 65` is sent
    when that's done on the amp. While it's on, there's a `03 64` about every 60 ms:
    the note, with 0 for C, and a float that's 0.5 when in tune, or -1 without a
    signal. The Kindling project doesn't list this for the Spark 40, so the button
    disappears if there's no reply.
  - `02 2F` gets the firmware version, and `03 2F` is the reply.
- Replies take about 80 ms from a Spark 2 and 65 ms from a Spark 40. Being connected
  to both, and scanning, makes no real difference.
- Models that the amp's firmware doesn't have may crash it, so `models.rs` has the
  version that each one needs.
- The messages about tones come from the Flint, 0xSpark40 and SparkBox projects.
- The encoder matched the ESP32 version's output, which did work with an amp.
