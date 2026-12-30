//! Reads the footswitches and the knob, a rotary encoder that can be pushed in.

use defmt::{debug, unwrap};
use embassy_executor::Spawner;
use embassy_rp::gpio::{Input, Pull};
use embassy_rp::mode::Async;
use embassy_rp::peripherals::{
    PIN_2, PIN_3, PIN_4, PIN_5, PIN_6, PIN_7, PIN_8, PIN_9, PIN_15, PIO1,
};
use embassy_rp::pio::{self, Pio};
use embassy_rp::pio_programs::rotary_encoder::{Direction, PioEncoder, PioEncoderProgram};
use embassy_rp::{Peri, bind_interrupts};
use embassy_time::{Duration, Instant, with_timeout};
use ui::{Knob, PEDALS, Pedal};

use crate::{Inputs, Irqs};

bind_interrupts!(struct PioIrqs {
    PIO1_IRQ_0 => pio::InterruptHandler<PIO1>;
});

/// How long something has to be pressed, or let go, for it to count.
pub const DEBOUNCE: Duration = Duration::from_millis(20);
/// How long a press is a short one.
pub const LONG_PRESS: Duration = Duration::from_millis(500);
/// Clicks of the knob that follow each other within this time are fast.
const FAST_TURN: Duration = Duration::from_millis(40);

pub struct Pins {
    /// These connect to ground while they're pressed.
    pub pedal_1: Peri<'static, PIN_2>,
    pub pedal_2: Peri<'static, PIN_3>,
    pub pedal_3: Peri<'static, PIN_4>,
    pub pedal_4: Peri<'static, PIN_5>,
    pub pedal_5: Peri<'static, PIN_6>,
    pub pedal_6: Peri<'static, PIN_7>,
    /// The PIO needs this one and the next to be consecutive.
    pub clk: Peri<'static, PIN_8>,
    pub dt: Peri<'static, PIN_9>,
    pub sw: Peri<'static, PIN_15>,
}

pub fn start(spawner: Spawner, pins: Pins, pio: Peri<'static, PIO1>, inputs: Inputs) {
    let pedals: [_; PEDALS] = [
        Input::new_async(pins.pedal_1, Irqs, Pull::Up),
        Input::new_async(pins.pedal_2, Irqs, Pull::Up),
        Input::new_async(pins.pedal_3, Irqs, Pull::Up),
        Input::new_async(pins.pedal_4, Irqs, Pull::Up),
        Input::new_async(pins.pedal_5, Irqs, Pull::Up),
        Input::new_async(pins.pedal_6, Irqs, Pull::Up),
    ];
    for (number, pin) in pedals.into_iter().enumerate() {
        let [short, long] = [Pedal::Short(number), Pedal::Long(number)].map(ui::Input::Pedal);
        spawner.spawn(unwrap!(run_button(pin, short, long, inputs)));
    }
    let sw = Input::new_async(pins.sw, Irqs, Pull::Up);
    let [short, long] = [Knob::Press, Knob::Hold].map(ui::Input::Knob);
    spawner.spawn(unwrap!(run_button(sw, short, long, inputs)));

    let mut pio = Pio::new(pio, PioIrqs);
    let program = PioEncoderProgram::new(&mut pio.common);
    let encoder = PioEncoder::new(&mut pio.common, pio.sm0, pins.clk, pins.dt, &program);
    spawner.spawn(unwrap!(run_encoder(encoder, inputs)));
}

/// Passes on short and long presses of a footswitch, or of the knob.
#[embassy_executor::task(pool_size = PEDALS + 1)]
async fn run_button(
    mut pin: Input<'static, Async>,
    short: ui::Input,
    long: ui::Input,
    inputs: Inputs,
) -> ! {
    loop {
        // This counts right away, without checking that it's steady. Drawing blocks
        // us for a while, so it may have been let go by the time we get here.
        pin.wait_for_low().await;
        let is_long = with_timeout(LONG_PRESS, released(&mut pin)).await.is_err();
        let input = if is_long { long } else { short };
        debug!("{}", defmt::Debug2Format(&input));
        inputs.send(input).await;
        if is_long {
            released(&mut pin).await;
        }
    }
}

/// Waits until a pin that's low while something is pressed has stayed high for a
/// while.
pub async fn released(pin: &mut Input<'static, Async>) {
    loop {
        pin.wait_for_high().await;
        if with_timeout(DEBOUNCE, pin.wait_for_low()).await.is_err() {
            return;
        }
    }
}

/// Passes on turns of the knob. The PIO follows it, so that none are lost while
/// drawing blocks us.
#[embassy_executor::task]
async fn run_encoder(mut encoder: PioEncoder<'static, PIO1, 0>, inputs: Inputs) -> ! {
    let mut last = Instant::now();
    loop {
        // On these encoders, CLK changes first when turning right. Embassy calls
        // that counterclockwise.
        let is_right = matches!(encoder.read().await, Direction::CounterClockwise);
        let now = Instant::now();
        let is_fast = now - last < FAST_TURN;
        last = now;
        let turn = Knob::Turn { is_right, is_fast };
        inputs.send(ui::Input::Knob(turn)).await;
    }
}
