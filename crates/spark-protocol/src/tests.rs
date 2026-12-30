extern crate std;

use std::string::String;
use std::vec::Vec;

use super::models::{REVERB_TYPES, Slot};
use super::*;

const SPARK_2_TONE: &str = include_str!("../testdata/spark-2-tone.hex");
const SPARK_40_TONE: &str = include_str!("../testdata/spark-40-tone.hex");
/// What the app sends to store a tone.
const SPARK_2_UPLOAD: &str = include_str!("../testdata/spark-2-upload.hex");

/// A Spark 40's reply when it was asked for the name and preset at once.
const NAME_AND_PRESET: [u8; 45] = [
    0x01, 0xFE, 0x00, 0x00, 0x41, 0xFF, 0x2D, 0, 0, 0, 0, 0, 0, 0, 0, 0, // block
    0xF0, 0x01, 0x00, 0x5D, 0x03, 0x11, 0x02, 0x08, 0x28, b'S', b'p', b'a', b'r', b'k', 0x00, b' ',
    b'4', b'0', 0xF7, // name
    0xF0, 0x01, 0x01, 0x00, 0x03, 0x10, 0x00, 0x00, 0x00, 0xF7, // preset
];

fn decode(data: &[u8]) -> Vec<Result<Message, Unknown>> {
    let mut decoder = Decoder::default();
    data.iter().filter_map(|&byte| decoder.push(byte)).collect()
}

/// Reads captured notifications, one per line.
fn capture(hex: &str) -> Vec<u8> {
    hex.split_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect()
}

fn chunk(opcode: [u8; 2], payload: &[u8]) -> Vec<u8> {
    let packed = pack(payload);
    let mut chunk = Vec::from([0xF0, 0x01, 0x05, checksum(&packed), opcode[0], opcode[1]]);
    chunk.extend_from_slice(&packed);
    chunk.push(CHUNK_END);
    chunk
}

/// The part of a command after the block header.
fn encode_chunk(sequence: u8, command: &Command) -> Vec<u8> {
    let block = Encoder { sequence }.encode(command);
    assert_eq!(usize::from(block[6]), block.len());
    block[BLOCK_HEADER_LEN..].to_vec()
}

fn id(id: &str) -> ModelId {
    id.try_into().unwrap()
}

fn preset(number: u8) -> NonZeroU8 {
    NonZeroU8::new(number).unwrap()
}

fn spark_40() -> Message {
    Message::AmpName("Spark 40".try_into().unwrap())
}

fn effects(tone: &Tone) -> Vec<(&str, bool)> {
    tone.effects
        .iter()
        .map(|effect| (effect.model.as_str(), effect.is_on))
        .collect()
}

#[test]
fn encodes_commands() {
    let mut encoder = Encoder::default();
    assert_eq!(
        encoder.encode(&Command::GetAmpName),
        [
            0x01, 0xFE, 0x00, 0x00, 0x53, 0xFE, 0x17, 0, 0, 0, 0, 0, 0, 0, 0, 0, // block
            0xF0, 0x01, 0x00, 0x00, 0x02, 0x11, 0xF7,
        ]
    );
    assert_eq!(
        encoder.encode(&Command::SetHardwarePreset(preset(4))),
        [
            0x01, 0xFE, 0x00, 0x00, 0x53, 0xFE, 0x1A, 0, 0, 0, 0, 0, 0, 0, 0, 0, // block
            0xF0, 0x01, 0x01, 0x03, 0x01, 0x38, 0x00, 0x00, 0x03, 0xF7,
        ]
    );
}

#[test]
fn encodes_high_bits() {
    let chunk = encode_chunk(0, &Command::SetHardwarePreset(preset(255)));
    assert_eq!(chunk[6..], [0x02, 0x00, 0x7E, 0xF7]);
}

#[test]
fn wraps_the_sequence() {
    let mut encoder = Encoder {
        sequence: MAX_SEQUENCE,
    };
    assert_eq!(encoder.encode(&Command::GetAmpName)[18], MAX_SEQUENCE);
    assert_eq!(encoder.encode(&Command::GetAmpName)[18], 0);
}

