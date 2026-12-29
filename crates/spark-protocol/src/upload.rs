//! Sends a tone back to the amp, to store it as one of its presets.

use core::num::NonZeroU8;

use heapless::Vec;

use crate::reader::Reader;
use crate::tone::Tone;
use crate::{MAX_TONE_LEN, Payload, extend};

/// How much of the tone the app sends at a time.
const PART_LEN: usize = 128;
/// The number of parts, which one it is, and its length.
pub(crate) const PART_HEADER_LEN: usize = 3;
pub(crate) const MAX_PART_LEN: usize = PART_HEADER_LEN + PART_LEN;

/// Older amps, like the Spark 40, have firmware 1.x.
const FIRMWARE_2: u32 = 0x0200_0000;

/// What the app adds to a tone that has no loudness and extra gain. These are
/// its defaults: 9990, which means that it isn't known, and 0.5.
const DEFAULT_GAINS: [u8; 10] = [0xCA, 0x46, 0x1C, 0x18, 0x00, 0xCA, 0x3F, 0x00, 0x00, 0x00];

/// A tone on its way to the amp.
pub struct Upload {
    data: Vec<u8, { MAX_TONE_LEN + DEFAULT_GAINS.len() }>,
    /// Whether each part has the next sequence number, rather than all of them
    /// the same.
    pub(crate) counts_parts: bool,
}

impl Upload {
    /// Takes a tone the way that the amp sent it, as there's more in it than we
    /// read. See [`crate::Decoder::tone`].
    pub fn new(tone: &[u8], preset: NonZeroU8, firmware: u32) -> Option<Self> {
        let (_, rest) = tone.split_at_checked(2)?;
        let (&sum, settings) = rest.split_last()?;
        if sum != byte_sum(settings) {
            return None;
        }
        let mut reader = Reader::new(settings);
        Tone::read(&mut reader)?;

        let is_firmware_2 = firmware >= FIRMWARE_2;
        let mut data = Vec::new();
        data.extend_from_slice(&[0, preset.get() - 1]).ok()?;
        data.extend_from_slice(settings).ok()?;
        // The app does this for the Spark 2. The 0xSpark40 project stores tones
        // on a Spark 40 without it.
        if is_firmware_2 && reader.is_empty() {
            data.extend_from_slice(&DEFAULT_GAINS).ok()?;
        }
        let sum = byte_sum(&data[2..]);
        data.push(sum).ok()?;
        Some(Self {
            data,
            // According to 0xSpark40, a Spark 40 confirms parts that have the
            // same number, but doesn't store them.
            counts_parts: !is_firmware_2,
        })
    }

    /// Whether a tone that the amp sent is the one that we uploaded.
    pub fn is_same(&self, tone: &[u8]) -> bool {
        match (Tone::parse(&self.data), Tone::parse(tone)) {
            (Some(ours), Some(theirs)) => is_same(&ours, &theirs),
            _ => false,
        }
    }

    pub(crate) fn part(&self, index: usize) -> Option<Payload> {
        let mut parts = self.data.chunks(PART_LEN);
        let count = parts.len();
        let part = parts.nth(index)?;
        let mut payload = Payload::new();
        extend(&mut payload, &[count as u8, index as u8, part.len() as u8]);
        extend(&mut payload, part);
        Some(payload)
    }
}

/// A Spark 40 can report more dials for the settings in use than for a stored
/// preset, so those don't count.
fn is_same(ours: &Tone, theirs: &Tone) -> bool {
    let mut effects = ours.effects.iter().zip(&theirs.effects);
    ours.name == theirs.name
        && ours.reverb_type == theirs.reverb_type
        && effects.all(|(ours, theirs)| {
            ours.model == theirs.model
                && ours.is_on == theirs.is_on
                && ours.dials.iter().zip(&theirs.dials).all(|(a, b)| a == b)
        })
}

fn byte_sum(data: &[u8]) -> u8 {
    data.iter().fold(0, |sum, &byte| sum.wrapping_add(byte))
}
