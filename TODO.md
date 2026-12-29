# TODO

## Try it on hardware

- [ ] Check the display wiring against the pins in `src/main.rs`
- [ ] Display works: orientation, colours, and 62.5 MHz SPI
- [ ] Wireless chip starts up
- [ ] Finds the amp, connects, and shows its name
- [ ] Presets 1 to 4 switch on the amp
- [ ] Reconnects after the amp is turned off and on

If connecting fails, look first at what changed from the ESP32 version in
`src/ble.rs`: the connection parameters, and no longer writing `01 02` to the
notify characteristic.

## Next

- [ ] Replace `cycle_presets` with real controls, such as footswitches

## Ideas

- [ ] Follow preset changes made on the amp or in the app
- [ ] Support messages split over several chunks
- [ ] Redraw only the text that changed, not the whole screen
- [ ] Recover from a BLE host failure, which currently panics
- [ ] Use the bitmap font in `assets/`, or remove it
- [ ] Go back to crates.io releases once `cyw43` and `trouble-host` agree on
      `bt-hci`
