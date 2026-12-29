//! Maps raw touch readings to screen positions, from taps on known targets.

#![no_std]

/// How far the targets are from the edges of the screen, in pixels.
pub const INSET: i32 = 40;

const MAGIC: [u8; 4] = *b"TCH1";
/// The size of a stored calibration.
pub const STORED_LEN: usize = 16;

/// The least that raw readings may differ between opposite targets. Readings
/// go up to 4095, so on a working screen this is far exceeded.
const MIN_RANGE: i32 = 1000;

/// A raw reading, as x and y.
pub type Raw = (u16, u16);

/// The raw readings at the edges of the screen. Backwards axes have a start
/// that's greater than their end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Calibration {
    /// Whether raw y is the horizontal axis.
    swapped: bool,
    left: i16,
    right: i16,
    top: i16,
    bottom: i16,
}

/// Where to show the targets, in the order they should be tapped: clockwise
/// from the top left.
pub fn targets((width, height): (i32, i32)) -> [(i32, i32); 4] {
    let (right, bottom) = (width - 1 - INSET, height - 1 - INSET);
    [
        (INSET, INSET),
        (right, INSET),
        (right, bottom),
        (INSET, bottom),
    ]
}

impl Calibration {
    /// Works out a calibration from taps on each of the [`targets`]. Returns
    /// `None` if the taps can't have been on them.
    pub fn from_taps(taps: [Raw; 4], size: (i32, i32)) -> Option<Self> {
        let across = |(x, y): Raw| (i32::from(x), i32::from(y));
        let [a, b, ..] = taps.map(across);
        let swapped = (b.1 - a.1).abs() > (b.0 - a.0).abs();

        let [top_left, top_right, bottom_right, bottom_left] =
            taps.map(|(x, y)| if swapped { (y, x) } else { (x, y) });
        let (left, right) = edges(
            [top_left.0, bottom_left.0],
            [top_right.0, bottom_right.0],
            size.0,
        )?;
        let (top, bottom) = edges(
            [top_left.1, top_right.1],
            [bottom_left.1, bottom_right.1],
            size.1,
        )?;
        Some(Self {
            swapped,
            left,
            right,
            top,
            bottom,
        })
    }

    /// The position on the screen of a raw reading.
    pub fn to_screen(self, (x, y): Raw, (width, height): (i32, i32)) -> (i32, i32) {
        let (across, down) = if self.swapped { (y, x) } else { (x, y) };
        (
            scale(across, self.left, self.right, width),
            scale(down, self.top, self.bottom, height),
        )
    }

    pub fn to_bytes(self) -> [u8; STORED_LEN] {
        let mut bytes = [0; STORED_LEN];
        bytes[..4].copy_from_slice(&MAGIC);
        bytes[4] = self.swapped.into();
        let edges = [self.left, self.right, self.top, self.bottom];
        for (field, edge) in bytes[6..14].as_chunks_mut().0.iter_mut().zip(edges) {
            *field = edge.to_le_bytes();
        }
        let checksum = checksum(&bytes[..14]);
        bytes[14..].copy_from_slice(&checksum.to_le_bytes());
        bytes
    }

    /// Returns `None` if there's no valid calibration in the bytes, as in
    /// flash that is erased or was only partly written.
    pub fn from_bytes(bytes: &[u8; STORED_LEN]) -> Option<Self> {
        let field = |at: usize| [bytes[at], bytes[at + 1]];
        if bytes[..4] != MAGIC || field(14) != checksum(&bytes[..14]).to_le_bytes() {
            return None;
        }
        let edge = |index: usize| i16::from_le_bytes(field(6 + 2 * index));
        let calibration = Self {
            swapped: bytes[4] != 0,
            left: edge(0),
            right: edge(1),
            top: edge(2),
            bottom: edge(3),
        };
        (calibration.left != calibration.right && calibration.top != calibration.bottom)
            .then_some(calibration)
    }
}

/// Finds the readings at both edges of an axis, from two readings at the
/// targets near each edge.
fn edges(start: [u16; 2], end: [u16; 2], size: i32) -> Option<(i16, i16)> {
    let middle = |[a, b]: [u16; 2]| (i32::from(a) + i32::from(b)) / 2;
    let spread = |[a, b]: [u16; 2]| i32::from(a.abs_diff(b));
    let (first, last) = (middle(start), middle(end));
    let range = last - first;
    if range.abs() < MIN_RANGE || spread(start).max(spread(end)) > range.abs() / 6 {
        return None;
    }
    let beyond = range * INSET / (size - 1 - 2 * INSET);
    Some((
        (first - beyond).try_into().ok()?,
        (last + beyond).try_into().ok()?,
    ))
}

