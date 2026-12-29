//! The message format spoken by Positive Grid Spark amps.
//!
//! A message is a SysEx-like chunk: a six byte header, a payload packed into
//! 7-bit bytes, and a trailer. Chunks are wrapped in a block with a 16 byte
//! header. The Spark 2 sometimes sends chunks without the block.

#![no_std]

use core::num::NonZeroU8;

use heapless::{String, Vec};

const BLOCK_MAGIC: [u8; 4] = [0x01, 0xFE, 0x00, 0x00];
const TO_SPARK: [u8; 2] = [0x53, 0xFE];
const FROM_SPARK: [u8; 2] = [0x41, 0xFF];
const BLOCK_HEADER_LEN: usize = 16;

const CHUNK_START: [u8; 2] = [0xF0, 0x01];
const CHUNK_HEADER_LEN: usize = 6;
const CHUNK_END: u8 = 0xF7;

/// Stands for settings that aren't stored as a preset.
const UNSAVED_PRESET: u8 = 0x7F;

const MAX_PAYLOAD_LEN: usize = 2;
/// The payload, plus one byte of high bits for every seven bytes.
const MAX_PACKED_LEN: usize = MAX_PAYLOAD_LEN + MAX_PAYLOAD_LEN.div_ceil(7);
const MAX_BLOCK_LEN: usize = BLOCK_HEADER_LEN + CHUNK_HEADER_LEN + MAX_PACKED_LEN + 1;

/// An encoded command, ready to be written to the amp.
pub type Block = Vec<u8, MAX_BLOCK_LEN>;

pub type AmpName = String<32>;

/// A message from us to the amp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    GetAmpName,
    /// Ask which preset the amp is on.
    GetHardwarePreset,
    /// Switch to a preset stored on the amp, numbered from 1 as on its buttons.
    SetHardwarePreset(NonZeroU8),
}

/// A message from the amp to us.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    AmpName(AmpName),
    /// The preset that the amp is on, either because we asked or because it was
    /// changed on the amp. `None` if its settings aren't those of a stored
    /// preset.
    HardwarePreset(Option<NonZeroU8>),
}

/// Encodes commands, giving each one the next sequence number.
#[derive(Default)]
pub struct Encoder {
    sequence: u8,
}

impl Encoder {
    pub fn encode(&mut self, command: Command) -> Block {
        let mut payload = Vec::<u8, MAX_PAYLOAD_LEN>::new();
        let opcode = match command {
            Command::GetAmpName => [0x02, 0x11],
            Command::GetHardwarePreset => [0x02, 0x10],
            Command::SetHardwarePreset(preset) => {
                extend(&mut payload, &[0x00, preset.get() - 1]);
                [0x01, 0x38]
            }
        };
        let packed = pack(&payload);
        let checksum = packed.iter().fold(0, |sum, byte| sum ^ byte);
        let len = BLOCK_HEADER_LEN + CHUNK_HEADER_LEN + packed.len() + 1;

        let mut block = Block::new();
        extend(&mut block, &BLOCK_MAGIC);
        extend(&mut block, &TO_SPARK);
        extend(&mut block, &[len as u8]);
        extend(&mut block, &[0; 9]);
        extend(&mut block, &CHUNK_START);
        extend(&mut block, &[self.sequence, checksum]);
        extend(&mut block, &opcode);
        extend(&mut block, &packed);
        extend(&mut block, &[CHUNK_END]);

        self.sequence = self.sequence.wrapping_add(1);
        block
    }
}

/// Decodes a notification from the amp. Returns `None` for messages that are
/// malformed, or that we don't know about.
pub fn decode(data: &[u8]) -> Option<Message> {
    let chunk = if data.starts_with(&BLOCK_MAGIC) {
        let (header, chunk) = data.split_at_checked(BLOCK_HEADER_LEN)?;
        if header[4..6] != FROM_SPARK {
            return None;
        }
        chunk
    } else {
        data
    };

    let (header, body) = chunk.split_at_checked(CHUNK_HEADER_LEN)?;
    if !header.starts_with(&CHUNK_START) {
        return None;
    }
    // Packed bytes are below 0x80, so this can only be the trailer.
    let packed = body.split(|&byte| byte == CHUNK_END).next()?;
    let mut payload = unpack(packed);

    match header[4..6] {
        [0x03, 0x11] => {
            // The length is sent twice: plain, then as a string type marker.
            let len = usize::from(payload.next()?);
            payload.next()?;
            let mut name = Vec::new();
            for _ in 0..len {
                name.push(payload.next()?).ok()?;
            }
            Some(Message::AmpName(String::from_utf8(name).ok()?))
        }
        [0x03, 0x10 | 0x38] => {
            let is_edited = payload.next()? != 0;
            let index = payload.next()?;
            let is_stored = !is_edited && index != UNSAVED_PRESET;
            let number = NonZeroU8::new(index.wrapping_add(1));
            Some(Message::HardwarePreset(number.filter(|_| is_stored)))
        }
        _ => None,
    }
}

/// Packs bytes into 7 bits. Each group of up to seven bytes is preceded by a
/// byte holding their high bits.
fn pack(data: &[u8]) -> Vec<u8, MAX_PACKED_LEN> {
    let mut packed = Vec::new();
    for group in data.chunks(7) {
        let high_bits = group
            .iter()
            .enumerate()
            .fold(0, |bits, (i, byte)| bits | (byte >> 7) << i);
        extend(&mut packed, &[high_bits]);
        for byte in group {
            extend(&mut packed, &[byte & 0x7F]);
        }
    }
    packed
}

