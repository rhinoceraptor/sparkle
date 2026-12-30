//! Reads the display's XPT2046 resistive touch controller, and passes on touches.

use defmt::{debug, info, unwrap};
use embassy_rp::gpio::{self, Input, Level, Output, Pull};
use embassy_rp::mode::{Async, Blocking};
use embassy_rp::peripherals::{PIN_10, PIN_11, PIN_12, PIN_13, PIN_14, SPI1};
use embassy_rp::spi::{self, Spi};
use embassy_rp::time::Hertz;
use embassy_rp::{Peri, bind_interrupts};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Sender;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use embedded_graphics::prelude::Point;
use touch_calibration::{Calibration, Raw, targets};

use crate::display::Display;

bind_interrupts!(struct Irqs {
    IO_IRQ_BANK0 => gpio::InterruptHandler<PIN_14>;
});

const FREQUENCY: u32 = 2_000_000;
/// How long the screen has to be touched, or let go, for it to count.
const DEBOUNCE: Duration = Duration::from_millis(20);
/// How long the screen has to be held at startup to calibrate it again.
const HOLD: Duration = Duration::from_secs(1);
/// How long a touch is a short one.
const LONG_PRESS: Duration = Duration::from_millis(500);
/// How often to check where the finger is while it's down.
const MOVE_INTERVAL: Duration = Duration::from_millis(30);
/// Smaller movements, in pixels, are taken for noise.
const MIN_MOVE: i32 = 2;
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
    touches: Sender<'static, CriticalSectionRawMutex, ui::Touch, 4>,
) -> ! {
    // It may still be touched from startup.
    touch.released().await;
    loop {
        let raw = touch.tap().await;
        let mut last = to_screen(&calibration, raw);
        debug!("Touched {}, {} (raw {})", last.x, last.y, raw);
        touches.send(ui::Touch::Press(last)).await;

        let hold_at = Instant::now() + LONG_PRESS;
        let mut is_held = false;
        // This is one reading behind, as the last one before letting go is often
        // wrong.
        let mut next = None;
        while with_timeout(MOVE_INTERVAL, touch.released()).await.is_err() {
            if !is_held && Instant::now() >= hold_at {
                is_held = true;
                touches.send(ui::Touch::Hold).await;
            }
            let Some(raw) = touch.position() else {
                continue;
            };
            if let Some(point) = next.replace(to_screen(&calibration, raw))
                && is_move(last, point)
            {
                last = point;
                touches.send(ui::Touch::Move(point)).await;
            }
        }
        touches.send(ui::Touch::Release).await;
    }
}

fn to_screen(calibration: &Calibration, raw: Raw) -> Point {
    let (x, y) = calibration.to_screen(raw, SCREEN);
    Point::new(x, y)
}

fn is_move(from: Point, to: Point) -> bool {
    let distance = (to - from).abs();
    distance.x.max(distance.y) >= MIN_MOVE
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
            if let Some(raw) = self.position() {
                return raw;
            }
        }
    }

    /// The raw position of a touch, if there is one.
    fn position(&mut self) -> Option<Raw> {
        if self.irq.is_high() {
            return None;
        }
        let x = self.read(READ_X);
        let y = self.read(READ_Y);
        // Readings are meaningless if it was let go in the meantime.
        self.irq.is_low().then_some((x, y))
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
