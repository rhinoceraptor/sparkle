# TODO

## Try it on hardware

- [ ] Check the wiring against `README.md`
- [ ] Display works: orientation, colours, and 62.5 MHz SPI
- [ ] Calibration runs on the first start, and is kept after turning it off and
      on, and after flashing again
- [ ] Holding the screen during startup calibrates again
- [ ] Wireless chip starts up
- [ ] Finds the amp, connects, and shows its name
- [ ] Tapping presets 1 to 4 switches the amp, and highlights the button
- [ ] Reconnects after the amp is turned off and on

If connecting fails, look first at what changed from the ESP32 version in
`src/ble.rs`: the connection parameters, and no longer writing `01 02` to the
notify characteristic.

## Ideas

- [ ] Add footswitches
- [ ] Follow preset changes made on the amp or in the app
- [ ] Support messages split over several chunks
- [ ] Recover from a BLE host failure, which currently panics
- [ ] Use the bitmap font in `assets/`, or remove it
- [ ] Go back to crates.io releases once `cyw43` and `trouble-host` agree on
      `bt-hci`