/// The inverse of [`pack`].
fn unpack(packed: &[u8]) -> impl Iterator<Item = u8> {
    packed.chunks(8).flat_map(|group| {
        let high_bits = group[0];
        group[1..]
            .iter()
            .enumerate()
            .map(move |(i, byte)| byte | (high_bits >> i & 1) << 7)
    })
}

/// Buffers are sized by the constants above for the largest command.
fn extend<const N: usize>(buffer: &mut Vec<u8, N>, bytes: &[u8]) {
    buffer
        .extend_from_slice(bytes)
        .expect("buffer fits the largest command");
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;

    const BLOCK_HEADER: [u8; 16] = [
        0x01, 0xFE, 0x00, 0x00, 0x41, 0xFF, 0x21, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    // "Spark 2", which spans two 7-bit groups.
    const NAME_CHUNK: [u8; 18] = [
        0xF0, 0x01, 0x05, 0x00, 0x03, 0x11, // header
        0x02, 0x07, 0x27, b'S', b'p', b'a', b'r', b'k', // 0x27 | 0x80 is the marker
        0x00, b' ', b'2', 0xF7,
    ];

    fn preset(number: u8) -> Command {
        Command::SetHardwarePreset(NonZeroU8::new(number).unwrap())
    }

    fn spark_2() -> Option<Message> {
        Some(Message::AmpName("Spark 2".try_into().unwrap()))
    }

    #[test]
    fn encodes_commands() {
        let mut encoder = Encoder::default();
        assert_eq!(
            encoder.encode(Command::GetAmpName),
            [
                0x01, 0xFE, 0x00, 0x00, 0x53, 0xFE, 0x17, 0, 0, 0, 0, 0, 0, 0, 0, 0, // block
                0xF0, 0x01, 0x00, 0x00, 0x02, 0x11, 0xF7,
            ]
        );
        assert_eq!(
            encoder.encode(preset(4)),
            [
                0x01, 0xFE, 0x00, 0x00, 0x53, 0xFE, 0x1A, 0, 0, 0, 0, 0, 0, 0, 0, 0, // block
                0xF0, 0x01, 0x01, 0x03, 0x01, 0x38, 0x00, 0x00, 0x03, 0xF7,
            ]
        );
    }

    #[test]
    fn encodes_the_largest_preset_and_wraps_the_sequence() {
        let mut encoder = Encoder { sequence: 255 };
        let block = encoder.encode(preset(255));
        assert_eq!(block[18], 255);
        assert_eq!(block[22..], [0x02, 0x00, 0x7E, 0xF7]);
        assert_eq!(encoder.encode(Command::GetAmpName)[18], 0);
    }

    #[test]
    fn decodes_name_in_block() {
        assert_eq!(
            decode(&[&BLOCK_HEADER[..], &NAME_CHUNK].concat()),
            spark_2()
        );
    }

    #[test]
    fn decodes_name_in_bare_chunk() {
        assert_eq!(decode(&NAME_CHUNK), spark_2());
    }

    #[test]
    fn asks_for_the_preset() {
        let block = Encoder::default().encode(Command::GetHardwarePreset);
        assert_eq!(block[16..], [0xF0, 0x01, 0x00, 0x00, 0x02, 0x10, 0xF7]);
    }

    #[test]
    fn decodes_presets() {
        let decode = |subcommand, flag, index| {
            decode(&[
                0xF0, 0x01, 0x05, 0x00, 0x03, subcommand, 0x00, flag, index, 0xF7,
            ])
        };
        let preset = |number| Some(Message::HardwarePreset(NonZeroU8::new(number)));
        for subcommand in [0x10, 0x38] {
            assert_eq!(decode(subcommand, 0, 0), preset(1));
            assert_eq!(decode(subcommand, 0, 3), preset(4));
            // Not a stored preset.
            assert_eq!(decode(subcommand, 0, 0x7F), preset(0));
            assert_eq!(decode(subcommand, 1, 0), preset(0));
        }
    }

    #[test]
    fn rejects_truncated_messages() {
        let data = [&BLOCK_HEADER[..], &NAME_CHUNK].concat();
        // Losing only the trailer is harmless.
        for len in 0..data.len() - 1 {
            assert_eq!(decode(&data[..len]), None, "length {len}");
        }
    }

    #[test]
    fn rejects_other_messages() {
        let mut unknown = NAME_CHUNK;
        unknown[4] = 0x04;
        assert_eq!(decode(&unknown), None);

        let mut to_spark = [&BLOCK_HEADER[..], &NAME_CHUNK].concat();
        to_spark[4..6].copy_from_slice(&TO_SPARK);
        assert_eq!(decode(&to_spark), None);

        let mut too_long = NAME_CHUNK.to_vec();
        too_long[7] = 0x7F;
        too_long.splice(17..17, [0; 200]);
        assert_eq!(decode(&too_long), None);
    }

    #[test]
    fn unpacks_high_bits() {
        let data = [0xFF, 0x00, 0x80];
        assert_eq!(unpack(&[0b101, 0x7F, 0x00, 0x00]).collect::<Vec<_>>(), data);
    }
}
