//! The tuner: the note, and a marker that's in the middle when it's in tune.

use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use profont::{PROFONT_14_POINT, PROFONT_24_POINT};
use spark_protocol::Pitch;

use crate::layout::{BODY, SCREEN};
use crate::{ACTIVE_BUTTON, BACKGROUND, BUTTON, TEXT, draw_label};

/// In the order of [`Pitch::note`].
const NOTES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
/// How far off still counts as in tune, in cents. This is what the app uses.
const TOLERANCE: i8 = 4;

const IN_TUNE: Rgb565 = Rgb565::new(0, 44, 6);
const NO_SIGNAL: Rgb565 = Rgb565::new(10, 20, 10);

/// The font is much too small to read from a distance.
const NOTE_FONT: MonoFont<'_> = PROFONT_24_POINT;
const NOTE_SCALE: u32 = 4;
const NOTE: Rectangle = row(8, NOTE_FONT.character_size.height * NOTE_SCALE);
const ADVICE: Rectangle = row(132, 32);
const HINT: Rectangle = row(240, 28);

const SCALE: Rectangle = Rectangle::new(
    Point::new(20, BODY.top_left.y + 176),
    Size::new(SCREEN.width - 40, 48),
);
const MARKER_WIDTH: u32 = 10;

const fn row(y: i32, height: u32) -> Rectangle {
    let corner = Point::new(0, BODY.top_left.y + y);
    Rectangle::new(corner, Size::new(SCREEN.width, height))
}

/// What the tuner shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tuner {
    /// The last one that was heard.
    pitch: Option<Pitch>,
    /// Whether that's still sounding.
    has_signal: bool,
}

impl Tuner {
    /// Takes the next reading, which is `None` if there's no signal.
    pub fn hear(&mut self, pitch: Option<Pitch>) {
        self.has_signal = pitch.is_some();
        self.pitch = pitch.or(self.pitch);
    }

    /// Draws everything, on an empty body.
    pub fn draw<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        draw_label(
            display,
            HINT,
            BACKGROUND,
            &PROFONT_14_POINT,
            "Touch to close",
        )?;
        draw_scale(display)?;
        draw_label(
            display,
            ADVICE,
            BACKGROUND,
            &PROFONT_24_POINT,
            self.advice(),
        )?;
        self.draw_note(display)?;
        self.draw_marker(display)
    }

    /// Draws only what's different, as this changes many times a second.
    pub fn redraw<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        previous: &Self,
    ) -> Result<(), D::Error> {
        if self.advice() != previous.advice() {
            draw_label(
                display,
                ADVICE,
                BACKGROUND,
                &PROFONT_24_POINT,
                self.advice(),
            )?;
        }
        if self.name() != previous.name() {
            NOTE.into_styled(PrimitiveStyle::with_fill(BACKGROUND))
                .draw(display)?;
        }
        if (self.name(), self.color()) != (previous.name(), previous.color()) {
            self.draw_note(display)?;
        }
        if (self.marker(), self.color()) != (previous.marker(), previous.color()) {
            if let Some(marker) = previous.marker() {
                draw_scale(&mut display.clipped(&marker))?;
            }
            self.draw_marker(display)?;
        }
        Ok(())
    }

    fn name(&self) -> &'static str {
        self.pitch
            .and_then(|pitch| NOTES.get(usize::from(pitch.note)))
            .copied()
            .unwrap_or("-")
    }

    /// The pitch, while there's a signal.
    fn current(&self) -> Option<Pitch> {
        self.pitch.filter(|_| self.has_signal)
    }

    fn advice(&self) -> &'static str {
        match self.current() {
            None => "Play a string",
            Some(pitch) if pitch.cents < -TOLERANCE => "Too low",
            Some(pitch) if pitch.cents > TOLERANCE => "Too high",
            Some(_) => "In tune",
        }
    }

    fn color(&self) -> Rgb565 {
        match self.current() {
            None => NO_SIGNAL,
            Some(pitch) if pitch.cents.unsigned_abs() <= TOLERANCE.unsigned_abs() => IN_TUNE,
            Some(_) => TEXT,
        }
    }

    fn marker(&self) -> Option<Rectangle> {
        let x = position(self.current()?.cents) - MARKER_WIDTH as i32 / 2;
        let corner = Point::new(x, SCALE.top_left.y);
        Some(Rectangle::new(
            corner,
            Size::new(MARKER_WIDTH, SCALE.size.height),
        ))
    }

    fn draw_marker<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        let Some(marker) = self.marker() else {
            return Ok(());
        };
        marker
            .into_styled(PrimitiveStyle::with_fill(TEXT))
            .draw(display)
    }

    fn draw_note<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        let scaled = &mut Scaled {
            target: display,
            origin: NOTE.center(),
        };
        let style = TextStyleBuilder::new()
            .alignment(Alignment::Center)
            .baseline(Baseline::Middle)
            .build();
        let font = MonoTextStyle::new(&NOTE_FONT, self.color());
        Text::with_text_style(self.name(), Point::zero(), font, style).draw(scaled)?;
        Ok(())
    }
}

/// Where the middle of the marker goes. Half a semitone off is at either end.
fn position(cents: i8) -> i32 {
    let range = (SCALE.size.width - MARKER_WIDTH) as i32;
    let center = SCALE.top_left.x + SCALE.size.width as i32 / 2;
    center + i32::from(cents.clamp(-50, 50)) * range / 100
}

/// Draws what's behind the marker: a green band in the middle, for in tune.
fn draw_scale<D: DrawTarget<Color = Rgb565>>(display: &mut D) -> Result<(), D::Error> {
    let left = position(-TOLERANCE) - MARKER_WIDTH as i32 / 2;
    let right = position(TOLERANCE) + MARKER_WIDTH as i32 / 2;
    let start = SCALE.top_left;
    let part = |from: i32, to: i32| {
        let size = Size::new((to - from) as u32, SCALE.size.height);
        Rectangle::new(Point::new(from, start.y), size)
    };
    let parts = [
        (part(start.x, left), BUTTON),
        (part(left, right), IN_TUNE),
        (part(right, start.x + SCALE.size.width as i32), BUTTON),
    ];
    for (part, color) in parts {
        part.into_styled(PrimitiveStyle::with_fill(color))
            .draw(display)?;
    }
    // Every ten cents.
    for tick in -4..=4 {
        let corner = Point::new(position(tick * 10), start.y + SCALE.size.height as i32 - 10);
        Rectangle::new(corner, Size::new(1, 10))
            .into_styled(PrimitiveStyle::with_fill(ACTIVE_BUTTON))
            .draw(display)?;
    }
    Ok(())
}

/// Draws larger pixels, around a point.
struct Scaled<'a, D> {
    target: &'a mut D,
    origin: Point,
}

impl<D: DrawTarget> Dimensions for Scaled<'_, D> {
    fn bounding_box(&self) -> Rectangle {
        let size = self.target.bounding_box().size / NOTE_SCALE;
        Rectangle::with_center(Point::zero(), size)
    }
}

impl<D: DrawTarget> DrawTarget for Scaled<'_, D> {
    type Color = D::Color;
    type Error = D::Error;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), D::Error>
    where
        I: IntoIterator<Item = Pixel<D::Color>>,
    {
        for Pixel(point, color) in pixels {
            let corner = self.origin + point * NOTE_SCALE as i32;
            let area = Rectangle::new(corner, Size::new_equal(NOTE_SCALE));
            self.target.fill_solid(&area, color)?;
        }
        Ok(())
    }
}
