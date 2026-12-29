//! The amps and effects that can be selected, and what the Spark app calls
//! them.
//!
//! This comes from the Ignitron, 0xSpark40 and PGSparkLite projects. Amps don't tell which
//! models they have. These are the ones that all of them should: it leaves out
//! those that are sold separately, and those that only newer amps have.

/// The only model for its slot, with several types.
pub const REVERB: &str = "bias.reverb";

/// The types of [`REVERB`].
pub const REVERB_TYPES: [&str; 9] = [
    "Room Studio A",
    "Room Studio B",
    "Chamber",
    "Hall Natural",
    "Hall Medium",
    "Hall Ambient",
    "Plate Short",
    "Plate Rich",
    "Plate Long",
];

/// A place in the signal chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Gate,
    Compressor,
    Drive,
    Amp,
    Modulation,
    Delay,
    Reverb,
}

/// Something that can be set on a model. Its place in the list is its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dial {
    Knob(&'static str),
    /// This is only ever 0 or 100 percent.
    Switch(&'static str),
}

use Dial::{Knob, Switch};

pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    dials: &'static [Dial],
    /// The first firmware that has it. Selecting a model that an amp doesn't
    /// have is said to be able to crash it.
    since: u32,
}

const fn model(id: &'static str, name: &'static str, dials: &'static [Dial]) -> Model {
    Model {
        id,
        name,
        dials,
        since: 0,
    }
}

/// A model that was added in firmware 1.4.
const fn model_1_4(id: &'static str, name: &'static str, dials: &'static [Dial]) -> Model {
    Model {
        since: 0x0104_0000,
        ..model(id, name, dials)
    }
}

/// Amp models all have the same ones.
const AMP_DIALS: [Dial; 5] = [
    Knob("Gain"),
    Knob("Treble"),
    Knob("Middle"),
    Knob("Bass"),
    Knob("Master"),
];

/// There's one more, for the type.
const REVERB_DIALS: [Dial; 6] = [
    Knob("Level"),
    Knob("Damping"),
    Knob("Dwell"),
    Knob("Time"),
    Knob("Low Cut"),
    Knob("High Cut"),
];

const GATES: [Model; 1] = [model(
    "bias.noisegate",
    "Noise Gate",
    &[Knob("Threshold"), Knob("Decay")],
)];

const COMPRESSORS: [Model; 5] = [
    model(
        "LA2AComp",
        "LA Comp",
        &[
            Switch("Limit/Compress"),
            Knob("Gain"),
            Knob("Peak Reduction"),
        ],
    ),
    model(
        "BlueComp",
        "Sustain Comp",
        &[Knob("Level"), Knob("Tone"), Knob("Attack"), Knob("Sustain")],
    ),
    model(
        "Compressor",
        "Red Comp",
        &[Knob("Output"), Knob("Sensitivity")],
    ),
    model("BassComp", "Bass Comp", &[Knob("Comp"), Knob("Gain")]),
    model(
        "BBEOpticalComp",
        "Optical Comp",
        &[Knob("Volume"), Knob("Comp"), Switch("Pad")],
    ),
];

const DRIVES: [Model; 10] = [
    model("Booster", "Booster", &[Knob("Gain")]),
    model_1_4(
        "KlonCentaurSilver",
        "Clone Drive",
        &[Knob("Output"), Knob("Treble"), Knob("Gain")],
    ),
    model(
        "DistortionTS9",
        "Tube Drive",
        &[Knob("Overdrive"), Knob("Tone"), Knob("Level")],
    ),
    model(
        "Overdrive",
        "Over Drive",
        &[Knob("Level"), Knob("Tone"), Knob("Drive")],
    ),
    model("Fuzz", "Fuzz Face", &[Knob("Volume"), Knob("Fuzz")]),
    model(
        "ProCoRat",
        "Black Op",
        &[Knob("Distortion"), Knob("Filter"), Knob("Volume")],
    ),
    model(
        "BassBigMuff",
        "Bass Muff",
        &[Knob("Volume"), Knob("Tone"), Knob("Sustain")],
    ),
    model(
        "GuitarMuff",
        "Guitar Muff",
        &[Knob("Volume"), Knob("Tone"), Knob("Sustain")],
    ),
    model(
        "MaestroBassmaster",
        "Bassmaster",
        &[
            Knob("Brass Volume"),
            Knob("Sensitivity"),
            Knob("Bass Volume"),
        ],
    ),
    model(
        "SABdriver",
        "SAB Driver",
        &[Knob("Volume"), Knob("Tone"), Knob("Drive"), Switch("LP/HP")],
    ),
];

