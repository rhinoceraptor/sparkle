//! Everything is drawn in memory each time, and then only what's different is sent to
//! the display, as that's slow. This is done one band at a time: the whole screen would
//! take 300 KB, which doesn't leave enough for the stack.

use core::convert::Infallible;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::SCREEN;

const WIDTH: usize = SCREEN.width as usize;
const HEIGHT: usize = SCREEN.height as usize;
/// Differences are found by comparing hashes of squares of this size, as there's no
/// room for a second copy of the pixels.
const TILE: usize = 16;
const COLUMNS: usize = WIDTH / TILE;
const ROWS: usize = HEIGHT / TILE;
/// How many lines are drawn at a time. What's in several bands is drawn several times.
const BAND_HEIGHT: usize = 64;

const _: () = assert!(HEIGHT.is_multiple_of(BAND_HEIGHT) && BAND_HEIGHT.is_multiple_of(TILE));

/// As a [`DrawTarget`], this is only the current band.
pub struct Canvas {
    pixels: [Rgb565; WIDTH * BAND_HEIGHT],
    /// The hashes of the tiles that are on the display.
    sent: [[u32; COLUMNS]; ROWS],
}

impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}

impl Canvas {
    /// This is all zeros, so a static one doesn't take up any flash.
    pub const fn new() -> Self {
        Self {
            pixels: [Rgb565::new(0, 0, 0); WIDTH * BAND_HEIGHT],
            sent: [[0; COLUMNS]; ROWS],
        }
    }

    /// Draws everything, and sends the tiles that have changed since the last time, or
    /// all of them the first time. `draw_band` gets the line that the band starts at.
    pub fn draw<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        draw_band: impl Fn(&mut Self, i32),
    ) -> Result<(), D::Error> {
        for top in (0..HEIGHT).step_by(BAND_HEIGHT) {
            draw_band(self, top as i32);
            self.send_changes(display, top)?;
        }
        Ok(())
    }

    fn send_changes<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        top: usize,
    ) -> Result<(), D::Error> {
        for y in (0..BAND_HEIGHT).step_by(TILE) {
            let row = (top + y) / TILE;
            let mut is_changed = [false; COLUMNS];
            for (column, is_changed) in is_changed.iter_mut().enumerate() {
                let hash = self.hash(column, y);
                *is_changed = hash != self.sent[row][column];
                self.sent[row][column] = hash;
            }
            // Neighbors are sent together.
            let mut column = 0;
            for run in is_changed.chunk_by(|a, b| a == b) {
                if run[0] {
                    let corner = Point::new((column * TILE) as i32, (top + y) as i32);
                    let size = Size::new((run.len() * TILE) as u32, TILE as u32);
                    let pixels = self.lines(column, y, run.len()).flatten().copied();
                    display.fill_contiguous(&Rectangle::new(corner, size), pixels)?;
                }
                column += run.len();
            }
        }
        Ok(())
    }

    fn hash(&self, column: usize, y: usize) -> u32 {
        // Not zero, so that nothing matches at first.
        let mut hash = 1u32;
        for pixel in self.lines(column, y, 1).flatten() {
            hash =
                (hash.rotate_left(5) ^ u32::from(pixel.into_storage())).wrapping_mul(0x9E37_79B9);
        }
        hash
    }

    /// The lines of pixels in some tiles next to each other. `y` is within the band.
    fn lines(&self, column: usize, y: usize, count: usize) -> impl Iterator<Item = &[Rgb565]> {
        let start = column * TILE;
        let (lines, _) = self.pixels.as_chunks::<WIDTH>();
        lines[y..][..TILE]
            .iter()
            .map(move |line| &line[start..start + count * TILE])
    }
}

impl OriginDimensions for Canvas {
    fn size(&self) -> Size {
        Size::new(WIDTH as u32, BAND_HEIGHT as u32)
    }
}

impl DrawTarget for Canvas {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Infallible>
    where
        I: IntoIterator<Item = Pixel<Rgb565>>,
    {
        for Pixel(point, color) in pixels {
            if let (Ok(x), Ok(y)) = (usize::try_from(point.x), usize::try_from(point.y))
                && x < WIDTH
                && y < BAND_HEIGHT
            {
                self.pixels[y * WIDTH + x] = color;
            }
        }
        Ok(())
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Rgb565) -> Result<(), Infallible> {
        let area = area.intersection(&self.bounding_box());
        // This isn't cropped if it has a height but no width, or the other way around.
        if area.is_zero_sized() {
            return Ok(());
        }
        let left = area.top_left.x as usize;
        let width = area.size.width as usize;
        for y in area.rows() {
            let start = y as usize * WIDTH + left;
            self.pixels[start..start + width].fill(color);
        }
        Ok(())
    }
}
