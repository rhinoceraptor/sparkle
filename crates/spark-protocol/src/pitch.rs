//! What the tuner hears.

/// The nearest note, and how far off it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pitch {
    /// In semitones above C. The octave isn't known.
    pub note: u8,
    /// In hundredths of a semitone. Negative is too low.
    pub cents: i8,
}

impl Pitch {
    /// Amps send an offset from 0 to 1, where 0.5 is in tune. It's -1 if there's
    /// no signal.
    pub(crate) fn new(note: u8, offset: f32) -> Option<Self> {
        (0.0..=1.0).contains(&offset).then(|| Self {
            note,
            cents: (offset * 100.0 + 0.5) as i8 - 50,
        })
    }
}
