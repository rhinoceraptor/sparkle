//! Shows the controller's status on a 480x320 ST7796 display.

use core::fmt::Write;

use defmt::unwrap;
use embassy_rp::Peri;
use embassy_rp::gpio::{Level, Output};
use embassy_rp::peripherals::{PIN_17, PIN_18, PIN_19, PIN_20, PIN_21, PIN_22, SPI0};
use embassy_rp::spi::{self, Spi};
use embassy_rp::time::Hertz;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Receiver;
use embassy_time::Delay;
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::text::Text;
use embedded_hal_bus::spi::ExclusiveDevice;
use heapless::String;
use mipidsi::Builder;
use mipidsi::interface::SpiInterface;
use mipidsi::models::ST7796;
use mipidsi::options::{ColorOrder, Orientation, Rotation};
use profont::PROFONT_24_POINT;

use crate::Status;

const FREQUENCY: u32 = 62_500_000;
/// Before rotation.
const WIDTH: u16 = 320;
const HEIGHT: u16 = 480;
const TEXT_POSITION: Point = Point::new(100, 100);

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
        .display_size(WIDTH, HEIGHT)
        .color_order(ColorOrder::Bgr)
        .orientation(Orientation::new().rotate(Rotation::Deg90).flip_horizontal())
        .init(&mut Delay)
        .unwrap();
    display.clear(Rgb565::BLACK).unwrap();
    backlight.set_high();

    let style = MonoTextStyle::new(&PROFONT_24_POINT, Rgb565::WHITE);
    loop {
        let text = describe(&status.receive().await);
        display.clear(Rgb565::BLACK).unwrap();
        Text::new(&text, TEXT_POSITION, style)
            .draw(&mut display)
            .unwrap();
    }
}

fn describe(status: &Status) -> String<48> {
    let mut text = String::new();
    let result = match status {
        Status::Starting => text.write_str("Starting..."),
        Status::Scanning => text.write_str("Scanning..."),
        Status::Connecting => text.write_str("Connecting..."),
        Status::Connected => text.write_str("Connected!"),
        Status::AmpName(name) => text.write_str(name),
        Status::Preset(preset) => write!(text, "Preset {preset}"),
        Status::Disconnected => text.write_str("Disconnected"),
    };
    // Only fails if the text is too long, and then it's cut short.
    result.ok();
    text
}
