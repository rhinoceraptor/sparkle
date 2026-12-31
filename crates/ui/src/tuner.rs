//! The tuner: the note, and a marker that's in the middle when it's in tune.

use buoyant::view::prelude::*;
use embedded_graphics::image::ImageDrawable;
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle as Area;
use embedded_graphics::text::{Baseline, Text as DrawnText};
use profont::{PROFONT_14_POINT, PROFONT_24_POINT};
use spark_protocol::Pitch;

use crate::SCREEN;
use crate::button::Buttons;
use crate::views::{ACTIVE_BUTTON, BUTTON, TEXT};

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

const SCALE: Size = Size::new(SCREEN.width - 40, 48);
const MARKER_WIDTH: u32 = 10;
/// How far the marker can go, from one end to the other.
const RANGE: i32 = (SCALE.width - MARKER_WIDTH) as i32;
/// There's one every ten cents.
const TICKS: [(); 9] = [(); 9];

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

    pub fn page(&self) -> Page {
        Page {
            note: Note {
                name: self.name(),
                color: self.color(),
            },
            advice: self.advice(),
            marker: self.current().map(|pitch| offset(pitch.cents)),
        }
    }
}

/// How far the marker is from the middle. Half a semitone off is at either end.
fn offset(cents: i8) -> i32 {
    i32::from(cents.clamp(-50, 50)) * RANGE / 100
}

pub struct Page {
    note: Note,
    advice: &'static str,
    /// How far it's from the middle.
    marker: Option<i32>,
}

impl Page {
    pub fn view(&self) -> impl View<Rgb565, Buttons> {
        let marker = self.marker.map(|offset| {
            Rectangle
                .foreground_color(TEXT)
                .frame()
                .with_width(MARKER_WIDTH)
                .offset(offset, 0)
        });
        VStack::new((
            Image::new(&self.note).frame().with_height(132),
            Text::new(self.advice, &PROFONT_24_POINT)
                .frame()
                .with_height(32),
            ZStack::new((scale(), marker))
                .frame_sized(SCALE.width, SCALE.height)
                .frame()
                .with_height(72),
            Text::new("Touch to close", &PROFONT_14_POINT)
                .frame()
                .with_height(36),
        ))
        .flex_infinite_width(HorizontalAlignment::Center)
        .flex_infinite_height(VerticalAlignment::Top)
    }
}

/// What's behind the marker: a green band in the middle, for in tune.
fn scale() -> impl View<Rgb565, Buttons> {
    let band = 2 * offset(TOLERANCE) as u32 + MARKER_WIDTH;
    let ticks = ForEach::<{ TICKS.len() }>::new_horizontal(&TICKS, |()| {
        Rectangle.foreground_color(ACTIVE_BUTTON).frame_sized(1, 10)
    });
    ZStack::new((
        Rectangle.foreground_color(BUTTON),
        Rectangle.foreground_color(IN_TUNE).frame().with_width(band),
        ticks.with_spacing(RANGE as u32 / 10 - 1),
    ))
    .with_vertical_alignment(VerticalAlignment::Bottom)
}

/// The name of the note, in large letters.
struct Note {
    name: &'static str,
    color: Rgb565,
}

impl OriginDimensions for Note {
    fn size(&self) -> Size {
        let character = NOTE_FONT.character_size * NOTE_SCALE;
        Size::new(character.width * self.name.len() as u32, character.height)
    }
}

impl ImageDrawable for Note {
    type Color = Rgb565;

    fn draw<D: DrawTarget<Color = Rgb565>>(&self, target: &mut D) -> Result<(), D::Error> {
        let style = MonoTextStyle::new(&NOTE_FONT, self.color);
        DrawnText::with_baseline(self.name, Point::zero(), style, Baseline::Top)
            .draw(&mut Scaled(target))?;
        Ok(())
    }

    fn draw_sub_image<D: DrawTarget<Color = Rgb565>>(
        &self,
        target: &mut D,
        area: &Area,
    ) -> Result<(), D::Error> {
        self.draw(&mut target.translated(-area.top_left).clipped(area))
    }
}

/// Draws larger pixels.
struct Scaled<'a, D>(&'a mut D);

impl<D: DrawTarget> Dimensions for Scaled<'_, D> {
    fn bounding_box(&self) -> Area {
        let area = self.0.bounding_box();
        Area::new(area.top_left / NOTE_SCALE as i32, area.size / NOTE_SCALE)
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
            let area = Area::new(point * NOTE_SCALE as i32, Size::new_equal(NOTE_SCALE));
            self.0.fill_solid(&area, color)?;
        }
        Ok(())
    }
}
