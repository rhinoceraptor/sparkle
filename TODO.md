# TODO

## Try it on hardware

- [ ] Check the wiring against `README.md`
- [ ] Display works: orientation, colours, and 62.5 MHz SPI
- [ ] Calibration runs on the first start, and is kept after turning it off and
      on, and after flashing again
- [ ] Holding the screen during startup calibrates again
- [ ] Wireless chip starts up
- [ ] Lists nearby amps by name, and removes them about 10 seconds after they're
      turned off (30 seconds while connected to another)
- [ ] The amp's current preset is highlighted after connecting, and when it's
      changed on the amp
- [ ] The first amp found is connected to without a tap, and its name is shown
- [ ] Tapping another amp switches to it, and the first one is released
- [ ] Looking for other amps while connected doesn't disturb the connection
- [ ] Tapping presets 1 to 4 switches the amp, and highlights the button
- [ ] The effects are shown after connecting, and when the preset changes
- [ ] Pressing an effect briefly turns it on and off, on both amps
- [ ] Holding one and choosing another amp model, effect and type of reverb works, on both amps
- [ ] The effects follow changes made with the amp's own knobs
- [ ] Dragging a slider changes the sound without delay, and the value stays there,
      on both amps
- [ ] Sliders follow the amp's own knobs
- [ ] The reverb's Dwell, Time, Low Cut and High Cut aren't mixed up. Compare them
      with the app
- [ ] "Save" stores the preset on both amps, and it's still there after turning the
      amp off and on
- [ ] "Reset" goes back to the stored preset
- [ ] Reconnects after the amp is turned off and on

If connecting fails, look first at what changed from the ESP32 version in
`src/ble.rs`: the connection parameters, and no longer writing `01 02` to the
notify characteristic.

## Spark 40

It works with a Spark 2, but not yet with a Spark 40.

- [ ] Try writing without a response, which the projects that support it do. This
      is in `write_block` in `src/ble.rs`, but hasn't been tried on either amp.

## Ideas

- [ ] Draw a symbol for each model
- [ ] Add footswitches
- [ ] Remember the last amp, and connect to it on startup
- [ ] Offer the models that only some amps have
- [ ] Recover from a BLE host failure, which currently panics
- [ ] Use the bitmap font in `assets/`, or remove it
- [ ] Go back to crates.io releases once `cyw43` and `trouble-host` agree on
      `bt-hci`