fn scale(raw: u16, start: i16, end: i16, size: i32) -> i32 {
    let (raw, start, end) = (i32::from(raw), i32::from(start), i32::from(end));
    ((raw - start) * (size - 1) / (end - start)).clamp(0, size - 1)
}

/// Fletcher-16.
fn checksum(bytes: &[u8]) -> u16 {
    let (low, high) = bytes.iter().fold((0u16, 0u16), |(low, high), &byte| {
        let low = (low + u16::from(byte)) % 255;
        (low, (high + low) % 255)
    });
    high << 8 | low
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (i32, i32) = (480, 320);

    /// A touch controller mounted in one of the eight possible ways.
    fn read((x, y): (i32, i32), swapped: bool, flip_x: bool, flip_y: bool) -> Raw {
        let raw = |at: i32, size: i32, flip: bool| {
            let at = if flip { size - 1 - at } else { at };
            (250 + at * 3600 / (size - 1)) as u16
        };
        let (x, y) = (raw(x, SIZE.0, flip_x), raw(y, SIZE.1, flip_y));
        if swapped { (y, x) } else { (x, y) }
    }

    fn orientations() -> impl Iterator<Item = (bool, bool, bool)> {
        (0..8).map(|bits| (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0))
    }

    #[test]
    fn calibrates_every_orientation() {
        for (swapped, flip_x, flip_y) in orientations() {
            let taps = targets(SIZE).map(|at| read(at, swapped, flip_x, flip_y));
            let calibration = Calibration::from_taps(taps, SIZE).unwrap();
            for x in (0..SIZE.0).step_by(7) {
                for y in (0..SIZE.1).step_by(7) {
                    let raw = read((x, y), swapped, flip_x, flip_y);
                    let (got_x, got_y) = calibration.to_screen(raw, SIZE);
                    assert!((got_x - x).abs() <= 1, "x {x} became {got_x}");
                    assert!((got_y - y).abs() <= 1, "y {y} became {got_y}");
                }
            }
        }
    }

    #[test]
    fn tolerates_imprecise_taps() {
        let offsets = [(6, -5), (-6, 4), (5, 6), (-4, -6)];
        let mut taps = targets(SIZE);
        for (tap, offset) in taps.iter_mut().zip(offsets) {
            *tap = (tap.0 + offset.0, tap.1 + offset.1);
        }
        let taps = taps.map(|at| read(at, true, false, false));
        let calibration = Calibration::from_taps(taps, SIZE).unwrap();
        for at in [(0, 0), (240, 160), (479, 319)] {
            let got = calibration.to_screen(read(at, true, false, false), SIZE);
            assert!((got.0 - at.0).abs() <= 10 && (got.1 - at.1).abs() <= 10);
        }
    }

    #[test]
    fn rejects_bad_taps() {
        let good = targets(SIZE).map(|at| read(at, true, false, true));
        // The same place every time, one tap in the wrong corner, and two
        // targets tapped in the wrong order.
        assert_eq!(Calibration::from_taps([good[0]; 4], SIZE), None);
        for wrong in 1..4 {
            let mut taps = good;
            taps[wrong] = good[0];
            assert_eq!(Calibration::from_taps(taps, SIZE), None, "tap {wrong}");
        }
        let swapped = [good[0], good[2], good[1], good[3]];
        assert_eq!(Calibration::from_taps(swapped, SIZE), None);
    }

    #[test]
    fn keeps_readings_on_the_screen() {
        for (swapped, flip_x, flip_y) in orientations() {
            let taps = targets(SIZE).map(|at| read(at, swapped, flip_x, flip_y));
            let calibration = Calibration::from_taps(taps, SIZE).unwrap();
            for raw in [(0, 0), (0, 4095), (4095, 0), (4095, 4095)] {
                let (x, y) = calibration.to_screen(raw, SIZE);
                assert!((0..SIZE.0).contains(&x) && (0..SIZE.1).contains(&y));
            }
        }
    }

    #[test]
    fn stores_and_loads() {
        for (swapped, flip_x, flip_y) in orientations() {
            let taps = targets(SIZE).map(|at| read(at, swapped, flip_x, flip_y));
            let calibration = Calibration::from_taps(taps, SIZE).unwrap();
            let bytes = calibration.to_bytes();
            assert_eq!(Calibration::from_bytes(&bytes), Some(calibration));

            // Interrupted partway through writing to erased flash.
            for len in 0..STORED_LEN {
                let mut partial = [0xFF; STORED_LEN];
                partial[..len].copy_from_slice(&bytes[..len]);
                assert_eq!(Calibration::from_bytes(&partial), None, "length {len}");
            }
        }
    }
}
