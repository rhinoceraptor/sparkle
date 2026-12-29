//! What's on the screen: a bar of amps along the top, a column of preset
//! buttons down the left, and the status in the rest.
//!
//! This doesn't touch the hardware, so it can draw to anything.

use core::num::NonZeroU8;

use amp_list::SLOTS;
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use profont::{PROFONT_12_POINT, PROFONT_24_POINT};
use spark_protocol::AmpName;

pub const SCREEN: Size = Size::new(480, 320);

const PRESETS: [&str; 4] = ["1", "2", "3", "4"];
const AMP_CELL: Size = Size::new(SCREEN.width / SLOTS as u32, 64);
const PRESET_CELL: Size = Size::new(
    120,
    (SCREEN.height - AMP_CELL.height) / PRESETS.len() as u32,
);
const MARGIN: i32 = 4;
const TARGET_ARM: i32 = 15;

const BACKGROUND: Rgb565 = Rgb565::BLACK;
const BUTTON: Rgb565 = Rgb565::new(6, 12, 6);
const ACTIVE_BUTTON: Rgb565 = Rgb565::new(26, 24, 0);
const TEXT: Rgb565 = Rgb565::WHITE;

/// Something to show.
#[derive(Clone)]
pub enum Status {
    Starting,
    /// The amps nearby, by slot.
    Amps {
        names: [Option<AmpName>; SLOTS],
        selected: Option<usize>,
    },
    /// The selected amp is out of reach, or connected to something else.
    Waiting,
    Connecting,
    Connected,
    AmpName(AmpName),
    /// The preset that the amp is on, if it's on a stored one.
    Preset(Option<NonZeroU8>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// The amp in this slot.
    Amp(usize),
    Preset(NonZeroU8),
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
    draw_label(display, screen, BACKGROUND, &PROFONT_24_POINT, message)?;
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
    draw_presets(display, None)
}

/// Updates the parts of the screen that a status affects.
pub fn draw_status<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    status: &Status,
) -> Result<(), D::Error> {
    match status {
        Status::Starting => draw_text(display, "Starting..."),
        Status::Amps { names, selected } => {
            draw_amps(display, names, *selected)?;
            if selected.is_some() {
                Ok(())
            } else if names.iter().any(Option::is_some) {
                draw_text(display, "Select an amp")
            } else {
                draw_text(display, "Looking for amps...")
            }
        }
        Status::Waiting => {
            // We don't know what preset the amp will be on.
            draw_presets(display, None)?;
            draw_text(display, "Waiting for amp...")
        }
        Status::Connecting => draw_text(display, "Connecting..."),
        Status::Connected => draw_text(display, "Connected!"),
        Status::AmpName(name) => draw_text(display, name),
        Status::Preset(preset) => draw_presets(display, *preset),
    }
}

/// The button at a point, if there is one.
pub fn button_at(point: Point) -> Option<Button> {
    let amp = (0..SLOTS)
        .find(|&slot| amp_cell(slot).contains(point))
        .map(Button::Amp);
    amp.or_else(|| {
        let index = (0..PRESETS.len()).find(|&index| preset_cell(index).contains(point))?;
        NonZeroU8::new(index as u8 + 1).map(Button::Preset)
    })
}

fn draw_amps<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    names: &[Option<AmpName>; SLOTS],
    selected: Option<usize>,
) -> Result<(), D::Error> {
    for (slot, name) in names.iter().enumerate() {
        let (color, name) = match name {
            Some(name) => (button_color(selected == Some(slot)), name.as_str()),
            None => (BACKGROUND, ""),
        };
        let area = amp_cell(slot).offset(-MARGIN);
        draw_label(display, area, color, &PROFONT_12_POINT, name)?;
    }
    Ok(())
}

fn draw_presets<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    active: Option<NonZeroU8>,
) -> Result<(), D::Error> {
    for (index, label) in PRESETS.into_iter().enumerate() {
        let is_active = active.is_some_and(|preset| usize::from(preset.get()) == index + 1);
        let area = preset_cell(index).offset(-MARGIN);
        draw_label(
            display,
            area,
            button_color(is_active),
            &PROFONT_24_POINT,
            label,
        )?;
    }
    Ok(())
}

fn draw_text<D: DrawTarget<Color = Rgb565>>(display: &mut D, text: &str) -> Result<(), D::Error> {
    let corner = Point::new(PRESET_CELL.width as i32, AMP_CELL.height as i32);
    let area = Rectangle::new(
        corner,
        SCREEN - Size::new(PRESET_CELL.width, AMP_CELL.height),
    );
    draw_label(display, area, BACKGROUND, &PROFONT_24_POINT, text)
}

fn button_color(is_active: bool) -> Rgb565 {
    if is_active { ACTIVE_BUTTON } else { BUTTON }
}

/// The area that an amp's button responds to, including the margin around it.
fn amp_cell(slot: usize) -> Rectangle {
    Rectangle::new(Point::new(slot as i32 * AMP_CELL.width as i32, 0), AMP_CELL)
}

/// The same, for a preset's button.
fn preset_cell(index: usize) -> Rectangle {
    let y = AMP_CELL.height as i32 + index as i32 * PRESET_CELL.height as i32;
    Rectangle::new(Point::new(0, y), PRESET_CELL)
}

/// Fills an area, with a label in the middle. Whatever doesn't fit is cut off.
fn draw_label<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    area: Rectangle,
    color: Rgb565,
    font: &MonoFont<'_>,
    label: &str,
) -> Result<(), D::Error> {
    let display = &mut display.clipped(&area);
    area.into_styled(PrimitiveStyle::with_fill(color))
        .draw(display)?;
    Text::with_text_style(
        label,
        area.center(),
        MonoTextStyle::new(font, TEXT),
        TextStyleBuilder::new()
            .alignment(Alignment::Center)
            .baseline(Baseline::Middle)
            .build(),
    )
    .draw(display)?;
    Ok(())
}