const AMPS: [Model; 33] = [
    model("RolandJC120", "Silver 120", &AMP_DIALS),
    model("Twin", "Black Duo", &AMP_DIALS),
    model("ADClean", "AD Clean", &AMP_DIALS),
    model("94MatchDCV2", "Match DC", &AMP_DIALS),
    model_1_4("ODS50CN", "ODS 50", &AMP_DIALS),
    model_1_4("BluesJrTweed", "Blues Boy", &AMP_DIALS),
    model("Bassman", "Tweed Bass", &AMP_DIALS),
    model("AC Boost", "AC Boost", &AMP_DIALS),
    model("Checkmate", "Checkmate", &AMP_DIALS),
    model("TwoStoneSP50", "Two Stone SP50", &AMP_DIALS),
    model("Deluxe65", "American Deluxe", &AMP_DIALS),
    model("Plexi", "Plexiglas", &AMP_DIALS),
    model("OverDrivenJM45", "JM45", &AMP_DIALS),
    model("OverDrivenLuxVerb", "Lux Verb", &AMP_DIALS),
    model("Bogner", "RB 101", &AMP_DIALS),
    model("OrangeAD30", "British 30", &AMP_DIALS),
    model("AmericanHighGain", "American High Gain", &AMP_DIALS),
    model("SLO100", "SLO 100", &AMP_DIALS),
    model("YJM100", "YJM100", &AMP_DIALS),
    model("Rectifier", "Treadplate", &AMP_DIALS),
    model("EVH", "Insane", &AMP_DIALS),
    model_1_4("6505Plus", "Insane 6508", &AMP_DIALS),
    model("SwitchAxeLead", "SwitchAxe", &AMP_DIALS),
    model("Invader", "Rocker V", &AMP_DIALS),
    model("BE101", "BE 101", &AMP_DIALS),
    model("Acoustic", "Pure Acoustic", &AMP_DIALS),
    model("AcousticAmpV2", "Fishboy", &AMP_DIALS),
    model("FatAcousticV2", "Jumbo", &AMP_DIALS),
    model("FlatAcoustic", "Flat Acoustic", &AMP_DIALS),
    model("GK800", "RB-800", &AMP_DIALS),
    model("Sunny3000", "Sunny 3000", &AMP_DIALS),
    model("W600", "W600", &AMP_DIALS),
    model("Hammer500", "Hammer 500", &AMP_DIALS),
];

const MODULATIONS: [Model; 12] = [
    model(
        "Tremolo",
        "Tremolo",
        &[Knob("Speed"), Knob("Depth"), Knob("Level")],
    ),
    model(
        "ChorusAnalog",
        "Chorus",
        &[
            Knob("Effect Level"),
            Knob("Rate"),
            Knob("Depth"),
            Knob("Tone"),
        ],
    ),
    model(
        "Flanger",
        "Flanger",
        &[Knob("Rate"), Knob("Mix"), Knob("Depth")],
    ),
    model("Phaser", "Phaser", &[Knob("Speed"), Knob("Intensity")]),
    model("Vibrato01", "Vibrato", &[Knob("Speed"), Knob("Depth")]),
    model(
        "UniVibe",
        "UniVibe",
        &[Knob("Speed"), Switch("Vibrato/Chorus"), Knob("Intensity")],
    ),
    model("Cloner", "Cloner Chorus", &[Knob("Rate"), Switch("Depth")]),
    model(
        "MiniVibe",
        "Classic Vibe",
        &[Knob("Speed"), Knob("Intensity")],
    ),
    model(
        "Tremolator",
        "Tremolator",
        &[Knob("Depth"), Knob("Speed"), Switch("BPM")],
    ),
    model(
        "TremoloSquare",
        "Tremolo Square",
        &[Knob("Speed"), Knob("Depth"), Knob("Level")],
    ),
    model_1_4(
        "GuitarEQ6",
        "Guitar EQ",
        &[
            Knob("Level"),
            Knob("100 Hz"),
            Knob("200 Hz"),
            Knob("400 Hz"),
            Knob("800 Hz"),
            Knob("1.6 kHz"),
            Knob("3.2 kHz"),
        ],
    ),
    model_1_4(
        "BassEQ6",
        "Bass EQ",
        &[
            Knob("Level"),
            Knob("50 Hz"),
            Knob("120 Hz"),
            Knob("400 Hz"),
            Knob("800 Hz"),
            Knob("4.5 kHz"),
            Knob("10 kHz"),
        ],
    ),
];