/// Compares these with what the official app sends to a Spark 2.
#[test]
fn encodes_like_the_app() {
    let switch = Command::SwitchEffect {
        model: id("GK800"),
        is_on: false,
    };
    assert_eq!(
        encode_chunk(0x1A, &switch),
        capture("f0 01 1a 55 01 15 02 05 25 47 4b 38 30 30 01 42 00 f7")
    );
    let replace = Command::ReplaceModel {
        from: id("GK800"),
        to: id("Sunny3000"),
    };
    assert_eq!(
        encode_chunk(0x1C, &replace),
        capture(
            "f0 01 1c 68 01 06 02 05 25 47 4b 38 30 30 02 09 29 53 75 6e 6e 79 00 33 30 30 30 00 f7"
        )
    );
    let mut get_tone = capture("f0 01 0b 01 02 01 00 01");
    get_tone.extend([0; 35]);
    get_tone.push(0xF7);
    assert_eq!(encode_chunk(0x0B, &Command::GetTone), get_tone);
}

#[test]
fn encodes_the_reverb_type() {
    let chunk = encode_chunk(0, &Command::SetReverbType(5));
    // The string, the parameter, 0.5 and the signal chain.
    let mut payload = Vec::from([11, 0xAB]);
    payload.extend_from_slice(b"bias.reverb");
    payload.extend([6, 0xCA, 0x3F, 0x00, 0x00, 0x00, 0]);
    assert_eq!(chunk[4..6], [0x01, 0x04]);
    assert_eq!(chunk[6..chunk.len() - 1], pack(&payload)[..]);
}

#[test]
fn encodes_the_longest_names() {
    let longest = id(&"M".repeat(24));
    let command = Command::ReplaceModel {
        from: longest.clone(),
        to: longest,
    };
    assert!(Encoder::default().encode(&command).len() < MAX_BLOCK_LEN);
}

#[test]
fn decodes_several_chunks_in_a_block() {
    let preset = Message::HardwarePreset(NonZeroU8::new(1));
    assert_eq!(
        decode(&NAME_AND_PRESET),
        [Ok(spark_40()), Ok(preset.clone())]
    );

    // An unknown message doesn't hide the ones after it.
    let mut unknown = NAME_AND_PRESET;
    unknown[20] = 0x05;
    let chunk = Unknown::from_slice(&unknown[16..35]).unwrap();
    assert_eq!(decode(&unknown), [Err(chunk), Ok(preset)]);
}

#[test]
fn decodes_chunks_without_a_block() {
    let name = Message::AmpName("Spark 2".try_into().unwrap());
    let data = capture("f0 01 0e 6b 03 11 02 07 27 53 70 61 72 6b 00 20 32 f7");
    assert_eq!(decode(&data), [Ok(name)]);
}

#[test]
fn decodes_presets() {
    let decode = |subcommand, flag, index| decode(&chunk([0x03, subcommand], &[flag, index]));
    let preset = |number| [Ok(Message::HardwarePreset(NonZeroU8::new(number)))];
    for subcommand in [0x10, 0x38] {
        assert_eq!(decode(subcommand, 0, 0), preset(1));
        assert_eq!(decode(subcommand, 0, 3), preset(4));
        // Not a stored preset.
        assert_eq!(decode(subcommand, 0, 0x7F), preset(0));
        assert_eq!(decode(subcommand, 1, 0), preset(0));
    }
}

#[test]
fn decodes_the_firmware() {
    let data = capture("f0 01 0f 10 03 2f 11 4e 02 07 02 48 f7");
    assert_eq!(decode(&data), [Ok(Message::Firmware(0x0207_02C8))]);
}

#[test]
fn decodes_changes_made_on_the_amp() {
    let switched = chunk([0x03, 0x15], b"\x05\xA5Twist\xC2");
    let model = id("Twist");
    let is_on = false;
    assert_eq!(
        decode(&switched),
        [Ok(Message::EffectSwitched { model, is_on })]
    );
    let replaced = chunk([0x03, 0x06], b"\x04\xA4Twin\x05\xA5Plexi\x00");
    let (from, to) = (id("Twin"), id("Plexi"));
    assert_eq!(decode(&replaced), [Ok(Message::ModelReplaced { from, to })]);
}

