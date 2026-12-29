//! Reads the display's XPT2046 resistive touch controller, and passes on
//! taps on the buttons.

use defmt::{debug, info, unwrap, warn};
use embassy_rp::gpio::{self, Input, Level, Output, Pull};
use embassy_rp::mode::{Async, Blocking};
use embassy_rp::peripherals::{PIN_10, PIN_11, PIN_12, PIN_13, PIN_14, SPI1};
use embassy_rp::spi::{self, Spi};
use embassy_rp::time::Hertz;
use embassy_rp::{Peri, bind_interrupts};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Sender;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Timer, with_timeout};
use embedded_graphics::prelude::Point;
use spark_protocol::Command;
use touch_calibration::{Calibration, Raw, targets};

use crate::display::Display;
use crate::ui::{self, Button};

bind_interrupts!(struct Irqs {
    IO_IRQ_BANK0 => gpio::InterruptHandler<PIN_14>;
});

const FREQUENCY: u32 = 2_000_000;
/// How long the screen has to be touched, or let go, for it to count.
const DEBOUNCE: Duration = Duration::from_millis(20);
/// How long the screen has to be held at startup to calibrate it again.
const HOLD: Duration = Duration::from_secs(1);
const SAMPLES: usize = 5;

/// Control bytes: 12-bit differential readings, with the touch interrupt left
/// on in between.
const READ_X: u8 = 0xD0;
const READ_Y: u8 = 0x90;

const SCREEN: (i32, i32) = (ui::SCREEN.width as i32, ui::SCREEN.height as i32);

pub struct Pins {
    pub clk: Peri<'static, PIN_10>,
    pub mosi: Peri<'static, PIN_11>,
    pub miso: Peri<'static, PIN_12>,
    pub cs: Peri<'static, PIN_13>,
    pub irq: Peri<'static, PIN_14>,
}

#[embassy_executor::task]
pub async fn run(
    mut touch: Touch,
    calibration: Calibration,
    commands: Sender<'static, CriticalSectionRawMutex, Command, 4>,
    selection: &'static Signal<CriticalSectionRawMutex, usize>,
) -> ! {
    loop {
        // Each touch counts once, however long it is.
        touch.released().await;
        let raw = touch.tap().await;
        let (x, y) = calibration.to_screen(raw, SCREEN);
        debug!("Touched {}, {} (raw {})", x, y, raw);
        match ui::button_at(Point::new(x, y)) {
            Some(Button::Amp(slot)) => selection.signal(slot),
            Some(Button::Preset(preset)) => {
                let command = Command::SetHardwarePreset(preset);
                if commands.try_send(command).is_err() {
                    warn!("Too many commands are waiting, ignoring this one");
                }
            }
            None => {}
        }
    }
}

/// Asks for taps on each corner of the screen until they make sense.
pub async fn calibrate(touch: &mut Touch, display: &mut Display) -> Calibration {
    let mut message = "Tap the cross";
    loop {
        let mut taps = [(0, 0); 4];
        for (tap, (x, y)) in taps.iter_mut().zip(targets(SCREEN)) {
            ui::draw_target(display, Point::new(x, y), message).unwrap();
            // It may still be touched, from the last tap or from startup.
            touch.released().await;
            *tap = touch.tap().await;
        }
        info!("Calibration taps: {}", taps);
        if let Some(calibration) = Calibration::from_taps(taps, SCREEN) {
            return calibration;
        }
        message = "Let's try that again";
    }
}

pub struct Touch {
    spi: Spi<'static, Blocking>,
    cs: Output<'static>,
    /// Low while the screen is touched.
    irq: Input<'static, Async>,
}

impl Touch {
    pub fn new(pins: Pins, spi: Peri<'static, SPI1>) -> Self {
        let mut config = spi::Config::default();
        config.frequency = Hertz(FREQUENCY);
        let mut touch = Self {
            spi: unwrap!(Spi::new_blocking(
                spi, pins.clk, pins.mosi, pins.miso, config
            )),
            cs: Output::new(pins.cs, Level::High),
            irq: Input::new_async(pins.irq, Irqs, Pull::Up),
        };
        // Makes sure that the touch interrupt is on.
        touch.read(READ_X);
        touch
    }

    /// Whether the screen is being held, and not just brushed.
    pub async fn is_held(&mut self) -> bool {
        with_timeout(HOLD, self.irq.wait_for_high()).await.is_err()
    }

    /// Waits for a steady touch, and returns its raw position.
    async fn tap(&mut self) -> Raw {
        loop {
            self.irq.wait_for_low().await;
            Timer::after(DEBOUNCE).await;
            if self.irq.is_high() {
                continue;
            }
            let x = self.read(READ_X);
            let y = self.read(READ_Y);
            // Readings are meaningless if it was let go in the meantime.
            if self.irq.is_low() {
                return (x, y);
            }
        }
    }

    /// Waits until the screen has stayed untouched for a while.
    async fn released(&mut self) {
        loop {
            self.irq.wait_for_high().await;
            if with_timeout(DEBOUNCE, self.irq.wait_for_low())
                .await
                .is_err()
            {
                return;
            }
        }
    }

    /// Takes the median of a few readings, as single ones are noisy.
    fn read(&mut self, control: u8) -> u16 {
        let mut samples = [0; SAMPLES];
        for sample in &mut samples {
            let mut data = [control, 0, 0];
            self.cs.set_low();
            unwrap!(self.spi.blocking_transfer_in_place(&mut data));
            self.cs.set_high();
            // One busy bit, twelve bits of data, then three of padding.
            *sample = u16::from_be_bytes([data[1], data[2]]) >> 3 & 0xFFF;
        }
        samples.sort_unstable();
        samples[SAMPLES / 2]
    }
}
