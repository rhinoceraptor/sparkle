//! The message format spoken by Positive Grid Spark amps.
//!
//! A message is a SysEx-like chunk: a six byte header, a payload packed into
//! 7-bit bytes, and a trailer. Chunks are wrapped in blocks with a 16 byte
//! header, which may hold several of them, or only a part of one. The Spark 2
//! sends chunks without the block.

#![no_std]

mod decoder;
pub mod models;
mod pitch;
mod reader;
mod tone;
mod upload;

use core::num::NonZeroU8;

use heapless::{String, Vec};

pub use crate::decoder::{Decoder, Unknown};
pub use crate::pitch::Pitch;
pub use crate::tone::{Effect, ModelId, Tone, ToneName};
pub use crate::upload::Upload;

const BLOCK_MAGIC: [u8; 4] = [0x01, 0xFE, 0x00, 0x00];
const TO_SPARK: [u8; 2] = [0x53, 0xFE];
const BLOCK_HEADER_LEN: usize = 16;

const CHUNK_START: [u8; 2] = [0xF0, 0x01];
const CHUNK_HEADER_LEN: usize = 6;
const CHUNK_END: u8 = 0xF7;

/// The official app doesn't go higher. The Spark 2 repeats the number in its
/// reply, where it shouldn't look like the start or end of a chunk.
const MAX_SEQUENCE: u8 = 0x3F;

/// A tone is about 400 bytes, but may include a long description.
pub const MAX_TONE_LEN: usize = 1024;
/// Asks for the settings in use.
const CURRENT_TONE: [u8; 2] = [1, 0];
/// The subcommand for storing a tone.
pub const UPLOAD: u8 = 0x01;

/// The app pads the request for a tone to this size, so we do too.
const GET_TONE_LEN: usize = 32;

/// The largest is a part of a tone.
const MAX_PAYLOAD_LEN: usize = upload::MAX_PART_LEN;
/// The payload, plus one byte of high bits for every seven bytes.
const MAX_PACKED_LEN: usize = MAX_PAYLOAD_LEN + MAX_PAYLOAD_LEN.div_ceil(7);
const MAX_BLOCK_LEN: usize = BLOCK_HEADER_LEN + CHUNK_HEADER_LEN + MAX_PACKED_LEN + 1;

type Payload = Vec<u8, MAX_PAYLOAD_LEN>;

/// An encoded command, ready to be written to the amp.
pub type Block = Vec<u8, MAX_BLOCK_LEN>;

pub type AmpName = String<32>;

/// A message from us to the amp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    GetAmpName,
    GetFirmware,
    /// Ask which preset the amp is on.
    GetHardwarePreset,
    /// Ask for the settings in use.
    GetTone,
    /// Ask for the settings of a stored preset. The reply is the same as for
    /// the ones in use.
    GetStoredTone(NonZeroU8),
    /// Switch to a preset stored on the amp, numbered from 1 as on its buttons.
    SetHardwarePreset(NonZeroU8),
    /// Turn a model on or off.
    SwitchEffect {
        model: ModelId,
        is_on: bool,
    },
    /// Use another model instead of one that's in use.
    ReplaceModel {
        from: ModelId,
        to: ModelId,
    },
    /// Turn a dial. The amp doesn't reply to this.
    TurnDial {
        model: ModelId,
        number: u8,
        /// In percent.
        value: u8,
    },
    /// See [`Tone::reverb_type`]. The amp doesn't reply to this.
    SetReverbType(u8),
    /// Turn the tuner on or off. The Spark 40 may not have this.
    SwitchTuner(bool),
}

/// A message from the amp to us.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(clippy::large_enum_variant, reason = "there's no heap")]
pub enum Message {
    AmpName(AmpName),
    /// One byte for each part of the version, so that they can be compared.
    Firmware(u32),
    /// The preset that the amp is on, either because we asked or because it was
    /// changed on the amp. `None` if its settings aren't those of a stored
    /// preset.
    HardwarePreset(Option<NonZeroU8>),
    Tone(Tone),
    /// An effect was turned on or off on the amp.
    EffectSwitched {
        model: ModelId,
        is_on: bool,
    },
    /// A dial was turned on the amp.
    DialTurned {
        model: ModelId,
        number: u8,
        /// In percent.
        value: u8,
    },
    /// Another model was selected on the amp.
    ModelReplaced {
        from: ModelId,
        to: ModelId,
    },
    /// What the tuner hears, or `None` if there's no signal. While the tuner is
    /// on, there are about 16 of these per second.
    Tuner(Option<Pitch>),
    /// The tuner was turned on or off on the amp.
    TunerSwitched(bool),
    /// The amp did what a command with this subcommand asked for.
    Done {
        subcommand: u8,
    },
}

impl Command {
    fn opcode(&self) -> [u8; 2] {
        match self {
            Self::GetAmpName => [0x02, 0x11],
            Self::GetFirmware => [0x02, 0x2F],
            Self::GetHardwarePreset => [0x02, 0x10],
            Self::GetTone | Self::GetStoredTone(_) => [0x02, 0x01],
            Self::SetHardwarePreset(_) => [0x01, 0x38],
            Self::SwitchEffect { .. } => [0x01, 0x15],
            Self::ReplaceModel { .. } => [0x01, 0x06],
            Self::TurnDial { .. } | Self::SetReverbType(_) => [0x01, 0x04],
            Self::SwitchTuner(_) => [0x01, 0x65],
        }
    }

