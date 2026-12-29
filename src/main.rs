//! A Bluetooth controller for Positive Grid Spark amps, on the Raspberry Pi
//! Pico 2 W.

#![no_std]
#![no_main]

mod ble;
mod commands;
mod display;
mod radio;
mod storage;
mod touch;

use core::num::NonZeroU8;

use defmt::unwrap;
use defmt_rtt as _;
use embassy_executor::Spawner;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use panic_probe as _;
use ui::Status;

use crate::commands::Commands;
use crate::storage::Storage;
use crate::touch::Touch;

/// Commands to send to the amp. They are dropped while it isn't connected.
static COMMANDS: Commands = Commands::new();
/// The preset to store the settings in use as.
static SAVE: Signal<CriticalSectionRawMutex, NonZeroU8> = Signal::new();
/// The slot of the amp that was tapped last.
static SELECTION: Signal<CriticalSectionRawMutex, usize> = Signal::new();
static STATUS: Channel<CriticalSectionRawMutex, Status, 4> = Channel::new();
static TOUCHES: Channel<CriticalSectionRawMutex, ui::Touch, 4> = Channel::new();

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
        TOUCHES.receiver(),
        &COMMANDS,
        &SAVE,
        &SELECTION
    )));
    spawner.spawn(unwrap!(touch::run(touch, calibration, TOUCHES.sender())));
    STATUS.send(Status::Starting).await;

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

    let requests = ble::Requests {
        commands: &COMMANDS,
        save: &SAVE,
    };
    ble::run(controller, requests, &SELECTION, STATUS.sender()).await
}
