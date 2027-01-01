//! Lights the LED of each footswitch while its effect is on.

use embassy_rp::Peri;
use embassy_rp::gpio::{Level, Output};
use embassy_rp::peripherals::{PIN_0, PIN_1, PIN_13, PIN_16, PIN_26, PIN_27};
use ui::PEDALS;

/// These are high while the LED is on.
pub struct Pins {
    pub led_1: Peri<'static, PIN_0>,
    pub led_2: Peri<'static, PIN_1>,
    pub led_3: Peri<'static, PIN_13>,
    pub led_4: Peri<'static, PIN_16>,
    pub led_5: Peri<'static, PIN_26>,
    pub led_6: Peri<'static, PIN_27>,
}

pub struct Leds([Output<'static>; PEDALS]);

impl Leds {
    /// They start turned off.
    pub fn new(pins: Pins) -> Self {
        Self([
            Output::new(pins.led_1, Level::Low),
            Output::new(pins.led_2, Level::Low),
            Output::new(pins.led_3, Level::Low),
            Output::new(pins.led_4, Level::Low),
            Output::new(pins.led_5, Level::Low),
            Output::new(pins.led_6, Level::Low),
        ])
    }

    pub fn show(&mut self, are_on: [bool; PEDALS]) {
        for (led, is_on) in self.0.iter_mut().zip(are_on) {
            led.set_level(is_on.into());
        }
    }
}