#[test]
fn matches_replies_to_commands() {
    let done = capture("f0 01 1a 00 04 15 f7");
    let done = decode(&done).remove(0).unwrap();
    let switch = Command::SwitchEffect {
        model: id("GK800"),
        is_on: false,
    };
    assert!(switch.is_answered_by(&done));
    assert!(!Command::SetHardwarePreset(preset(1)).is_answered_by(&done));
    assert!(!Command::GetAmpName.is_answered_by(&done));
    assert!(Command::GetAmpName.is_answered_by(&spark_40()));
    assert!(!Command::GetTone.is_answered_by(&spark_40()));
}

#[test]
fn decodes_a_tone_from_a_spark_2() {
    let messages = decode(&capture(SPARK_2_TONE));
    let [Ok(Message::Tone(tone))] = &messages[..] else {
        panic!("{messages:?}");
    };
    assert_eq!(tone.name, "Clean Rich Reverb");
    assert_eq!(
        effects(tone),
        [
            ("bias.noisegate", true),
            ("Compressor", false),
            ("Booster", true),
            ("GK800", true),
            ("GuitarEQ6", true),
            ("DelayRe201", false),
            ("bias.reverb", false),
        ]
    );
    assert_eq!(REVERB_TYPES[usize::from(tone.reverb_type)], "Plate Long");
}

#[test]
fn decodes_a_tone_from_a_spark_40() {
    let messages = decode(&capture(SPARK_40_TONE));
    let [Ok(Message::Tone(tone))] = &messages[..] else {
        panic!("{messages:?}");
    };
    assert_eq!(tone.name, "1-Clean");
    assert_eq!(
        effects(tone),
        [
            ("bias.noisegate", true),
            ("Compressor", true),
            ("Booster", true),
            ("Twin", true),
            ("ChorusAnalog", false),
            ("DelayMono", true),
            ("bias.reverb", true),
        ]
    );
}

#[test]
fn notices_missing_parts_of_a_tone() {
    let data = capture(SPARK_2_TONE);
    let chunks: Vec<&[u8]> = data.split_inclusive(|&byte| byte == CHUNK_END).collect();
    for lost in 0..chunks.len() {
        let mut received = chunks.clone();
        received.remove(lost);
        let mut data = received.concat();
        let is_tone = |message: &_| matches!(message, Ok(Message::Tone(_)));
        assert!(!decode(&data).iter().any(is_tone), "part {lost}");
        // The next one is fine again.
        data.extend(chunks.concat());
        assert_eq!(
            decode(&data).iter().filter(|m| is_tone(m)).count(),
            1,
            "part {lost}"
        );
    }
}

#[test]
fn recovers_after_truncated_chunks() {
    for len in 0..NAME_AND_PRESET.len() {
        let mut data = NAME_AND_PRESET[..len].to_vec();
        // One that's cut off in its header can take the next one with it.
        data.extend(NAME_AND_PRESET);
        data.extend(NAME_AND_PRESET);
        let messages = decode(&data);
        assert_eq!(messages[messages.len() - 2], Ok(spark_40()), "length {len}");
    }
}

#[test]
fn rejects_damaged_chunks() {
    let mut damaged = NAME_AND_PRESET;
    damaged[25] ^= 1;
    assert!(decode(&damaged)[0].is_err());
}

#[test]
fn ignores_chunks_that_are_too_long() {
    let mut data = Vec::from([0xF0, 0x01, 0x00, 0x00, 0x03, 0x11]);
    data.extend([0; 1000]);
    data.push(CHUNK_END);
    data.extend(NAME_AND_PRESET);
    assert_eq!(decode(&data)[0], Ok(spark_40()));
}

#[test]
fn changes_tones() {
    let Ok(Message::Tone(mut tone)) = decode(&capture(SPARK_2_TONE)).remove(0) else {
        panic!();
    };
    tone.replace("GK800", &id("Twin"));
    tone.switch("Twin", false);
    // It isn't in use any more.
    tone.switch("GK800", true);
    let amp = tone.effect(Slot::Amp);
    assert_eq!((amp.model.as_str(), amp.is_on), ("Twin", false));
}

#[test]
fn offers_only_models_that_the_amp_has() {
    let has = |slot: Slot, firmware, id| slot.models(firmware).any(|model| model.id == id);
    for firmware in [None, Some(0x0102_0325), Some(0x0103_FFFF)] {
        assert!(has(Slot::Amp, firmware, "Twin"));
        assert!(!has(Slot::Amp, firmware, "6505Plus"));
    }
    for firmware in [Some(0x0104_0000), Some(0x0207_02C8)] {
        assert!(has(Slot::Amp, firmware, "6505Plus"));
    }
}

