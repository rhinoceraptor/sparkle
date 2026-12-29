//! What's on the screen: a status line above four preset buttons.
//!
//! This doesn't touch the hardware, so it can draw to anything.

use core::num::NonZeroU8;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use profont::PROFONT_24_POINT;
use spark_protocol::AmpName;

pub const SCREEN: Size = Size::new(480, 320);

const PRESETS: [&str; 4] = ["1", "2", "3", "4"];
const TITLE_HEIGHT: u32 = 64;
const COLUMNS: u32 = 2;
const CELL: Size = Size::new(
    SCREEN.width / COLUMNS,
    (SCREEN.height - TITLE_HEIGHT) / (PRESETS.len() as u32 / COLUMNS),
);
const MARGIN: i32 = 6;
const TARGET_ARM: i32 = 15;

const BACKGROUND: Rgb565 = Rgb565::BLACK;
const BUTTON: Rgb565 = Rgb565::new(6, 12, 6);
const ACTIVE_BUTTON: Rgb565 = Rgb565::new(26, 24, 0);
const TEXT: Rgb565 = Rgb565::WHITE;

/// What the controller is doing.
#[derive(Clone)]
pub enum Status {
    Starting,
    Scanning,
    Connecting,
    Connected,
    AmpName(AmpName),
    /// The amp was switched to this preset.
    Preset(NonZeroU8),
    Disconnected,
}

pub fn clear<D: DrawTarget<Color = Rgb565>>(display: &mut D) -> Result<(), D::Error> {
    display.clear(BACKGROUND)
}

/// Draws a cross to tap, for calibrating the touch screen.
pub fn draw_target<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    target: Point,
    message: &str,
) -> Result<(), D::Error> {
    clear(display)?;
    let screen = Rectangle::new(Point::zero(), SCREEN);
    draw_label(display, screen, BACKGROUND, message)?;
    for arm in [Point::new(TARGET_ARM, 0), Point::new(0, TARGET_ARM)] {
        Line::new(target - arm, target + arm)
            .into_styled(PrimitiveStyle::with_stroke(TEXT, 3))
            .draw(display)?;
    }
    Ok(())
}

/// Draws the whole screen, before anything is known.
pub fn draw_initial<D: DrawTarget<Color = Rgb565>>(display: &mut D) -> Result<(), D::Error> {
    clear(display)?;
    draw_buttons(display, None)
}

/// Updates the parts of the screen that a status affects.
pub fn draw_status<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    status: &Status,
) -> Result<(), D::Error> {
    let title = match status {
        Status::Preset(preset) => return draw_buttons(display, Some(*preset)),
        Status::Starting => "Starting...",
        Status::Scanning => "Scanning...",
        Status::Connecting => "Connecting...",
        Status::Connected => "Connected!",
        Status::AmpName(name) => name,
        Status::Disconnected => {
            draw_buttons(display, None)?;
            "Disconnected"
        }
    };
    let area = Rectangle::new(Point::zero(), Size::new(SCREEN.width, TITLE_HEIGHT));
    draw_label(display, area, BACKGROUND, title)
}

/// The preset whose button is at a point, if there is one.
pub fn preset_at(point: Point) -> Option<NonZeroU8> {
    let index = (0..PRESETS.len()).find(|&index| cell(index).contains(point))?;
    NonZeroU8::new(index as u8 + 1)
}

fn draw_buttons<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    active: Option<NonZeroU8>,
) -> Result<(), D::Error> {
    for (index, label) in PRESETS.into_iter().enumerate() {
        let is_active = active.is_some_and(|preset| usize::from(preset.get()) == index + 1);
        let color = if is_active { ACTIVE_BUTTON } else { BUTTON };
        draw_label(display, cell(index).offset(-MARGIN), color, label)?;
    }
    Ok(())
}

/// The area that a button responds to, including the margin around it.
fn cell(index: usize) -> Rectangle {
    let index = index as u32;
    let x = index % COLUMNS * CELL.width;
    let y = TITLE_HEIGHT + index / COLUMNS * CELL.height;
    Rectangle::new(Point::new(x as i32, y as i32), CELL)
}

fn draw_label<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    area: Rectangle,
    color: Rgb565,
    label: &str,
) -> Result<(), D::Error> {
    area.into_styled(PrimitiveStyle::with_fill(color))
        .draw(display)?;
    Text::with_text_style(
        label,
        area.center(),
        MonoTextStyle::new(&PROFONT_24_POINT, TEXT),
        TextStyleBuilder::new()
            .alignment(Alignment::Center)
            .baseline(Baseline::Middle)
            .build(),
    )
    .draw(display)?;
    Ok(())
}
