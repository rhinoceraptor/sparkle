# sparkle

A Bluetooth controller for Positive Grid Spark guitar amps, on the Raspberry Pi
Pico 2 W, with a touch screen:

- The bar along the top lists the amps nearby, up to four. Tap one to connect to
  it, or to switch to it from another. Amps that disappear are removed. If the
  selected amp comes back, it reconnects to it.
- The buttons on the left switch between the amp's four presets, and show which
  one it's on.

It works with a Spark 2. The Spark 40 doesn't work yet.

## Wiring

The display is a 480x320 ST7796S SPI module with an XPT2046 resistive touch
controller. "Pin" is the physical pin number on the Pico.

| Display    | Pico        | Pin | Purpose            |
| ---------- | ----------- | --- | ------------------ |
| VCC        | 3V3(OUT)    | 36  | Power              |
| GND        | GND         | 38  | Ground             |
| CS         | GP17        | 22  | Display select     |
| RESET      | GP21        | 27  | Display reset      |
| DC/RS      | GP20        | 26  | Data or command    |
| SDI (MOSI) | GP19        | 25  | Display data       |
| SCK        | GP18        | 24  | Display clock      |
| LED        | GP22        | 29  | Backlight          |
| SDO (MISO) | unconnected |     | Not used           |
| T_CLK      | GP10        | 14  | Touch clock        |
| T_CS       | GP13        | 17  | Touch select       |
| T_DIN      | GP11        | 15  | Touch data in      |
| T_DO       | GP12        | 16  | Touch data out     |
| T_IRQ      | GP14        | 19  | Low while touched  |

Before connecting it, check your module's documentation:

- **VCC:** some modules need 5V instead, from VBUS (pin 40). The signal pins
  must stay at 3.3V either way.
- **LED:** GP22 can only drive this directly if the module has a transistor for
  the backlight. If it doesn't, the LEDs draw too much current for the pin.

The SD card pins aren't used. GP23, GP24, GP25 and GP29 belong to the Pico's
wireless chip.

## Building and flashing

Run `direnv allow` once, or use `nix develop`. Then:

    cargo run --release     # flash and log through a debug probe
    cargo usb               # flash over USB, holding BOOTSEL while plugging in
    nix build               # build result/sparkle.elf and result/sparkle.uf2

## Calibrating the touch screen

The first time it starts, it asks you to tap a cross in each corner. If the taps
don't make sense, it asks again. The result is kept in the Pico's flash, and
normally survives flashing new firmware.

To calibrate again, hold the screen while turning the power on, until the
first cross appears.
