//! Finds the messages in what an amp sends.

use core::mem;

use heapless::Vec;

use crate::pitch::Pitch;
use crate::reader::Reader;
use crate::tone::{Tone, percent, shorten};
use crate::{
    BLOCK_HEADER_LEN, CHUNK_END, CHUNK_HEADER_LEN, CHUNK_START, MAX_TONE_LEN, Message, UPLOAD,
    checksum,
};

/// Room for the largest block that amps send.
const MAX_CHUNK_LEN: usize = 256;

const UNSAVED_PRESET: u8 = 0x7F;

/// A chunk that couldn't be decoded, or that we don't know about.
pub type Unknown = Vec<u8, MAX_CHUNK_LEN>;

/// Decodes the notifications from an amp. One of them can hold several chunks,
/// or only a part of one. Tones are in turn split over several chunks.
#[derive(Default)]
pub struct Decoder {
    /// The previous byte, as block headers are recognised by their first two.
    previous: u8,
    /// How much of a block header is left. Those can come in the middle of a
    /// chunk.
    header_left: usize,
    /// The chunk so far, or empty if we're not in one.
    chunk: Vec<u8, MAX_CHUNK_LEN>,
    /// The tone so far.
    tone: Vec<u8, MAX_TONE_LEN>,
    /// How many parts of the tone there have been.
    tone_parts: u8,
}

impl Decoder {
    /// Takes the next byte. Returns a message if that completes one, or the
    /// chunk if it isn't one that we know.
    pub fn push(&mut self, byte: u8) -> Option<Result<Message, Unknown>> {
        let previous = mem::replace(&mut self.previous, byte);
        if self.header_left > 0 {
            self.header_left -= 1;
            return None;
        }
        // Chunks never contain 0xFE.
        if (previous, byte) == (0x01, 0xFE) {
            // The first byte looked like a part of the chunk.
            self.chunk.pop();
            self.header_left = BLOCK_HEADER_LEN - 2;
            return None;
        }

        // Payload bytes are below 0x80, but we can't be sure of the header's.
        let in_header = (1..CHUNK_HEADER_LEN).contains(&self.chunk.len());
        if byte == CHUNK_START[0] && !in_header {
            self.chunk.clear();
        } else if self.chunk.is_empty() {
            return None;
        }
        if self.chunk.push(byte).is_err() {
            self.chunk.clear();
            return None;
        }
        if byte != CHUNK_END || in_header {
            return None;
        }

        let chunk = mem::take(&mut self.chunk);
        match self.decode(&chunk) {
            Some(Decoded::Message(message)) => Some(Ok(message)),
            Some(Decoded::PartOfTone) => None,
            None => Some(Err(chunk)),
        }
    }

    /// The last tone, the way that the amp sent it. This is complete after a
    /// [`Message::Tone`], until the next one starts.
    pub fn tone(&self) -> &[u8] {
        &self.tone
    }

    fn decode(&mut self, chunk: &[u8]) -> Option<Decoded> {
        let (header, body) = chunk.split_at_checked(CHUNK_HEADER_LEN)?;
        let packed = body.strip_suffix(&[CHUNK_END])?;
        // Fails if a part was lost on the way.
        if !header.starts_with(&CHUNK_START) || header[3] != checksum(packed) {
            return None;
        }
        let payload: Vec<u8, MAX_CHUNK_LEN> = unpack(packed).collect();
        let mut reader = Reader::new(&payload);

        let message = match [header[4], header[5]] {
            [0x03, 0x01] => return self.decode_tone(&payload),
            [0x03, 0x06] => Message::ModelReplaced {
                from: shorten(reader.prefixed_string()?),
                to: shorten(reader.prefixed_string()?),
            },
            [0x03, 0x10 | 0x38] => {
                let is_edited = reader.byte()? != 0;
                let index = reader.byte()?;
                let is_stored = !is_edited && index != UNSAVED_PRESET;
                let number = core::num::NonZeroU8::new(index.wrapping_add(1));
                Message::HardwarePreset(number.filter(|_| is_stored))
            }
            [0x03, 0x11] => Message::AmpName(shorten(reader.prefixed_string()?)),
            [0x03, 0x15] => Message::EffectSwitched {
                model: shorten(reader.prefixed_string()?),
                is_on: reader.bool()?,
            },
            [0x03, 0x2F] => Message::Firmware(reader.u32()?),
            [0x03, 0x37] => Message::DialTurned {
                model: shorten(reader.prefixed_string()?),
                number: reader.byte()?,
                value: percent(reader.float()?),
            },
            [0x03, 0x64] => {
                let note = reader.byte()?;
                Message::Tuner(Pitch::new(note, reader.float()?))
            }
            [0x03, 0x65] => Message::TunerSwitched(reader.bool()?),
            // The second is a Spark 2's reply to a part of a tone.
            [0x04, subcommand] | [0x05, subcommand @ UPLOAD] => Message::Done { subcommand },
            _ => return None,
        };
        Some(Decoded::Message(message))
    }

    fn decode_tone(&mut self, payload: &[u8]) -> Option<Decoded> {
        let ([parts, index, len], data) = payload.split_first_chunk()?;
        if *index == 0 {
            self.tone.clear();
            self.tone_parts = 0;
        }
        if *index != self.tone_parts || usize::from(*len) != data.len() {
            return None;
        }
        self.tone.extend_from_slice(data).ok()?;
        self.tone_parts += 1;
        if self.tone_parts < *parts {
            return Some(Decoded::PartOfTone);
        }
        Tone::parse(&self.tone).map(|tone| Decoded::Message(Message::Tone(tone)))
    }
}

#[expect(
    clippy::large_enum_variant,
    reason = "it's short-lived, and there's no heap"
)]
enum Decoded {
    Message(Message),
    PartOfTone,
}

/// The inverse of [`crate::pack`].
fn unpack(packed: &[u8]) -> impl Iterator<Item = u8> {
    packed.chunks(8).flat_map(|group| {
        let high_bits = group[0];
        group[1..]
            .iter()
            .enumerate()
            .map(move |(i, byte)| byte | (high_bits >> i & 1) << 7)
    })
}
