//! Drives the 480x320 ST7796S display, and runs the user interface on it.

use amp_list::LINKS;
use defmt::{unwrap, warn};
use embassy_futures::select::{Either, select};
use embassy_rp::Peri;
use embassy_rp::gpio::{Level, Output};
use embassy_rp::mode::Blocking;
use embassy_rp::peripherals::{PIN_17, PIN_18, PIN_19, PIN_20, PIN_21, PIN_22, SPI0};
use embassy_rp::spi::{self, Spi};
use embassy_rp::time::Hertz;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Receiver;
use embassy_sync::signal::Signal;
use embassy_time::Delay;
use embedded_hal_bus::spi::{ExclusiveDevice, NoDelay};
use mipidsi::Builder;
use mipidsi::interface::SpiInterface;
use mipidsi::models::ST7796;
use mipidsi::options::{ColorOrder, Orientation, Rotation};
use static_cell::{ConstStaticCell, StaticCell};
use ui::{Action, Canvas, Input, Screens, Update};

use crate::INPUT_CAPACITY;
use crate::commands::Requests;

const FREQUENCY: u32 = 62_500_000;

type Bus = ExclusiveDevice<Spi<'static, Blocking>, Output<'static>, NoDelay>;
type Interface = SpiInterface<'static, Bus, Output<'static>>;
pub type Display = mipidsi::Display<Interface, ST7796, Output<'static>>;

pub struct Pins {
    pub clk: Peri<'static, PIN_18>,
    pub mosi: Peri<'static, PIN_19>,
    pub cs: Peri<'static, PIN_17>,
    pub dc: Peri<'static, PIN_20>,
    pub rst: Peri<'static, PIN_21>,
    pub backlight: Peri<'static, PIN_22>,
}

/// Turns on the display, with nothing on it.
pub fn init(pins: Pins, spi: Peri<'static, SPI0>) -> Display {
    let mut backlight = Output::new(pins.backlight, Level::Low);

    let mut config = spi::Config::default();
    config.frequency = Hertz(FREQUENCY);
    let bus = unwrap!(Spi::new_blocking_txonly(spi, pins.clk, pins.mosi, config));
    let cs = Output::new(pins.cs, Level::High);
    let device = unwrap!(ExclusiveDevice::new_no_delay(bus, cs));
    static BUFFER: StaticCell<[u8; 512]> = StaticCell::new();
    let buffer = BUFFER.init([0; 512]);
    let interface = SpiInterface::new(device, Output::new(pins.dc, Level::Low), buffer);

    let mut display = Builder::new(ST7796, interface)
        .reset_pin(Output::new(pins.rst, Level::High))
        // The size before rotation.
        .display_size(ui::SCREEN.height as u16, ui::SCREEN.width as u16)
        .color_order(ColorOrder::Bgr)
        .orientation(
            Orientation::new()
                .rotate(Rotation::Deg270)
                .flip_horizontal(),
        )
        .init(&mut Delay)
        .unwrap();
    ui::clear(&mut display).unwrap();
    backlight.set_high();
    // Dropping it would turn it off.
    backlight.persist();
    display
}

#[embassy_executor::task]
pub async fn run(
    mut display: Display,
    updates: Receiver<'static, CriticalSectionRawMutex, Update, 4>,
    inputs: Receiver<'static, CriticalSectionRawMutex, Input, INPUT_CAPACITY>,
    requests: &'static [Requests; LINKS],
    selection: &'static Signal<CriticalSectionRawMutex, usize>,
) -> ! {
    // Too large for the stack.
    static CANVAS: ConstStaticCell<Canvas> = ConstStaticCell::new(Canvas::new());
    let canvas = CANVAS.take();
    let mut screens = Screens::new();
    loop {
        // Drawing takes longer than anything else, so catch up first.
        if updates.is_empty() && inputs.is_empty() {
            screens.draw(canvas, &mut display).unwrap();
        }
        let input = match select(updates.receive(), inputs.receive()).await {
            Either::First(update) => {
                screens.show(update);
                continue;
            }
            Either::Second(input) => input,
        };
        let Some((link, action)) = screens.input(input) else {
            continue;
        };
        match action {
            Action::SelectAmp(slot) => selection.signal(slot),
            Action::Send(command) => {
                if requests[link].commands.push(command).is_err() {
                    warn!("Too many commands are waiting, ignoring this one");
                }
            }
            Action::Save(preset) => requests[link].save.signal(preset),
        }
    }
}
