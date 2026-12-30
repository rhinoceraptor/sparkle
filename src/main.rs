//! A Bluetooth controller for Positive Grid Spark amps, on the Raspberry Pi
//! Pico 2 W.

#![no_std]
#![no_main]

mod ble;
mod commands;
mod controls;
mod display;
mod radio;
mod storage;
mod touch;

use amp_list::LINKS;
use defmt::unwrap;
use defmt_rtt as _;
use embassy_executor::Spawner;
use embassy_rp::peripherals::{PIN_2, PIN_3, PIN_4, PIN_5, PIN_6, PIN_7, PIN_14, PIN_15};
use embassy_rp::{bind_interrupts, gpio};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::{Channel, Sender};
use embassy_sync::signal::Signal;
use panic_probe as _;
use ui::{Status, Update};

use crate::commands::Requests;
use crate::storage::Storage;
use crate::touch::Touch;

/// What to ask of the amp on each link.
static REQUESTS: [Requests; LINKS] = [const { Requests::new() }; LINKS];
/// The slot of the amp that was tapped last.
static SELECTION: Signal<CriticalSectionRawMutex, usize> = Signal::new();
static STATUS: Channel<CriticalSectionRawMutex, Update, 4> = Channel::new();
/// From the touch screen, the footswitches and the knob.
static INPUTS: Channel<CriticalSectionRawMutex, ui::Input, INPUT_CAPACITY> = Channel::new();
const INPUT_CAPACITY: usize = 8;
type Inputs = Sender<'static, CriticalSectionRawMutex, ui::Input, INPUT_CAPACITY>;

// All pins share an interrupt, which can only be bound in one place.
bind_interrupts!(struct Irqs {
    IO_IRQ_BANK0 => gpio::InterruptHandler<PIN_2>, gpio::InterruptHandler<PIN_3>,
        gpio::InterruptHandler<PIN_4>, gpio::InterruptHandler<PIN_5>,
        gpio::InterruptHandler<PIN_6>, gpio::InterruptHandler<PIN_7>,
        gpio::InterruptHandler<PIN_14>, gpio::InterruptHandler<PIN_15>;
});

#[embassy_executor::main(
    executor = "embassy_rp::executor::Executor",
    entry = "cortex_m_rt::entry"
)]
async fn main(spawner: Spawner) {
    let p = embassy_rp::init(Default::default());

    let mut display = display::init(
        display::Pins {
            clk: p.PIN_18,
            mosi: p.PIN_19,
            cs: p.PIN_17,
            dc: p.PIN_20,
            rst: p.PIN_21,
            backlight: p.PIN_22,
        },
        p.SPI0,
    );
    let mut touch = Touch::new(
        touch::Pins {
            clk: p.PIN_10,
            mosi: p.PIN_11,
            miso: p.PIN_12,
            cs: p.PIN_13,
            irq: p.PIN_14,
        },
        p.SPI1,
    );

    // This comes before the radio starts, as saving would disturb it.
    let mut storage = Storage::new(p.FLASH);
    let calibration = match storage.load() {
        Some(calibration) if !touch.is_held().await => calibration,
        _ => {
            let calibration = touch::calibrate(&mut touch, &mut display).await;
            storage.save(calibration);
            calibration
        }
    };

    spawner.spawn(unwrap!(display::run(
        display,
        STATUS.receiver(),
        INPUTS.receiver(),
        &REQUESTS,
        &SELECTION
    )));
    spawner.spawn(unwrap!(touch::run(touch, calibration, INPUTS.sender())));
    controls::start(
        spawner,
        controls::Pins {
            pedal_1: p.PIN_2,
            pedal_2: p.PIN_3,
            pedal_3: p.PIN_4,
            pedal_4: p.PIN_5,
            pedal_5: p.PIN_6,
            pedal_6: p.PIN_7,
            clk: p.PIN_8,
            dt: p.PIN_9,
            sw: p.PIN_15,
        },
        p.PIO1,
        INPUTS.sender(),
    );
    STATUS.send(Update::Link(0, Status::Starting)).await;

    let (controller, _control) = radio::init(
        spawner,
        radio::Pins {
            pwr: p.PIN_23,
            dio: p.PIN_24,
            cs: p.PIN_25,
            clk: p.PIN_29,
        },
        p.PIO0,
        p.DMA_CH0,
        p.DMA_CH1,
    )
    .await;

    ble::run(controller, &REQUESTS, &SELECTION, STATUS.sender()).await
}