#[test]
fn names_models() {
    assert_eq!(Slot::Amp.model_name("Twin"), "Black Duo");
    assert_eq!(Slot::Amp.model_name("JH.JTM45"), "JH.JTM45");
    let mut ids = Vec::<String>::new();
    for slot in Slot::ALL {
        for model in slot.models(Some(u32::MAX)) {
            assert!(model.id.len() <= ModelId::new().capacity());
            assert!(!ids.iter().any(|id| id == model.id), "{}", model.id);
            ids.push(model.id.into());
        }
    }
}

#[test]
fn turns_dials_like_the_app() {
    let turn = Command::TurnDial {
        model: id("GK800"),
        number: 3,
        value: 50,
    };
    // The app's has another value.
    let expected = capture("02 05 25 47 4b 38 30 30 02 03 4a 3f 00 00 00 00");
    let chunk = encode_chunk(0, &turn);
    assert_eq!(chunk[4..6], [0x01, 0x04]);
    assert_eq!(chunk[6..chunk.len() - 1], expected);
}

#[test]
fn only_the_same_dial_supersedes() {
    let turn = |model, number, value| Command::TurnDial {
        model: id(model),
        number,
        value,
    };
    assert!(turn("Twin", 1, 20).supersedes(&turn("Twin", 1, 10)));
    assert!(!turn("Twin", 1, 20).supersedes(&turn("Twin", 2, 10)));
    assert!(!turn("Twin", 1, 20).supersedes(&turn("Plexi", 1, 10)));
    assert!(!Command::GetTone.supersedes(&Command::GetTone));
}

#[test]
fn decodes_dials_turned_on_the_amp() {
    // A Spark 2 splits this over two notifications.
    let data = capture("f0 01 41 3c 03 37 02 05 25 47 4b 38 30 30 22 00 4a 3e 78 7c 78 00 f7");
    let turned = Message::DialTurned {
        model: id("GK800"),
        number: 0,
        value: 24,
    };
    assert_eq!(decode(&data), [Ok(turned)]);
}

fn decode_tone(hex: &str) -> (Tone, Vec<u8>) {
    let mut decoder = Decoder::default();
    for byte in capture(hex) {
        if let Some(Ok(Message::Tone(tone))) = decoder.push(byte) {
            return (tone, decoder.tone().to_vec());
        }
    }
    panic!("no tone");
}

#[test]
fn reads_dials() {
    let (mut tone, _) = decode_tone(SPARK_40_TONE);
    for slot in Slot::ALL {
        let effect = tone.effect(slot);
        let dials = slot.dials(&effect.model).unwrap();
        assert!(dials.len() <= effect.dials.len(), "{}", effect.model);
    }
    tone.turn("Twin", 1, 70);
    assert_eq!(tone.effect(Slot::Amp).dials[1], 70);
    // Its settings aren't known yet.
    tone.replace("Twin", &id("Plexi"));
    assert!(tone.effect(Slot::Amp).dials.is_empty());
    tone.turn("Plexi", 1, 70);
    tone.turn(models::REVERB, 6, 30);
    assert_eq!(tone.reverb_type, 3);
}

/// The tone in what the app sent, as if the amp had it in use.
fn uploaded_tone() -> Vec<u8> {
    let data = capture(SPARK_2_UPLOAD);
    let parts = data.split(|&byte| byte == CHUNK_END);
    let mut tone = Vec::new();
    for part in parts.filter(|part| !part.is_empty()) {
        let packed = &part[BLOCK_HEADER_LEN + CHUNK_HEADER_LEN..];
        for group in packed.chunks(8) {
            let bits = group[0];
            let bytes = group[1..].iter().enumerate();
            tone.extend(bytes.map(|(i, byte)| byte | (bits >> i & 1) << 7));
        }
        let len = usize::from(tone[tone.len() - (group_len(packed) - 1)]);
        let start = tone.len() - len;
        tone.drain(start - 3..start);
    }
    tone[0] = 1;
    tone
}

/// How many bytes there are in a packed part, after the count.
fn group_len(packed: &[u8]) -> usize {
    packed.len() - packed.len().div_ceil(8) - 1
}

