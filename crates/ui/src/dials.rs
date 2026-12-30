//! The page with the dials of a model. Knobs are sliders, with a button on each
//! end for small steps.

use core::fmt::Write;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use embedded_graphics::text::Alignment;
use heapless::String;
use profont::{PROFONT_12_POINT, PROFONT_14_POINT, PROFONT_24_POINT};
use spark_protocol::Tone;
use spark_protocol::models::{Dial, Slot};

use crate::layout::{DialCells, dial_cells};
use crate::{BUTTON, MARGIN, button_color, draw_label, draw_text, fitting_font};

/// Between the end of a slider and its text.
const PADDING: i32 = 8;
/// Fits "10.0" in the font for values.
const VALUE_WIDTH: u32 = 48;

/// A dial of a model that's in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    pub number: u8,
    name: String<16>,
    pub is_switch: bool,
    /// In percent.
    pub value: u8,
}

/// The dials of what's in a slot. All of them if it's a model that we don't
/// know, or else the ones that the app has too.
pub fn settings(tone: &Tone, slot: Slot) -> impl Iterator<Item = Setting> {
    let effect = tone.effect(slot);
    let known = slot.dials(&effect.model);
    let values = effect.dials.iter().enumerate();
    values.map_while(move |(index, &value)| {
        let mut name = String::new();
        let mut is_switch = false;
        let written = match known {
            None => write!(name, "Dial {}", index + 1),
            Some(dials) => match dials.get(index)? {
                Dial::Knob(known) => name.write_str(known),
                Dial::Switch(known) => {
                    is_switch = true;
                    name.write_str(known)
                }
            },
        };
        // The tests check that the names fit.
        written.ok()?;
        Some(Setting {
            number: index as u8,
            name,
            is_switch,
            value,
        })
    })
}

impl Setting {
    pub fn is_on(&self) -> bool {
        self.value >= 50
    }

    /// Draws all of it. `count` is how many there are.
    pub fn draw<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        row: usize,
        count: usize,
    ) -> Result<(), D::Error> {
        let cells = dial_cells(row, count);
        if self.is_switch {
            let area = cells.all().offset(-MARGIN);
            let color = button_color(self.is_on());
            area.into_styled(PrimitiveStyle::with_fill(color))
                .draw(display)?;
            let value = if self.is_on() { "On" } else { "Off" };
            return self.draw_texts(display, area, value);
        }
        for (cell, label) in [(cells.decrease, "-"), (cells.increase, "+")] {
            draw_label(
                display,
                cell.offset(-MARGIN),
                BUTTON,
                &PROFONT_24_POINT,
                label,
            )?;
        }
        self.draw_slider(display, &cells)
    }

    /// Draws only what's different after the value has changed, as redrawing
    /// everything flickers.
    pub fn redraw<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        previous: &Self,
        row: usize,
        count: usize,
    ) -> Result<(), D::Error> {
        if self.is_switch {
            return self.draw(display, row, count);
        }
        let cells = dial_cells(row, count);
        let area = cells.slider();
        let ends = [self.value, previous.value].map(|value| cells.position(value));
        let left = ends[0].min(ends[1]);
        let changed = Rectangle::new(
            Point::new(left, area.top_left.y),
            Size::new(ends[0].abs_diff(ends[1]), area.size.height),
        );
        self.draw_slider(&mut display.clipped(&changed), &cells)?;
        let value_left = area.top_left.x + (area.size.width - VALUE_WIDTH) as i32;
        let value = Rectangle::new(
            Point::new(value_left, area.top_left.y),
            Size::new(VALUE_WIDTH, area.size.height),
        );
        self.draw_slider(&mut display.clipped(&value), &cells)
    }

    fn draw_slider<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        cells: &DialCells,
    ) -> Result<(), D::Error> {
        let area = cells.slider();
        let filled = (cells.position(self.value) - area.top_left.x) as u32;
        let height = area.size.height;
        let left = Rectangle::new(area.top_left, Size::new(filled, height));
        let right = Rectangle::new(
            area.top_left + Point::new(filled as i32, 0),
            Size::new(area.size.width - filled, height),
        );
        for (part, is_filled) in [(left, true), (right, false)] {
            part.into_styled(PrimitiveStyle::with_fill(button_color(is_filled)))
                .draw(display)?;
        }
        // Like the app, which goes from 0 to 10.
        let mut value = String::<4>::new();
        write!(value, "{}.{}", self.value / 10, self.value % 10).unwrap_or_default();
        self.draw_texts(display, area, &value)
    }

    fn draw_texts<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        area: Rectangle,
        value: &str,
    ) -> Result<(), D::Error> {
        let y = area.center().y;
        let left = Point::new(area.top_left.x + PADDING, y);
        let right = Point::new(area.top_left.x + area.size.width as i32 - 1 - PADDING, y);
        let fonts = [&PROFONT_14_POINT, &PROFONT_12_POINT];
        let font = fitting_font(&fonts, &self.name, area);
        draw_text(display, left, Alignment::Left, font, &self.name)?;
        draw_text(display, right, Alignment::Right, &PROFONT_14_POINT, value)
    }
}
