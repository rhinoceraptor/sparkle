//! Reads the display's FT6336U capacitive touch controller, and passes on touches.

use defmt::{debug, warn};
use embassy_rp::gpio::{Input, Level, Output, Pull};
use embassy_rp::i2c::{self, I2c};
use embassy_rp::mode::Async;
use embassy_rp::peripherals::{I2C1, PIN_10, PIN_11, PIN_12, PIN_14};
use embassy_rp::time::Hertz;
use embassy_rp::{Peri, bind_interrupts};
use embassy_time::{Duration, Instant, Timer};
use embedded_graphics::prelude::Point;

use crate::controls::LONG_PRESS;
use crate::{Inputs, Irqs};

bind_interrupts!(struct I2cIrqs {
    I2C1_IRQ => i2c::InterruptHandler<I2C1>;
});

const FREQUENCY: u32 = 400_000;
const TIMEOUT: Duration = Duration::from_millis(20);
const ADDRESS: u8 = 0x38;

/// The number of fingers, followed by the position of the first.
const TOUCHES: u8 = 0x02;
const INTERRUPT_MODE: u8 = 0xA4;
/// Keeps the interrupt pin low while the screen is touched, instead of pulsing it.
const LOW_WHILE_TOUCHED: u8 = 0;

/// The datasheet asks for at least 5 ms.
const RESET: Duration = Duration::from_millis(10);
/// How long it takes to start after a reset.
const STARTUP: Duration = Duration::from_millis(300);
/// How often to check where the finger is while it's down.
const MOVE_INTERVAL: Duration = Duration::from_millis(30);
/// Smaller movements, in pixels, are taken for noise.
const MIN_MOVE: i32 = 2;

pub struct Pins {
    pub sda: Peri<'static, PIN_10>,
    pub scl: Peri<'static, PIN_11>,
    pub rst: Peri<'static, PIN_12>,
    pub int: Peri<'static, PIN_14>,
}

#[embassy_executor::task]
pub async fn run(pins: Pins, i2c: Peri<'static, I2C1>, inputs: Inputs) -> ! {
    let mut touch = Touch::new(pins, i2c).await;
    loop {
        let mut last = touch.pressed().await;
        debug!("Touched {}, {}", last.x, last.y);
        inputs.send(ui::Input::Touch(ui::Touch::Press(last))).await;

        let hold_at = Instant::now() + LONG_PRESS;
        let mut is_held = false;
        loop {
            Timer::after(MOVE_INTERVAL).await;
            let Some(point) = touch.position().await else {
                break;
            };
            if !is_held && Instant::now() >= hold_at {
                is_held = true;
                inputs.send(ui::Input::Touch(ui::Touch::Hold)).await;
            }
            if is_move(last, point) {
                last = point;
                inputs.send(ui::Input::Touch(ui::Touch::Move(point))).await;
            }
        }
        inputs.send(ui::Input::Touch(ui::Touch::Release)).await;
    }
}

fn is_move(from: Point, to: Point) -> bool {
    let distance = (to - from).abs();
    distance.x.max(distance.y) >= MIN_MOVE
}

struct Touch {
    i2c: I2c<'static, Async>,
    /// Low while the screen is touched.
    int: Input<'static, Async>,
    /// Dropping it would let go of the pin.
    _rst: Output<'static>,
}

impl Touch {
    async fn new(pins: Pins, i2c: Peri<'static, I2C1>) -> Self {
        let mut rst = Output::new(pins.rst, Level::Low);
        Timer::after(RESET).await;
        rst.set_high();
        Timer::after(STARTUP).await;

        let mut config = i2c::Config::default();
        config.frequency = Hertz(FREQUENCY);
        config.timeout = TIMEOUT;
        let mut touch = Self {
            i2c: I2c::new(i2c, pins.scl, pins.sda, I2cIrqs, config),
            int: Input::new_async(pins.int, Irqs, Pull::Up),
            _rst: rst,
        };
        let mode = [INTERRUPT_MODE, LOW_WHILE_TOUCHED];
        // The footswitches and the knob still work without it.
        if let Err(error) = touch.i2c.write(ADDRESS, &mode).await {
            warn!("The touch controller doesn't respond: {:?}", error);
        }
        touch
    }

    /// Waits for a touch, and returns where it is.
    async fn pressed(&mut self) -> Point {
        loop {
            self.int.wait_for_low().await;
            if let Some(point) = self.position().await {
                return point;
            }
            // Leaves time for the other tasks if the pin stays low.
            Timer::after(MOVE_INTERVAL).await;
        }
    }

    /// Where the screen is touched, if it is.
    async fn position(&mut self) -> Option<Point> {
        let mut data = [0; 5];
        if let Err(error) = self.i2c.write_read(ADDRESS, &[TOUCHES], &mut data).await {
            warn!("Couldn't read the touch controller: {:?}", error);
            return None;
        }
        let [touches, x_high, x_low, y_high, y_low] = data;
        // It follows up to two fingers. Other numbers aren't valid.
        if !matches!(touches & 0x0F, 1 | 2) {
            return None;
        }
        // The high bytes also hold the kind of event and the finger's number.
        let x = u16::from_be_bytes([x_high & 0x0F, x_low]);
        let y = u16::from_be_bytes([y_high & 0x0F, y_low]);
        Some(to_screen(x.into(), y.into()))
    }
}

/// The controller's positions are in pixels, but for the screen in portrait. This
/// has to match the orientation in `display.rs`.
fn to_screen(x: i32, y: i32) -> Point {
    let (width, height) = (ui::SCREEN.width as i32, ui::SCREEN.height as i32);
    Point::new((width - 1 - y).clamp(0, width - 1), x.clamp(0, height - 1))
}
