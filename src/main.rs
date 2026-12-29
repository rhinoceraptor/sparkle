//! A Bluetooth controller for Positive Grid Spark amps, on the Raspberry Pi
//! Pico 2 W.

#![no_std]
#![no_main]

mod ble;
mod display;
mod radio;

use core::num::NonZeroU8;

use defmt::unwrap;
use defmt_rtt as _;
use embassy_executor::Spawner;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::Timer;
use panic_probe as _;
use spark_protocol::{AmpName, Command};

/// What the controller is doing, for the display.
#[derive(Clone)]
pub enum Status {
    Starting,
    Scanning,
    Connecting,
    Connected,
    AmpName(AmpName),
    Preset(NonZeroU8),
    Disconnected,
}

/// Commands to send to the amp. They are dropped while it isn't connected.
static COMMANDS: Channel<CriticalSectionRawMutex, Command, 4> = Channel::new();
static STATUS: Channel<CriticalSectionRawMutex, Status, 4> = Channel::new();

#[embassy_executor::main(
    executor = "embassy_rp::executor::Executor",
    entry = "cortex_m_rt::entry"
)]
async fn main(spawner: Spawner) {
    let p = embassy_rp::init(Default::default());

    spawner.spawn(unwrap!(display::run(
        display::Pins {
            clk: p.PIN_18,
            mosi: p.PIN_19,
            cs: p.PIN_17,
            dc: p.PIN_20,
            rst: p.PIN_21,
            backlight: p.PIN_22,
        },
        p.SPI0,
        STATUS.receiver(),
    )));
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

    spawner.spawn(unwrap!(cycle_presets()));
    ble::run(controller, COMMANDS.receiver(), STATUS.sender()).await
}

/// Stands in for real controls: steps through the amp's four presets.
#[embassy_executor::task]
async fn cycle_presets() -> ! {
    loop {
        for preset in 1..=4 {
            Timer::after_secs(2).await;
            COMMANDS
                .send(Command::SetHardwarePreset(unwrap!(NonZeroU8::new(preset))))
                .await;
        }
    }
}
