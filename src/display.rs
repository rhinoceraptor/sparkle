//! Drives the 480x320 ST7796S display, and runs the user interface on it, and on the
//! footswitches' LEDs.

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
use mipidsi::dcs::InterfaceExt;
use mipidsi::interface::SpiInterface;
use mipidsi::models::ST7796;
use mipidsi::options::{ColorOrder, Orientation, Rotation};
use static_cell::{ConstStaticCell, StaticCell};
use ui::{Action, Canvas, Input, Screens, Update};

use crate::INPUT_CAPACITY;
use crate::commands::Requests;
use crate::leds::Leds;

const FREQUENCY: u32 = 62_500_000;

/// The panel's voltages and gamma curves, as commands and their parameters. `mipidsi`
/// leaves them at the chip's defaults. These are from LCDwiki's demo for the MSP4031,
/// except that it sends the parameter of `C2` as a command, by mistake.
const PANEL_SETTINGS: [(u8, &[u8]); 9] = [
    // Unlocks the commands below.
    (0xF0, &[0xC3]),
    (0xF0, &[0x96]),
    // VCOM: 1 V.
    (0xC5, &[0x1C]),
    // Timing of the source and gate drivers.
    (0xE8, &[0x40, 0x8A, 0x00, 0x00, 0x29, 0x19, 0xA5, 0x33]),
    // Driving current: low for the source, high for gamma.
    (0xC2, &[0xA7]),
    // Positive and negative gamma.
    (
        0xE0,
        &[
            0xF0, 0x09, 0x13, 0x12, 0x12, 0x2B, 0x3C, 0x44, 0x4B, 0x1B, 0x18, 0x17, 0x1D, 0x21,
        ],
    ),
    (
        0xE1,
        &[
            0xF0, 0x09, 0x13, 0x0C, 0x0D, 0x27, 0x3B, 0x44, 0x4D, 0x0B, 0x17, 0x17, 0x1D, 0x21,
        ],
    ),
    // Locks them again.
    (0xF0, &[0x3C]),
    (0xF0, &[0x69]),
];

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
        .orientation(Orientation::new().rotate(Rotation::Deg90).flip_horizontal())
        .init(&mut Delay)
        .unwrap();
    for (command, parameters) in PANEL_SETTINGS {
        // SAFETY: these don't change anything that `mipidsi` keeps track of.
        unsafe { display.dcs() }
            .write_raw(command, parameters)
            .unwrap();
    }
    ui::clear(&mut display).unwrap();
    backlight.set_high();
    // Dropping it would turn it off.
    backlight.persist();
    display
}

#[embassy_executor::task]
pub async fn run(
    mut display: Display,
    mut leds: Leds,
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
        leds.show(screens.lights());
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
