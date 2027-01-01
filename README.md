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
either yet, and neither have the footswitches, their LEDs and the knob.

## Wiring

The display is a 480x320 ST7796S SPI module with an FT6336U capacitive touch
controller, such as the 4.0 inch
[MSP4031](https://www.lcdwiki.com/4.0inch_Capacitive_SPI_Module_ST7796). "Pin" is the
physical pin number on the Pico.

| Display   | Pico        | Pin | Purpose                                |
| --------- | ----------- | --- | -------------------------------------- |
| VCC       | VSYS        | 39  | Power, about 5V                        |
| GND       | GND         | 38  | Ground                                 |
| LCD_CS    | GP17        | 22  | Display select                         |
| LCD_RST   | GP21        | 27  | Display reset                          |
| LCD_RS    | GP20        | 26  | Data or command                        |
| SDI(MOSI) | GP19        | 25  | Display data                           |
| SCK       | GP18        | 24  | Display clock                          |
| LED       | GP22        | 29  | Backlight                              |
| SDO(MISO) | unconnected |     | Not used                               |
| CTP_SCL   | GP11        | 15  | Touch clock, with a resistor to ground |
| CTP_RST   | GP12        | 16  | Touch reset                            |
| CTP_SDA   | GP10        | 14  | Touch data, with a resistor to ground  |
| CTP_INT   | GP14        | 19  | Low while touched                      |
| SD_CS     | unconnected |     | Not used                               |

Before connecting it, check your module's documentation:

- **VCC:** the backlight is brighter at 5V than at 3.3V. VSYS has about 5V with either
  way of [powering it](#power).
- **Resistors:** the MSP4031 pulls CTP_SDA and CTP_SCL up to VCC through 10 kΩ, which
  would put 5V on the Pico's pins. Add a 22 kΩ resistor between CTP_SDA and ground, and
  another between CTP_SCL and ground, to bring them down to between 3.2V and 3.4V. 20 kΩ also
  works. Before connecting them to the Pico, measure both with the power on: they
  shouldn't be above 3.6V.
- **Without the resistors:** connect VCC to 3V3(OUT) (pin 36) instead. The backlight is
  dimmer. Don't combine the resistors with 3.3V, as the signals would be too low.
- **LED:** GP22 can only drive this directly if the module has a transistor for
  the backlight, as the MSP4031 does. If it doesn't, the LEDs draw too much current
  for the pin.
- **Colors:** if they're inverted, as on some modules with an IPS panel, add
  `.invert_colors(ColorInversion::Inverted)` to the display's `Builder` in
  `src/display.rs`.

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

Each footswitch can have an LED, which is on while its effect is, for the amp that's on
the screen. Connect each pin to a resistor, the resistor to the LED's long leg, and its
short leg to ground. The LEDs can share a ground wire.

| LED of footswitch | Shows      | Pico | Pin |
| ----------------- | ---------- | ---- | --- |
| 1                 | Gate       | GP0  | 1   |
| 2                 | Compressor | GP1  | 2   |
| 3                 | Drive      | GP13 | 17  |
| 4                 | Modulation | GP16 | 21  |
| 5                 | Delay      | GP26 | 31  |
| 6                 | Reverb     | GP27 | 32  |
| All               |            | GND  | 3   |

- **Resistors:** each LED needs its own. Use 330 Ω for red, orange or yellow. Blue, white
  and bright green ones need more voltage, so use 100 Ω if they're too dim with 330 Ω.
- Use plain LEDs. Those sold for 5V or 12V have a resistor inside, and would be dim or
  stay off.

The knob is a rotary encoder module, such as the KY-040:

| Knob       | Pico     | Pin | Purpose  |
| ---------- | -------- | --- | -------- |
| CLK        | GP8      | 11  | Turning  |
| DT (or DR) | GP9      | 12  | Turning  |
| SW         | GP15     | 20  | Pressing |
| +          | 3V3(OUT) | 36  | Power    |
| GND        | GND      | 13  | Ground   |

- **+:** never connect this to 5V. The module would
  put 5V on the signal pins, which could damage the Pico.
- If it turns the wrong way, swap CLK and DT.
- If footswitches act by themselves, long wires may be picking up noise. Add a
  100 nF capacitor between the pin and ground, close to the Pico.

The SD card isn't used. GP23, GP24, GP25 and GP29 belong to the Pico's
wireless chip.

Raspberry pi pico pinout:
https://www.raspberrypi.com/documentation/microcontrollers/pico-series.html

## Power

Use one of these, and **never both at the same time**:

- **USB:** plug it into the Pico.
- **A 5V power supply:** connect + to VSYS (pin 39), and - to GND (pin 38). It has to be
  a regulated 5V supply, and 1A is plenty. Guitar pedal supplies are usually 9V, which
  would damage the Pico.

Nothing keeps the two apart, so with both connected, USB could push power into the
supply. Disconnect the supply before plugging in USB to flash. A debug probe is fine with
either, as long as it doesn't power the Pico.

To make it safe to connect both, put a 1A Schottky diode, such as a 1N5817, between the
supply's + and VSYS, with the stripe towards the Pico. The small 1N4148 diodes used in
keyboards can't handle the current.

Don't connect a supply to VBUS (pin 40), which is wired directly to the USB port.

## Building and flashing

Run `direnv allow` once, or use `nix develop`. Then:

    cargo run --release     # flash and log through a debug probe
    cargo usb               # flash over USB, holding BOOTSEL while plugging in
    nix build               # build result/sparkle.elf and result/sparkle.uf2

Disconnect the 5V power supply before plugging in USB. See [Power](#power).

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
