//! The pictures of the models. They're BMP files, which are meant to be edited.

use embedded_graphics::image::ImageDrawable;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use spark_protocol::Tone;
use spark_protocol::models::{REVERB_TYPES, Slot};
use tinybmp::Bmp;

/// Symbols show the button's color where they have this one.
const TRANSPARENT: Rgb565 = Rgb565::BLACK;

/// What size the pictures of effects are.
#[cfg(test)]
pub const EFFECT_SIZE: (u32, u32) = (48, 48);
/// The same, for amp models.
#[cfg(test)]
pub const AMP_SIZE: (u32, u32) = (160, 112);

/// Reads a file at compile time.
macro_rules! symbol {
    ($directory:literal, $file:literal) => {
        include_bytes!(concat!("../symbols/", $directory, "/", $file, ".bmp")).as_slice()
    };
}

/// Finds the file for a name.
macro_rules! find {
    ($name:expr, $directory:literal, { $($known:literal => $file:literal,)* }) => {
        match $name {
            $($known => Some(symbol!($directory, $file)),)*
            _ => None,
        }
    };
}

/// The BMP file for what's in a slot.
pub fn in_use(tone: &Tone, slot: Slot) -> &'static [u8] {
    let name = match slot {
        // Its types are all the same model.
        Slot::Reverb => REVERB_TYPES
            .get(usize::from(tone.reverb_type))
            .copied()
            .unwrap_or_default(),
        _ => &tone.effect(slot).model,
    };
    named(slot, name).unwrap_or(other(slot))
}

/// The BMP file for models that we don't know.
pub fn other(slot: Slot) -> &'static [u8] {
    match slot {
        Slot::Gate => symbol!("gate", "other"),
        Slot::Compressor => symbol!("compressor", "other"),
        Slot::Drive => symbol!("drive", "other"),
        Slot::Amp => symbol!("amp", "other"),
        Slot::Modulation => symbol!("modulation", "other"),
        Slot::Delay => symbol!("delay", "other"),
        Slot::Reverb => symbol!("reverb", "other"),
    }
}

/// The BMP file for a model's ID, or for a type of reverb.
pub fn named(slot: Slot, name: &str) -> Option<&'static [u8]> {
    match slot {
        Slot::Gate => find!(name, "gate", {
            "bias.noisegate" => "noise-gate",
        }),
        Slot::Compressor => find!(name, "compressor", {
            "LA2AComp" => "la-comp",
            "BlueComp" => "sustain-comp",
            "Compressor" => "red-comp",
            "BassComp" => "bass-comp",
            "BBEOpticalComp" => "optical-comp",
        }),
        Slot::Drive => find!(name, "drive", {
            "Booster" => "booster",
            "KlonCentaurSilver" => "clone-drive",
            "DistortionTS9" => "tube-drive",
            "Overdrive" => "over-drive",
            "Fuzz" => "fuzz-face",
            "ProCoRat" => "black-op",
            "BassBigMuff" => "bass-muff",
            "GuitarMuff" => "guitar-muff",
            "MaestroBassmaster" => "bassmaster",
            "SABdriver" => "sab-driver",
        }),
        Slot::Amp => find!(name, "amp", {
            "RolandJC120" => "silver-120",
            "Twin" => "black-duo",
            "ADClean" => "ad-clean",
            "94MatchDCV2" => "match-dc",
            "ODS50CN" => "ods-50",
            "BluesJrTweed" => "blues-boy",
            "Bassman" => "tweed-bass",
            "AC Boost" => "ac-boost",
            "Checkmate" => "checkmate",
            "TwoStoneSP50" => "two-stone-sp50",
            "Deluxe65" => "american-deluxe",
            "Plexi" => "plexiglas",
            "OverDrivenJM45" => "jm45",
            "OverDrivenLuxVerb" => "lux-verb",
            "Bogner" => "rb-101",
            "OrangeAD30" => "british-30",
            "AmericanHighGain" => "american-high-gain",
            "SLO100" => "slo-100",
            "YJM100" => "yjm100",
            "Rectifier" => "treadplate",
            "EVH" => "insane",
            "6505Plus" => "insane-6508",
            "SwitchAxeLead" => "switchaxe",
            "Invader" => "rocker-v",
            "BE101" => "be-101",
            "Acoustic" => "pure-acoustic",
            "AcousticAmpV2" => "fishboy",
            "FatAcousticV2" => "jumbo",
            "FlatAcoustic" => "flat-acoustic",
            "GK800" => "rb-800",
            "Sunny3000" => "sunny-3000",
            "W600" => "w600",
            "Hammer500" => "hammer-500",
        }),
        Slot::Modulation => find!(name, "modulation", {
            "Tremolo" => "tremolo",
            "ChorusAnalog" => "chorus",
            "Flanger" => "flanger",
            "Phaser" => "phaser",
            "Vibrato01" => "vibrato",
            "UniVibe" => "univibe",
            "Cloner" => "cloner-chorus",
            "MiniVibe" => "classic-vibe",
            "Tremolator" => "tremolator",
            "TremoloSquare" => "tremolo-square",
            "GuitarEQ6" => "guitar-eq",
            "BassEQ6" => "bass-eq",
        }),
        Slot::Delay => find!(name, "delay", {
            "DelayMono" => "digital-delay",
            "DelayEchoFilt" => "echo-filt",
            "VintageDelay" => "vintage-delay",
            "DelayReverse" => "reverse-delay",
            "DelayMultiHead" => "multi-head",
            "DelayRe201" => "echo-tape",
        }),
        Slot::Reverb => find!(name, "reverb", {
            "Room Studio A" => "room-studio-a",
            "Room Studio B" => "room-studio-b",
            "Chamber" => "chamber",
            "Hall Natural" => "hall-natural",
            "Hall Medium" => "hall-medium",
            "Hall Ambient" => "hall-ambient",
            "Plate Short" => "plate-short",
            "Plate Rich" => "plate-rich",
            "Plate Long" => "plate-long",
        }),
    }
}

/// A symbol to draw on a button, whose color shows where it's transparent.
pub struct Symbol(Option<Bmp<'static, Rgb565>>);

impl Symbol {
    pub fn new(file: &'static [u8]) -> Self {
        // The tests check that all of the files are valid.
        Self(Bmp::from_slice(file).ok())
    }
}

impl OriginDimensions for Symbol {
    fn size(&self) -> Size {
        self.0.map_or(Size::zero(), |symbol| symbol.size())
    }
}

impl ImageDrawable for Symbol {
    type Color = Rgb565;

    fn draw<D: DrawTarget<Color = Rgb565>>(&self, target: &mut D) -> Result<(), D::Error> {
        let pixels = self.0.iter().flat_map(Bmp::pixels);
        target.draw_iter(pixels.filter(|&Pixel(_, color)| color != TRANSPARENT))
    }

    fn draw_sub_image<D: DrawTarget<Color = Rgb565>>(
        &self,
        target: &mut D,
        area: &Rectangle,
    ) -> Result<(), D::Error> {
        self.draw(&mut target.translated(-area.top_left).clipped(area))
    }
}