const DELAYS: [Model; 6] = [
    model(
        "DelayMono",
        "Digital Delay",
        &[
            Knob("Effect Level"),
            Knob("Feedback"),
            Knob("Time"),
            Knob("Mode"),
            Switch("BPM"),
        ],
    ),
    model(
        "DelayEchoFilt",
        "Echo Filt",
        &[
            Knob("Delay"),
            Knob("Feedback"),
            Knob("Level"),
            Knob("Tone"),
            Switch("BPM"),
        ],
    ),
    model(
        "VintageDelay",
        "Vintage Delay",
        &[
            Knob("Repeat Rate"),
            Knob("Intensity"),
            Knob("Echo"),
            Switch("BPM"),
        ],
    ),
    model(
        "DelayReverse",
        "Reverse Delay",
        &[
            Knob("Mix"),
            Knob("Decay"),
            Knob("Filter"),
            Knob("Time"),
            Switch("BPM"),
        ],
    ),
    model(
        "DelayMultiHead",
        "Multi Head",
        &[
            Knob("Repeat Rate"),
            Knob("Intensity"),
            Knob("Echo Volume"),
            Knob("Mode"),
            Switch("BPM"),
        ],
    ),
    model(
        "DelayRe201",
        "Echo Tape",
        &[
            Knob("Sustain"),
            Knob("Volume"),
            Knob("Tone"),
            Knob("Short/Long"),
            Switch("BPM"),
        ],
    ),
];

const REVERBS: [Model; 1] = [model(REVERB, "Reverb", &REVERB_DIALS)];

impl Slot {
    /// In the order of the signal chain.
    pub const ALL: [Self; 7] = [
        Self::Gate,
        Self::Compressor,
        Self::Drive,
        Self::Amp,
        Self::Modulation,
        Self::Delay,
        Self::Reverb,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Gate => "Gate",
            Self::Compressor => "Compressor",
            Self::Drive => "Drive",
            Self::Amp => "Amp",
            Self::Modulation => "Modulation",
            Self::Delay => "Delay",
            Self::Reverb => "Reverb",
        }
    }

    /// Everything we know that fits in this slot.
    fn all_models(self) -> &'static [Model] {
        match self {
            Self::Gate => &GATES,
            Self::Compressor => &COMPRESSORS,
            Self::Drive => &DRIVES,
            Self::Amp => &AMPS,
            Self::Modulation => &MODULATIONS,
            Self::Delay => &DELAYS,
            Self::Reverb => &REVERBS,
        }
    }

    /// The models that an amp with this firmware has. If the firmware isn't
    /// known, these are only the ones that every amp has.
    pub fn models(self, firmware: Option<u32>) -> impl Iterator<Item = &'static Model> {
        let firmware = firmware.unwrap_or(0);
        self.all_models()
            .iter()
            .filter(move |model| model.since <= firmware)
    }

    /// The dials of a model in this slot, in the order of their numbers. An amp
    /// may send more, which the app doesn't show either.
    pub fn dials(self, id: &str) -> Option<&'static [Dial]> {
        let model = self.all_models().iter().find(|model| model.id == id)?;
        Some(model.dials)
    }

    /// What to call a model in this slot. It may be one that we don't know.
    pub fn model_name(self, id: &str) -> &str {
        self.all_models()
            .iter()
            .find(|model| model.id == id)
            .map_or(id, |model| model.name)
    }
}