fn encode_parts(upload: &Upload, sequence: u8) -> Vec<Block> {
    let mut encoder = Encoder { sequence };
    (0..)
        .map_while(|index| encoder.encode_part(upload, index))
        .collect()
}

#[test]
fn stores_tones_like_the_app() {
    let mut tone = uploaded_tone();
    let upload = Upload::new(&tone, preset(1), 0x0207_02C8).unwrap();
    let parts = encode_parts(&upload, 0x2C);
    assert_eq!(parts.concat(), capture(SPARK_2_UPLOAD));

    // Without the gains, these are added.
    let sum = tone.pop().unwrap();
    let gains: u8 = tone
        .drain(tone.len() - 10..)
        .fold(0, |sum, byte| sum.wrapping_add(byte));
    tone.push(sum.wrapping_sub(gains));
    let upload = Upload::new(&tone, preset(1), 0x0207_02C8).unwrap();
    assert_eq!(encode_parts(&upload, 0x2C).concat(), parts.concat());
}

#[test]
fn stores_tones_on_a_spark_40() {
    let (_, tone) = decode_tone(SPARK_40_TONE);
    let upload = Upload::new(&tone, preset(3), 0x0102_0325).unwrap();
    let parts = encode_parts(&upload, MAX_SEQUENCE);
    let sequences: Vec<_> = parts.iter().map(|part| part[18]).collect();
    assert_eq!(sequences, [MAX_SEQUENCE, 0, 1]);
    // It's unchanged, except for where it goes.
    assert_eq!(upload.part(0).unwrap()[..5], [3, 0, 128, 0, 2]);
    let sent: Vec<u8> = (0..3)
        .flat_map(|index| upload.part(index).unwrap()[3..].to_vec())
        .collect();
    assert_eq!(sent[2..], tone[2..]);
}

#[test]
fn recognises_the_stored_tone() {
    let (_, tone) = decode_tone(SPARK_40_TONE);
    let upload = Upload::new(&tone, preset(3), 0x0102_0325).unwrap();
    assert!(upload.is_same(&tone));
    let (_, other) = decode_tone(SPARK_2_TONE);
    assert!(!upload.is_same(&other));
}

#[test]
fn does_not_store_damaged_tones() {
    let (_, mut tone) = decode_tone(SPARK_40_TONE);
    tone[60] ^= 1;
    assert!(Upload::new(&tone, preset(1), 0x0102_0325).is_none());
    assert!(Upload::new(&[], preset(1), 0x0102_0325).is_none());
}

#[test]
fn matches_replies_to_parts() {
    // From a Spark 2 and a Spark 40.
    for command in ["05", "04"] {
        let data = capture(&std::format!("f0 01 2c 00 {command} 01 f7"));
        assert_eq!(decode(&data), [Ok(Message::Done { subcommand: UPLOAD })]);
    }
}

#[test]
fn switches_the_tuner_like_the_app() {
    let on = encode_chunk(1, &Command::SwitchTuner(true));
    assert_eq!(on, capture("f0 01 01 42 01 65 01 43 f7"));
    let off = encode_chunk(2, &Command::SwitchTuner(false));
    assert_eq!(off, capture("f0 01 02 43 01 65 01 42 f7"));
    let done = decode(&capture("f0 01 01 00 04 65 f7")).remove(0).unwrap();
    assert!(Command::SwitchTuner(true).is_answered_by(&done));
}

#[test]
fn decodes_the_tuner() {
    let data = capture(include_str!("../testdata/spark-2-tuner.hex"));
    let messages = decode(&data);
    let pitches: Vec<_> = messages
        .iter()
        .map(|message| match message {
            Ok(Message::Tuner(pitch)) => *pitch,
            _ => panic!("{message:?}"),
        })
        .collect();
    // Nobody was playing yet.
    assert!(pitches[..11].iter().all(Option::is_none));
    // Then there's a D that's a little high, and a G.
    let d = Some(Pitch { note: 2, cents: 13 });
    let g = Some(Pitch { note: 7, cents: 4 });
    assert!(pitches.contains(&d) && pitches.contains(&g), "{pitches:?}");
    assert!(pitches[11..].iter().all(Option::is_some));

    let switched = decode(&chunk([0x03, 0x65], &[0xC3]));
    assert_eq!(switched, [Ok(Message::TunerSwitched(true))]);
}
