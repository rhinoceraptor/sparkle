//! Drives the 480x320 ST7796S display.

use defmt::unwrap;
use embassy_rp::Peri;
use embassy_rp::gpio::{Level, Output};
use embassy_rp::peripherals::{PIN_17, PIN_18, PIN_19, PIN_20, PIN_21, PIN_22, SPI0};
use embassy_rp::spi::{self, Spi};
use embassy_rp::time::Hertz;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Receiver;
use embassy_time::Delay;
use embedded_hal_bus::spi::ExclusiveDevice;
use mipidsi::Builder;
use mipidsi::interface::SpiInterface;
use mipidsi::models::ST7796;
use mipidsi::options::{ColorOrder, Orientation, Rotation};

use crate::ui::{self, Status};

const FREQUENCY: u32 = 62_500_000;

pub struct Pins {
    pub clk: Peri<'static, PIN_18>,
    pub mosi: Peri<'static, PIN_19>,
    pub cs: Peri<'static, PIN_17>,
    pub dc: Peri<'static, PIN_20>,
    pub rst: Peri<'static, PIN_21>,
    pub backlight: Peri<'static, PIN_22>,
}

#[embassy_executor::task]
pub async fn run(
    pins: Pins,
    spi: Peri<'static, SPI0>,
    status: Receiver<'static, CriticalSectionRawMutex, Status, 4>,
) -> ! {
    let mut backlight = Output::new(pins.backlight, Level::Low);

    let mut config = spi::Config::default();
    config.frequency = Hertz(FREQUENCY);
    let bus = unwrap!(Spi::new_blocking_txonly(spi, pins.clk, pins.mosi, config));
    let cs = Output::new(pins.cs, Level::High);
    let device = unwrap!(ExclusiveDevice::new_no_delay(bus, cs));
    let mut buffer = [0; 512];
    let interface = SpiInterface::new(device, Output::new(pins.dc, Level::Low), &mut buffer);

    let mut display = Builder::new(ST7796, interface)
        .reset_pin(Output::new(pins.rst, Level::High))
        // The size before rotation.
        .display_size(ui::SCREEN.height as u16, ui::SCREEN.width as u16)
        .color_order(ColorOrder::Bgr)
        .orientation(Orientation::new().rotate(Rotation::Deg90).flip_horizontal())
        .init(&mut Delay)
        .unwrap();
    ui::draw_initial(&mut display).unwrap();
    backlight.set_high();

    loop {
        ui::draw_status(&mut display, &status.receive().await).unwrap();
    }
}
