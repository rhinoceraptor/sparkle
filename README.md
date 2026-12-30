# sparkle

A Bluetooth controller for Positive Grid Spark guitar amps, on the Raspberry Pi
Pico 2 W, with a touch screen, footswitches and a knob:

- The bar along the top lists the amps nearby, up to four. It connects to the
  first two it finds, and shows the first. Tap another to switch to it. It stays
  connected to the last two you used, so going back and forth is quick, but other
  apps can't connect to those. Amps that disappear are removed. If one of the two
  comes back, it reconnects to it.
- The buttons on the left switch between the amp's four presets, and show which
  one it's on.
- The rest shows the preset's name, the amp model, and the effects along the
  bottom. Press one briefly to turn it on or off, or for longer to choose
  another.
- "Tuner", in the bar, turns on the amp's tuner, and shows the note and how far off it is. Touch
  anywhere to close it. It also opens and closes along with the amp's own tuner.
- "Dials", below that list, has the dials of what's in use. Drag a slider, or use
  the buttons on either end for small steps. The noise gate has no list, so
  holding it opens its dials.
- None of that changes the preset stored on the amp. "Save" appears at
  the top right while something differs from it. Press it twice to replace the
  stored preset. "Reset" goes back to it.

The footswitches are for the amp that's on the screen:

| Switch | Short press          | Long press |
| ------ | -------------------- | ---------- |
| 1      | Gate on or off       | Preset 1   |
| 2      | Compressor on or off | Preset 2   |
| 3      | Drive on or off      | Preset 3   |
| 4      | Modulation on or off | Preset 4   |
| 5      | Delay on or off      | Next amp   |
| 6      | Reverb on or off     | Tuner on   |

A long press is half a second, and acts without waiting for you to let go. While
the tuner is on, any footswitch, the knob or a touch turns it off, and does nothing
else. Selecting the preset that's in use goes back to how it's stored.

The knob depends on what's on the screen:

- **Effects:** turn it to outline the amp model or an effect, and press it to open
  its dials.
- **Dials:** turn it to change the outlined dial, faster for larger steps. Press it
  for the next dial, or hold it to go back.
- **List of models:** turn it to change the page, press it to open the dials, or
  hold it to go back.

It works with a Spark 2 and a Spark 40. Storing presets hasn't been confirmed on
either yet, and neither have the footswitches and the knob.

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

The footswitches have to be momentary and normally open: connected only while
they're pressed. Each goes between its pin and ground, without a resistor. They can
share a ground wire.

| Footswitch | Pico | Pin |
| ---------- | ---- | --- |
| 1          | GP2  | 4   |
| 2          | GP3  | 5   |
| 3          | GP4  | 6   |
| 4          | GP5  | 7   |
| 5          | GP6  | 9   |
| 6          | GP7  | 10  |
| All        | GND  | 8   |

The knob is a rotary encoder module, such as the KY-040:

| Knob       | Pico     | Pin | Purpose  |
| ---------- | -------- | --- | -------- |
| CLK        | GP8      | 11  | Turning  |
| DT (or DR) | GP9      | 12  | Turning  |
| SW         | GP15     | 20  | Pressing |
| +          | 3V3(OUT) | 36  | Power    |
| GND        | GND      | 13  | Ground   |

- **+:** never connect this to 5V, even if the display needs that. The module would
  put 5V on the signal pins, which could damage the Pico.
- If it turns the wrong way, swap CLK and DT.
- If footswitches act by themselves, long wires may be picking up noise. Add a
  100 nF capacitor between the pin and ground, close to the Pico.

The SD card pins aren't used. GP23, GP24, GP25 and GP29 belong to the Pico's
wireless chip.

Raspberry pi pico pinout:
https://www.raspberrypi.com/documentation/microcontrollers/pico-series.html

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

## Drawing symbols

Every amp model, effect and type of reverb has a picture in `crates/ui/symbols/`,
named after what the app calls it. They're placeholders, so draw over them:

- Effects are 48x48 pixels, and amps 160x112.
- Black is transparent, and shows whether it's on. For a black that isn't, use a
  very dark gray, such as `#101010`.
- Save as an uncompressed BMP. The files have a palette of up to 256 colors, so
  change the image's mode to RGB first to use others. That makes the files about
  three times as large, and flashing slower.
- `other.bmp` is for models that sparkle doesn't know.

`cargo test -p ui --target x86_64-unknown-linux-gnu` checks the files. Build and
flash again to see them.
