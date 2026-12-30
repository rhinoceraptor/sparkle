# TODO

## Try it on hardware

- [x] Check the wiring against `README.md`
- [x] Display works: orientation, colours, and SPI. We ask for 62.5 MHz, but
      by the driver's code that gives 37.5 MHz
- [x] Calibration runs on the first start, and is kept after turning it off and
      on, and after flashing again
- [x] Holding the screen during startup calibrates again
- [x] Wireless chip starts up
- [x] Lists nearby amps by name, and removes them about 10 seconds after they're
      turned off (about 35 seconds while connected to another)
- [x] The amp's current preset is highlighted after connecting, and when it's
      changed on the amp
- [x] The first amp found is connected to without a tap, and its name is shown
- [x] Tapping another amp switches to it right away, and both stay connected
- [x] Turning off the amp that isn't shown doesn't disturb the other, and it
      reconnects when it's back
- [ ] With three amps, tapping the third releases the one used longest ago
- [x] Looking for other amps while connected doesn't disturb the connection
- [x] Tapping presets 1 to 4 switches the amp, and highlights the button
- [ ] The effects are shown after connecting, and when the preset changes
- [x] Pressing an effect briefly turns it on and off, on both amps
- [x] Holding one and choosing another amp model, effect and type of reverb works, on both amps
- [x] The effects follow changes made with the amp's own knobs
- [ ] Dragging a slider changes the sound without delay, and the value stays there,
      on both amps
- [x] Sliders follow the amp's own knobs
- [ ] The reverb's Dwell, Time, Low Cut and High Cut aren't mixed up. Compare them
      with the app
- [ ] "Save" stores the preset on only the current shown amps
- [ ] "Save" only appears while something differs from the preset, and goes away when
      that's changed back, on both amps
- [ ] "Save" works on both amps, and the preset is still there after turning the amp
      off and on. A Spark 40 may confirm it without storing anything
- [x] "Reset" goes back to the stored preset
- [x] The tuner opens and closes, from the screen and from the amp, and keeps up with
      the strings
- [x] Find out whether the Spark 40 has the tuner over Bluetooth.
- [ ] Reconnects after the amp is turned off and on, and highlights its preset. It
      reconnects, but the fix for the Spark 40's preset hasn't been tried yet

(Outdated, as both amps connect now.) If connecting fails, look first at what changed from the ESP32 version in
`src/ble.rs`: the connection parameters, and no longer writing `01 02` to the
notify characteristic.

## Known issues

- [ ] Finding the second amp can be slow: it once took 43 seconds, as we only listen
      10% of the time while connected to the first
- [ ] The tuner jumps around just after a string is plucked. The amp's readings do
      that, so we'd have to smooth them
- [ ] Find out what the messages `03 71` and `03 1A` are. They seem harmless
- [ ] The debug probe lost the Pico three times. It hasn't since the wires were
      reseated

## Ideas

- [ ] Draw a symbol for each model
- [ ] Add footswitches
- [ ] Remember the last amp, and connect to it on startup
- [ ] Offer the models that only some amps have
- [ ] Recover from a BLE host failure, which currently panics
- [x] Use the bitmap font in `assets/`, or remove it (it's gone)
- [ ] Go back to crates.io releases once `cyw43` and `trouble-host` agree on
      `bt-hci`
