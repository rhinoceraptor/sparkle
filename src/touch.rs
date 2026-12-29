//! Reads the display's XPT2046 resistive touch controller, and turns taps on
//! the preset buttons into commands.

use defmt::{info, unwrap, warn};
use embassy_rp::gpio::{self, Input, Level, Output, Pull};
use embassy_rp::mode::{Async, Blocking};
use embassy_rp::peripherals::{PIN_10, PIN_11, PIN_12, PIN_13, PIN_14, SPI1};
use embassy_rp::spi::{self, Spi};
use embassy_rp::time::Hertz;
use embassy_rp::{Peri, bind_interrupts};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Sender;
use embassy_time::{Duration, Timer, with_timeout};
use embedded_graphics::prelude::Point;
use spark_protocol::Command;

use crate::ui;

bind_interrupts!(struct Irqs {
    IO_IRQ_BANK0 => gpio::InterruptHandler<PIN_14>;
});

const FREQUENCY: u32 = 2_000_000;
/// How long the screen has to be touched, or let go, for it to count.
const DEBOUNCE: Duration = Duration::from_millis(20);
const SAMPLES: usize = 5;

/// Control bytes: 12-bit differential readings, with the touch interrupt left
/// on in between.
const READ_X: u8 = 0xD0;
const READ_Y: u8 = 0x90;

/// Raw readings at the edges of the screen. If an axis is backwards, swap its
/// two values. The screen is used sideways, so the controller's Y axis runs
/// from left to right.
const LEFT: i32 = 300;
const RIGHT: i32 = 3800;
const TOP: i32 = 300;
const BOTTOM: i32 = 3800;

pub struct Pins {
    pub clk: Peri<'static, PIN_10>,
    pub mosi: Peri<'static, PIN_11>,
    pub miso: Peri<'static, PIN_12>,
    pub cs: Peri<'static, PIN_13>,
    pub irq: Peri<'static, PIN_14>,
}

#[embassy_executor::task]
pub async fn run(
    pins: Pins,
    spi: Peri<'static, SPI1>,
    commands: Sender<'static, CriticalSectionRawMutex, Command, 4>,
) -> ! {
    let mut config = spi::Config::default();
    config.frequency = Hertz(FREQUENCY);
    let mut touch = Touch {
        spi: unwrap!(Spi::new_blocking(
            spi, pins.clk, pins.mosi, pins.miso, config
        )),
        cs: Output::new(pins.cs, Level::High),
        irq: Input::new_async(pins.irq, Irqs, Pull::Up),
    };

    loop {
        let (raw_x, raw_y) = touch.tap().await;
        let point = to_screen(raw_x, raw_y);
        info!(
            "Touched {}, {} (raw x {}, y {})",
            point.x, point.y, raw_x, raw_y
        );
        if let Some(preset) = ui::preset_at(point)
            && commands
                .try_send(Command::SetHardwarePreset(preset))
                .is_err()
        {
            warn!("Too many commands are waiting, ignoring this one");
        }
        touch.released().await;
    }
}

struct Touch {
    spi: Spi<'static, Blocking>,
    cs: Output<'static>,
    /// Low while the screen is touched.
    irq: Input<'static, Async>,
}

impl Touch {
    /// Waits for a steady touch, and returns its raw position.
    async fn tap(&mut self) -> (u16, u16) {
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

fn to_screen(raw_x: u16, raw_y: u16) -> Point {
    let scale = |raw: u16, start: i32, end: i32, size: u32| {
        let size = size as i32;
        ((i32::from(raw) - start) * size / (end - start)).clamp(0, size - 1)
    };
    Point::new(
        scale(raw_y, LEFT, RIGHT, ui::SCREEN.width),
        scale(raw_x, TOP, BOTTOM, ui::SCREEN.height),
    )
}