    fn payload(&self) -> Payload {
        let mut payload = Payload::new();
        match self {
            Self::GetAmpName | Self::GetFirmware | Self::GetHardwarePreset => {}
            Self::GetTone => extend_get_tone(&mut payload, CURRENT_TONE),
            Self::GetStoredTone(preset) => extend_get_tone(&mut payload, [0, preset.get() - 1]),
            Self::SetHardwarePreset(preset) => extend(&mut payload, &[0x00, preset.get() - 1]),
            // The zeros at the end select the first signal chain. Only the
            // Spark LIVE has another.
            Self::SwitchEffect { model, is_on } => {
                extend_string(&mut payload, model);
                extend(&mut payload, &[encode_bool(*is_on), 0]);
            }
            Self::ReplaceModel { from, to } => {
                extend_string(&mut payload, from);
                extend_string(&mut payload, to);
                extend(&mut payload, &[0]);
            }
            Self::TurnDial {
                model,
                number,
                value,
            } => extend_parameter(&mut payload, model, *number, f32::from(*value) / 100.0),
            Self::SwitchTuner(is_on) => extend(&mut payload, &[encode_bool(*is_on)]),
            Self::SetReverbType(number) => {
                let value = f32::from(*number) / 10.0;
                let parameter = tone::REVERB_TYPE_PARAMETER;
                extend_parameter(&mut payload, models::REVERB, parameter, value);
            }
        }
        payload
    }

    /// Whether the amp replies to this.
    pub fn has_reply(&self) -> bool {
        !matches!(self, Self::TurnDial { .. } | Self::SetReverbType(_))
    }

    /// Whether this makes an earlier command pointless, as it turns the same
    /// dial.
    pub fn supersedes(&self, earlier: &Self) -> bool {
        let dial = |command: &Self| match command {
            Self::TurnDial { model, number, .. } => Some((model.clone(), *number)),
            _ => None,
        };
        dial(self).is_some_and(|ours| dial(earlier) == Some(ours))
    }

    /// Whether this is the reply that we're waiting for after this command.
    pub fn is_answered_by(&self, message: &Message) -> bool {
        match (self, message) {
            (Self::GetAmpName, Message::AmpName(_))
            | (Self::GetFirmware, Message::Firmware(_))
            | (Self::GetHardwarePreset, Message::HardwarePreset(_))
            | (Self::GetTone | Self::GetStoredTone(_), Message::Tone(_)) => true,
            (_, Message::Done { subcommand }) => self.opcode() == [0x01, *subcommand],
            _ => false,
        }
    }
}

/// Encodes commands, giving each one the next sequence number.
#[derive(Default)]
pub struct Encoder {
    sequence: u8,
}

impl Encoder {
    pub fn encode(&mut self, command: &Command) -> Block {
        self.encode_chunk(command.opcode(), &command.payload())
    }

    /// Encodes a part of a tone, if there are that many. The amp replies to each
    /// with a [`Message::Done`] for [`UPLOAD`].
    pub fn encode_part(&mut self, upload: &Upload, index: usize) -> Option<Block> {
        let payload = upload.part(index)?;
        if index > 0 && !upload.counts_parts {
            // Use the last number again.
            self.sequence = self.sequence.checked_sub(1).unwrap_or(MAX_SEQUENCE);
        }
        Some(self.encode_chunk([0x01, UPLOAD], &payload))
    }

    fn encode_chunk(&mut self, opcode: [u8; 2], payload: &Payload) -> Block {
        let packed = pack(payload);
        let len = BLOCK_HEADER_LEN + CHUNK_HEADER_LEN + packed.len() + 1;

        let mut block = Block::new();
        extend(&mut block, &BLOCK_MAGIC);
        extend(&mut block, &TO_SPARK);
        extend(&mut block, &[len as u8]);
        extend(&mut block, &[0; 9]);
        extend(&mut block, &CHUNK_START);
        extend(&mut block, &[self.sequence, checksum(&packed)]);
        extend(&mut block, &opcode);
        extend(&mut block, &packed);
        extend(&mut block, &[CHUNK_END]);

        self.sequence = (self.sequence + 1) % (MAX_SEQUENCE + 1);
        block
    }
}

fn checksum(packed: &[u8]) -> u8 {
    packed.iter().fold(0, |sum, byte| sum ^ byte)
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

/// Adds the length, then the string in the MessagePack format, which has it
/// once more. Model names are short enough for the format's shortest form.
fn extend_string(payload: &mut Payload, string: &str) {
    let len = string.len() as u8;
    extend(payload, &[len, 0xA0 | len]);
    extend(payload, string.as_bytes());
}

fn encode_bool(value: bool) -> u8 {
    if value { 0xC3 } else { 0xC2 }
}

fn extend_get_tone(payload: &mut Payload, which: [u8; 2]) {
    extend(payload, &which);
    extend(payload, &[0; GET_TONE_LEN - 2]);
}

/// Adds what sets a parameter of a model. The zero is the signal chain again.
fn extend_parameter(payload: &mut Payload, model: &str, number: u8, value: f32) {
    extend_string(payload, model);
    extend(payload, &[number, 0xCA]);
    extend(payload, &value.to_be_bytes());
    extend(payload, &[0]);
}

/// Buffers are sized by the constants above for the largest command.
fn extend<const N: usize>(buffer: &mut Vec<u8, N>, bytes: &[u8]) {
    buffer
        .extend_from_slice(bytes)
        .expect("buffer fits the largest command");
}

#[cfg(test)]
mod tests;
