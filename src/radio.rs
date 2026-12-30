//! Brings up the Pico 2 W's CYW43439 wireless chip as a Bluetooth controller.

use bt_hci::controller::ExternalController;
use cyw43::bluetooth::BtDriver;
use cyw43::{Control, Cyw43439, SpiBus, aligned_bytes, nvram_bytes};
use cyw43_pio::{PioSpi, RM2_CLOCK_DIVIDER};
use defmt::unwrap;
use embassy_executor::Spawner;
use embassy_rp::gpio::{Level, Output};
use embassy_rp::peripherals::{DMA_CH0, DMA_CH1, PIN_23, PIN_24, PIN_25, PIN_29, PIO0};
use embassy_rp::pio::{self, Pio};
use embassy_rp::{Peri, bind_interrupts, dma};
use static_cell::StaticCell;

bind_interrupts!(struct Irqs {
    PIO0_IRQ_0 => pio::InterruptHandler<PIO0>;
    DMA_IRQ_0 => dma::InterruptHandler<DMA_CH0>, dma::InterruptHandler<DMA_CH1>;
});

pub type BleController = ExternalController<BtDriver<'static>, 10>;

/// These are wired to the wireless chip on the board, and can't be changed.
pub struct Pins {
    pub pwr: Peri<'static, PIN_23>,
    pub dio: Peri<'static, PIN_24>,
    pub cs: Peri<'static, PIN_25>,
    pub clk: Peri<'static, PIN_29>,
}

pub async fn init(
    spawner: Spawner,
    pins: Pins,
    pio: Peri<'static, PIO0>,
    dma_tx: Peri<'static, DMA_CH0>,
    dma_rx: Peri<'static, DMA_CH1>,
) -> (BleController, Control<'static>) {
    let firmware = aligned_bytes!("../cyw43-firmware/43439A0.bin");
    let bt_firmware = aligned_bytes!("../cyw43-firmware/43439A0_btfw.bin");
    let clm = aligned_bytes!("../cyw43-firmware/43439A0_clm.bin");
    let nvram = nvram_bytes!("../cyw43-firmware/nvram_rp2040.txt");

    let mut pio = Pio::new(pio, Irqs);
    let spi = PioSpi::new(
        &mut pio.common,
        pio.sm0,
        // The default divider is too fast for the RP2350's higher clock speed.
        RM2_CLOCK_DIVIDER,
        pio.irq0,
        Output::new(pins.cs, Level::High),
        pins.dio,
        pins.clk,
        dma::Channel::new(dma_tx, Irqs),
        dma::Channel::new(dma_rx, Irqs),
    );
    let pwr = Output::new(pins.pwr, Level::Low);

    static STATE: StaticCell<cyw43::State> = StaticCell::new();
    let state = STATE.init(cyw43::State::new());
    let (_net, bluetooth, mut control, runner) =
        cyw43::new_with_bluetooth(state, pwr, spi, firmware, bt_firmware, nvram).await;
    spawner.spawn(unwrap!(run(runner)));
    control.init(clm, cyw43::Config::default()).await;

    (ExternalController::new(bluetooth), control)
}

#[embassy_executor::task]
async fn run(
    runner: cyw43::Runner<'static, SpiBus<Output<'static>, PioSpi<'static, PIO0, 0>>, Cyw43439>,
) -> ! {
    runner.run().await
}
