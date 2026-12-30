//! What an amp sounds like: the model in each slot of its signal chain.

use heapless::{String, Vec};

use crate::models::{REVERB, Slot};
use crate::reader::Reader;

/// The parameter of the reverb that selects its type.
pub(crate) const REVERB_TYPE_PARAMETER: u8 = 6;
/// The most that a model has, plus one to spare.
const MAX_DIALS: usize = 8;

/// How the amp identifies a model. See [`crate::models`] for their names.
pub type ModelId = String<24>;
/// The app allows names of up to 40 characters.
pub type ToneName = String<40>;

/// The settings that the amp is using.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tone {
    pub name: ToneName,
    /// In the order of [`Slot::ALL`].
    pub effects: Vec<Effect, { Slot::ALL.len() }>,
    /// The number of the reverb's type, as in [`crate::models::REVERB_TYPES`].
    /// All types are the same model.
    pub reverb_type: u8,
}

/// What's in a slot, which can also be the amp model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effect {
    pub model: ModelId,
    pub is_on: bool,
    /// Where its dials are, in percent. Empty while that isn't known. See
    /// [`Slot::dials`] for what they are.
    pub dials: Vec<u8, MAX_DIALS>,
}

impl Tone {
    /// Reads the format that amps store and send tones in.
    pub(crate) fn parse(data: &[u8]) -> Option<Self> {
        let mut reader = Reader::new(data);
        // Whether these are the settings in use, and which preset it is.
        reader.skip(2)?;
        Self::read(&mut reader)
    }

    /// Reads the part that doesn't depend on where the tone is.
    pub(crate) fn read(reader: &mut Reader) -> Option<Self> {
        let _uuid = reader.string()?;
        let name = shorten(reader.string()?);
        let _version = reader.string()?;
        let _description = reader.string()?;
        let _icon = reader.string()?;
        let _tempo = reader.float()?;

        let mut tone = Self {
            name,
            effects: Vec::new(),
            reverb_type: 0,
        };
        for _ in 0..reader.array()? {
            let model = shorten(reader.string()?);
            let is_on = reader.bool()?;
            let mut dials = Vec::new();
            for _ in 0..reader.array()? {
                let parameter = reader.byte()?;
                for _ in 0..reader.array()? {
                    let value = percent(reader.float()?);
                    if model == REVERB && parameter == REVERB_TYPE_PARAMETER {
                        tone.reverb_type = reverb_type(value);
                    }
                    // They're always in order.
                    if usize::from(parameter) == dials.len() {
                        // We can do without any that don't fit.
                        let _ = dials.push(value);
                    }
                }
            }
            let effect = Effect {
                model,
                is_on,
                dials,
            };
            tone.effects.push(effect).ok()?;
        }
        (tone.effects.len() == Slot::ALL.len()).then_some(tone)
    }

    pub fn effect(&self, slot: Slot) -> &Effect {
        &self.effects[slot as usize]
    }

    /// Turns a model on or off, if it's in use.
    pub fn switch(&mut self, model: &str, is_on: bool) {
        if let Some(effect) = self.find(model) {
            effect.is_on = is_on;
        }
    }

    /// Turns a model's dial, if it's in use.
    pub fn turn(&mut self, model: &str, number: u8, value: u8) {
        if model == REVERB && number == REVERB_TYPE_PARAMETER {
            self.reverb_type = reverb_type(value);
        }
        if let Some(effect) = self.find(model)
            && let Some(dial) = effect.dials.get_mut(usize::from(number))
        {
            *dial = value;
        }
    }

    /// Puts another model in a slot. It has its own settings, which we don't
    /// know yet.
    pub fn replace(&mut self, from: &str, to: &ModelId) {
        if let Some(effect) = self.find(from) {
            effect.model = to.clone();
            effect.dials.clear();
        }
    }

    fn find(&mut self, model: &str) -> Option<&mut Effect> {
        self.effects.iter_mut().find(|effect| effect.model == model)
    }
}

/// Converts from what the amp uses, which is 0 to 1.
pub(crate) fn percent(value: f32) -> u8 {
    ((value * 100.0 + 0.5) as u8).min(100)
}

fn reverb_type(percent: u8) -> u8 {
    (percent + 5) / 10
}

/// Decodes text, cutting off whatever doesn't fit.
pub(crate) fn shorten<const N: usize>(text: &[u8]) -> String<N> {
    let mut short = String::new();
    for chunk in text.utf8_chunks() {
        for c in chunk.valid().chars() {
            if short.push(c).is_err() {
                return short;
            }
        }
    }
    short
}
