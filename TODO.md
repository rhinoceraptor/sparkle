# TODO

- [ ] Try the capacitive touch screen on hardware: the direction of both axes, the
      colors, and holding and dragging
- [ ] Try the footswitches and the knob on hardware. They're implemented, and the
      wiring is in [README.md](README.md)
  - Six momentary footswitches, for the amp that's on the screen:

    | Switch | Short press          | Long press |
    | ------ | -------------------- | ---------- |
    | 1      | Gate on or off       | Preset 1   |
    | 2      | Compressor on or off | Preset 2   |
    | 3      | Drive on or off      | Preset 3   |
    | 4      | Modulation on or off | Preset 4   |
    | 5      | Delay on or off      | Next amp   |
    | 6      | Reverb on or off     | Tuner on   |

  - While the tuner is on, any footswitch, the knob or a touch turns it off, and
    does nothing else
  - The knob selects an effect, and turns its dials
- [ ] Remember the last amp, and connect to it on startup
- [ ] Offer the models that only some amps have
- [ ] Recover from a BLE host failure, which currently panics
- [ ] Go back to crates.io releases once `cyw43` and `trouble-host` agree on `bt-hci`
