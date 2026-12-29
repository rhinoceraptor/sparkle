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
- [ ] Tapping an amp connects to it, and shows its name
- [ ] Tapping another amp switches to it, and the first one is released
- [ ] Looking for other amps while connected doesn't disturb the connection
- [ ] Tapping presets 1 to 4 switches the amp, and highlights the button
- [ ] Reconnects after the amp is turned off and on

If connecting fails, look first at what changed from the ESP32 version in
`src/ble.rs`: the connection parameters, and no longer writing `01 02` to the
notify characteristic.

## Spark 40

It works with a Spark 2, but not yet with a Spark 40.

- [ ] Try writing without a response, which the projects that support it do. This
      is in `write_block` in `src/ble.rs`, but hasn't been tried on either amp.

## Ideas

- [ ] Add footswitches
- [ ] Remember the last amp, and connect to it on startup
- [ ] Support messages split over several chunks
- [ ] Recover from a BLE host failure, which currently panics
- [ ] Use the bitmap font in `assets/`, or remove it
- [ ] Go back to crates.io releases once `cyw43` and `trouble-host` agree on
      `bt-hci`
