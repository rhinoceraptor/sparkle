//! What's on the screen, and what touching it, the footswitches and the knob do. There's a bar of amps along
//! the top. Below it are the presets, the amp model and the effects in use, or a
//! list of models to choose from, or the dials of one, or the tuner.
//!
//! This file has what happens, and `views.rs` what it looks like. That's made with
//! [`buoyant`]. This doesn't touch the hardware, so it can draw to anything.

#![no_std]

mod button;
mod canvas;
mod dials;
mod screens;
mod symbols;
mod tuner;
mod views;

use core::num::NonZeroU8;

use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use spark_protocol::models::{REVERB_TYPES, Slot};
use spark_protocol::{AmpName, Command, Message, ModelId, Tone};

pub use crate::canvas::Canvas;
use crate::dials::{Setting, settings};
pub use crate::screens::{Screens, Update};
use crate::tuner::Tuner;
use crate::views::MODELS_PER_PAGE;
pub use crate::views::clear;

pub const SCREEN: Size = Size::new(480, 320);

const PRESETS: [&str; 4] = ["1", "2", "3", "4"];
/// The effects along the bottom, in the order of the signal chain.
const EFFECTS: [Slot; 6] = [
    Slot::Gate,
    Slot::Compressor,
    Slot::Drive,
    Slot::Modulation,
    Slot::Delay,
    Slot::Reverb,
];

/// Something that happened with an amp, which may have to be shown.
#[derive(Clone)]
#[allow(
    clippy::large_enum_variant,
    reason = "there's no heap, and it's only this large on the host"
)]
pub enum Status {
    Starting,
    /// The amp is out of reach, or connected to something else.
    Waiting,
    Connecting,
    Connected,
    /// The amp told us something.
    Received(Message),
    /// The amp did what we asked for.
    Done(Command),
    /// The amp didn't reply.
    Failed(Command),
    /// Whether storing the settings in use as a preset worked.
    Saved(bool),
}

/// Something that the user did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Touch(Touch),
    Pedal(Pedal),
    Knob(Knob),
}

/// How many footswitches there are: one for each effect.
pub const PEDALS: usize = EFFECTS.len();
/// Holding the first ones selects a preset. These are what the others do.
const NEXT_AMP: Pedal = Pedal::Long(4);
const TUNER: Pedal = Pedal::Long(5);

/// What a foot does to a footswitch, which are numbered from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pedal {
    /// It was pressed briefly, and let go.
    Short(usize),
    /// It has been held for a while. Letting go does nothing more.
    Long(usize),
}

/// What a hand does to the knob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    /// It was turned by one click.
    Turn { is_right: bool, is_fast: bool },
    /// It was pushed in briefly.
    Press,
    /// It has been held for a while. Letting go does nothing more.
    Hold,
}

/// How far each click turns a dial if the knob is turned fast, in percent.
const FAST_STEP: u8 = 5;

/// What a finger does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Press(Point),
    /// It moved, without letting go.
    Move(Point),
    /// It's still there after a while.
    Hold,
    Release,
}

/// What an input asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Switch to the amp in this slot.
    SelectAmp(usize),
    Send(Command),
    /// Store the settings in use as this preset.
    Save(NonZeroU8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Amp(usize),
    Preset(NonZeroU8),
    /// Turns what's in this slot on or off, or opens the list of models for it if
    /// it's held.
    Effect(Slot),
    /// A model in the list, by its position.
    Model(usize),
    Back,
    /// Opens the dials of what's in use, from the list of models.
    Dials,
    PreviousPage,
    NextPage,
    /// Turns the dial in this row up or down a little.
    Decrease(usize),
    Increase(usize),
    /// Sets the dial in this row. Switches are only this.
    Slider(usize),
    /// Stores the settings in use as the preset, once it's pressed again.
    Save,
    /// Goes back to the stored preset.
    Reset,
    Tuner,
    /// This is the whole screen, so that nothing else can happen while the amp's
    /// tuner is on.
    CloseTuner,
}

/// What's below the amps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    /// The presets, and a message.
    Message,
    /// The presets, the amp model and the effects.
    Effects,
    Models {
        slot: Slot,
        page: usize,
    },
    /// The dials of what's in this slot.
    Dials {
        slot: Slot,
    },
    Tuner,
}

/// What's being touched, and depends on how long for or where it goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pressed {
    Effect(Slot),
    /// The slider in this row, and where it is.
    Slider(usize, Rectangle),
}

/// How far saving is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Save {
    Idle,
    /// It has to be pressed again, as this replaces the stored preset.
    Confirming,
    Saving,
    Failed,
}

/// What's shown for one amp.
pub struct Ui {
    view: View,
    /// What it says if there's no amp to control.
    message: AmpName,
    pressed: Option<Pressed>,
    /// What the knob has selected, once it's been used.
    outlined: Option<Slot>,
    /// The row of the dial that the knob turns.
    dial: usize,
    save: Save,
    preset: Option<NonZeroU8>,
    tone: Option<Tone>,
    /// What the preset's settings are, once we know. Without changes since then,
    /// there's nothing to save.
    stored: Option<Tone>,
    /// Something changed before we knew that, so we can't compare them.
    is_changed_early: bool,
    firmware: Option<u32>,
    tuner: Tuner,
    /// We asked the amp to turn off the tuner. Until it has, there can be some
    /// more readings.
    is_closing_tuner: bool,
    /// Cleared if the amp doesn't react to turning on the tuner.
    has_tuner: bool,
}

impl Ui {
    /// Before anything is known.
    fn new() -> Self {
        Self {
            view: View::Message,
            message: AmpName::new(),
            pressed: None,
            outlined: None,
            dial: 0,
            save: Save::Idle,
            preset: None,
            tone: None,
            stored: None,
            is_changed_early: false,
            firmware: None,
            tuner: Tuner::default(),
            is_closing_tuner: false,
            has_tuner: true,
        }
    }

    fn show(&mut self, status: Status) {
        match status {
            Status::Starting => self.show_message("Starting..."),
            Status::Waiting => {
                // We don't know what preset the amp will be on.
                self.show_preset(None);
                self.show_message("Waiting for amp...")
            }
            Status::Connecting => {
                self.firmware = None;
                self.is_closing_tuner = false;
                self.has_tuner = true;
                self.show_message("Connecting...")
            }
            Status::Connected => self.show_message("Connected!"),
            Status::Received(message) => self.receive(message),
            Status::Done(command) => self.done(command),
            Status::Failed(Command::SwitchTuner(is_on)) => {
                self.is_closing_tuner = false;
                self.has_tuner &= !is_on;
            }
            // We'll be told what the amp did instead.
            Status::Failed(_) => {}
            Status::Saved(is_saved) => {
                self.save = if is_saved { Save::Idle } else { Save::Failed };
                if is_saved {
                    // We'll be told what they are now.
                    self.forget_stored();
                }
            }
        }
    }

    fn receive(&mut self, message: Message) {
        match message {
            // Until its tone arrives.
            Message::AmpName(name) if self.tone.is_none() => self.show_message(&name),
            Message::AmpName(_) | Message::Done { .. } => {}
            Message::Firmware(firmware) => {
                self.firmware = Some(firmware);
            }
            Message::HardwarePreset(preset) => self.show_preset(preset),
            Message::Tone(tone) => {
                let was_edited = self.is_edited();
                if self.stored.is_none() && !self.is_changed_early {
                    self.stored = Some(tone.clone());
                }
                self.show_tone(tone);
                self.update_save(was_edited)
            }
            Message::DialTurned {
                model,
                number,
                value,
            } => self.edit_tone(|tone| tone.turn(&model, number, value)),
            // It may have been on since before we connected.
            Message::Tuner(pitch) if !self.is_closing_tuner => {
                self.open_tuner();
                self.tuner.hear(pitch);
            }
            Message::Tuner(_) => {}
            Message::TunerSwitched(true) => self.open_tuner(),
            Message::TunerSwitched(false) => self.close_tuner(),
            Message::EffectSwitched { model, is_on } => {
                self.edit_tone(|tone| tone.switch(&model, is_on))
            }
            Message::ModelReplaced { from, to } => self.edit_tone(|tone| tone.replace(&from, &to)),
        }
    }

    fn done(&mut self, command: Command) {
        match command {
            Command::SetHardwarePreset(preset) => self.show_preset(Some(preset)),
            Command::SwitchEffect { model, is_on } => {
                self.edit_tone(|tone| tone.switch(&model, is_on))
            }
            Command::ReplaceModel { from, to } => {
                self.edit_tone(|tone| tone.replace(&from, &to))
            }
            Command::SetReverbType(number) => {
                self.edit_tone(|tone| tone.reverb_type = number)
            }
            Command::SwitchTuner(true) if !self.is_closing_tuner => self.open_tuner(),
            Command::SwitchTuner(true) => {}
            Command::SwitchTuner(false) => {
                self.is_closing_tuner = false;
            }
            // This has been shown already.
            Command::TurnDial { .. }
            // The replies to these are messages.
            | Command::GetAmpName
            | Command::GetFirmware
            | Command::GetHardwarePreset
            | Command::GetTone
            | Command::GetStoredTone(_) => {}
        }
    }

    /// Handles an input. Changes to the amp are only shown once it has made them,
    /// except for dials, as it doesn't confirm those. `pressed` is the button that a
    /// touch is on, and where it is.
    fn input(&mut self, input: Input, pressed: Option<(Button, Rectangle)>) -> Option<Action> {
        match input {
            Input::Touch(touch) => self.touch(touch, pressed),
            _ if self.view == View::Tuner => {
                self.press(Button::CloseTuner, Rectangle::zero(), Point::zero())
            }
            Input::Pedal(pedal) => {
                self.cancel_save();
                self.step_on(pedal)
            }
            Input::Knob(knob) => {
                self.cancel_save();
                self.use_knob(knob)
            }
        }
    }

    /// `Screens` takes care of switching to another amp.
    fn step_on(&mut self, pedal: Pedal) -> Option<Action> {
        let button = match pedal {
            Pedal::Short(number) => {
                let effect = EFFECTS.get(number);
                return effect.and_then(|&slot| self.toggle(slot)).map(Action::Send);
            }
            TUNER => Some(Button::Tuner),
            Pedal::Long(number) if number < PRESETS.len() => {
                NonZeroU8::new(number as u8 + 1).map(Button::Preset)
            }
            Pedal::Long(_) => None,
        };
        self.press(button?, Rectangle::zero(), Point::zero())
    }

    fn use_knob(&mut self, knob: Knob) -> Option<Action> {
        match (self.view, knob) {
            (View::Message | View::Tuner, _) | (View::Effects, Knob::Hold) => {}
            (View::Effects, Knob::Turn { is_right, .. }) => {
                self.outline_next_effect(is_right);
            }
            (View::Effects, Knob::Press) => match self.outlined {
                Some(slot) => self.open(View::Dials { slot }),
                None => self.outline_next_effect(true),
            },
            (View::Models { .. }, Knob::Turn { is_right, .. }) => {
                let step = if is_right { 1 } else { -1 };
                self.turn_page(|page| page.checked_add_signed(step));
            }
            (View::Models { slot, .. }, Knob::Press) => {
                self.open(View::Dials { slot });
            }
            (View::Dials { .. }, Knob::Turn { is_right, is_fast }) => {
                let step = if is_fast { FAST_STEP } else { 1 };
                return self.set_dial(self.dial, |setting| match setting.is_switch {
                    true if setting.is_on() == is_right => setting.value,
                    true if is_right => 100,
                    true => 0,
                    false if is_right => (setting.value + step).min(100),
                    false => setting.value.saturating_sub(step),
                });
            }
            (View::Dials { slot }, Knob::Press) => {
                let count = self.settings(slot).count().max(1);
                self.outline_dial((self.dial + 1) % count);
            }
            (View::Models { .. } | View::Dials { .. }, Knob::Hold) => {
                self.open(View::Effects);
            }
        }
        None
    }

    /// Moves the outline along the signal chain. It starts at the amp model, and
    /// stops at the ends.
    fn outline_next_effect(&mut self, is_right: bool) {
        let next = match self.outlined {
            None => Slot::Amp,
            Some(slot) => {
                let step = if is_right { 1 } else { -1 };
                let index = (slot as usize).checked_add_signed(step);
                let next = index.and_then(|index| Slot::ALL.get(index));
                next.copied().unwrap_or(slot)
            }
        };
        self.outlined = Some(next);
    }

    /// Selects the dial that the knob turns.
    fn outline_dial(&mut self, row: usize) {
        let View::Dials { slot } = self.view else {
            return;
        };
        let count = self.settings(slot).count();
        if row < count {
            self.dial = row;
        }
    }

    fn touch(&mut self, touch: Touch, pressed: Option<(Button, Rectangle)>) -> Option<Action> {
        match touch {
            Touch::Press(point) => {
                self.pressed = None;
                let pressed = match self.view {
                    // Nothing else can happen while the amp's tuner is on.
                    View::Tuner => Some((Button::CloseTuner, Rectangle::zero())),
                    _ => pressed,
                };
                // Anything else means no.
                if pressed.is_none_or(|(button, _)| button != Button::Save) {
                    self.cancel_save();
                }
                let (button, area) = pressed?;
                self.press(button, area, point)
            }
            Touch::Move(point) => match self.pressed {
                Some(Pressed::Slider(row, area)) => self.slide(row, area, point),
                _ => None,
            },
            Touch::Hold => {
                if let Some(Pressed::Effect(slot)) = self.pressed {
                    self.pressed = None;
                    self.open_models(slot);
                }
                None
            }
            Touch::Release => match self.pressed.take() {
                Some(Pressed::Effect(slot)) => self.toggle(slot).map(Action::Send),
                _ => None,
            },
        }
    }

    fn press(&mut self, button: Button, area: Rectangle, point: Point) -> Option<Action> {
        match button {
            Button::Amp(slot) => return Some(Action::SelectAmp(slot)),
            Button::Preset(preset) => {
                return Some(Action::Send(Command::SetHardwarePreset(preset)));
            }
            Button::Effect(slot) => self.pressed = Some(Pressed::Effect(slot)),
            Button::Model(position) => {
                let command = self.choose(position);
                if command.is_some() {
                    self.open(View::Effects);
                }
                return command.map(Action::Send);
            }
            Button::Back => self.open(View::Effects),
            Button::Dials => {
                if let View::Models { slot, .. } = self.view {
                    self.open(View::Dials { slot });
                }
            }
            Button::PreviousPage => self.turn_page(|page| page.checked_sub(1)),
            Button::NextPage => self.turn_page(|page| Some(page + 1)),
            Button::Decrease(row) => {
                return self.turn_dial(row, |value| value.saturating_sub(1));
            }
            Button::Increase(row) => {
                return self.turn_dial(row, |value| (value + 1).min(100));
            }
            Button::Slider(row) => {
                self.pressed = Some(Pressed::Slider(row, area));
                return self.slide(row, area, point);
            }
            Button::Tuner if self.has_tuner && self.tone.is_some() => {
                self.is_closing_tuner = false;
                return Some(Action::Send(Command::SwitchTuner(true)));
            }
            Button::Tuner => {}
            Button::CloseTuner => {
                self.is_closing_tuner = true;
                self.close_tuner();
                return Some(Action::Send(Command::SwitchTuner(false)));
            }
            Button::Save => return self.press_save(),
            Button::Reset => {
                let preset = self.active_preset().filter(|_| self.save != Save::Saving);
                return preset.map(|preset| Action::Send(Command::SetHardwarePreset(preset)));
            }
        }
        None
    }

    /// Stops asking for confirmation, if we were.
    fn cancel_save(&mut self) {
        if self.save == Save::Confirming {
            self.save = Save::Idle;
        }
    }

    /// Asks for confirmation the first time.
    fn press_save(&mut self) -> Option<Action> {
        let preset = self.active_preset()?;
        if !self.is_edited() {
            return None;
        }
        let (next, action) = match self.save {
            Save::Idle | Save::Failed => (Save::Confirming, None),
            Save::Confirming => (Save::Saving, Some(Action::Save(preset))),
            Save::Saving => return None,
        };
        self.save = next;
        action
    }

    /// Whether the settings in use differ from the preset's, as far as we know.
    fn is_edited(&self) -> bool {
        match (&self.tone, &self.stored) {
            (Some(tone), Some(stored)) => tone != stored,
            _ => self.is_changed_early,
        }
    }

    /// The preset's settings are different now. The next tone tells us what they
    /// are, unless something is changed first.
    fn forget_stored(&mut self) {
        self.stored = None;
        self.is_changed_early = false;
    }

    /// Starts over with saving, if there's something to save now, or not anymore.
    fn update_save(&mut self, was_edited: bool) {
        if self.is_edited() != was_edited && self.save != Save::Saving {
            self.save = Save::Idle;
        }
    }

    /// The preset that can be saved or reset, if everything is known.
    fn active_preset(&self) -> Option<NonZeroU8> {
        self.preset.filter(|_| self.tone.is_some())
    }

    fn slide(&mut self, row: usize, area: Rectangle, point: Point) -> Option<Action> {
        self.turn_dial(row, |_| dials::value_at(area, point.x))
    }

    /// Turns a dial by touching it. Switches always go to the other side, but not
    /// while sliding over them.
    fn turn_dial(&mut self, row: usize, turn: impl Fn(u8) -> u8) -> Option<Action> {
        self.outline_dial(row);
        self.set_dial(row, |setting| match setting.is_switch {
            true if setting.is_on() => 0,
            true => 100,
            false => turn(setting.value),
        })
    }

    /// Sets a dial that's on the screen.
    fn set_dial(&mut self, row: usize, value: impl Fn(&Setting) -> u8) -> Option<Action> {
        let View::Dials { slot } = self.view else {
            return None;
        };
        let setting = self.settings(slot).nth(row)?;
        if setting.is_switch {
            self.pressed = None;
        }
        let value = value(&setting);
        let tone = self.tone.as_ref().filter(|_| value != setting.value)?;
        let model = tone.effect(slot).model.clone();
        let number = setting.number;
        self.edit_tone(|tone| tone.turn(&model, number, value));
        Some(Action::Send(Command::TurnDial {
            model,
            number,
            value,
        }))
    }

    /// The dials of what's in a slot.
    fn settings(&self, slot: Slot) -> impl Iterator<Item = Setting> {
        self.tone.iter().flat_map(move |tone| settings(tone, slot))
    }

    /// Whether the effect of each footswitch is on. None are without an amp.
    fn lights(&self) -> [bool; PEDALS] {
        EFFECTS.map(|slot| {
            let tone = self.tone.as_ref();
            tone.is_some_and(|tone| tone.effect(slot).is_on)
        })
    }

    fn toggle(&self, slot: Slot) -> Option<Command> {
        let effect = self.tone.as_ref()?.effect(slot);
        Some(Command::SwitchEffect {
            model: effect.model.clone(),
            is_on: !effect.is_on,
        })
    }

    /// Opens the list of models at the one in use. If there's nothing to choose
    /// from, this opens the dials instead. There's only one noise gate.
    fn open_models(&mut self, slot: Slot) {
        if self.choices(slot).count() < 2 {
            return self.open(View::Dials { slot });
        }
        let selected = self.choices(slot).position(|choice| choice.is_selected);
        let page = selected.unwrap_or(0) / MODELS_PER_PAGE;
        self.open(View::Models { slot, page })
    }

    fn open(&mut self, view: View) {
        self.view = view;
        self.pressed = None;
        self.dial = 0;
    }

    /// Shows the tuner, unless it's open already. Without a tone, there would be
    /// nothing to go back to.
    fn open_tuner(&mut self) {
        if self.view == View::Tuner || self.tone.is_none() {
            return;
        }
        self.pressed = None;
        self.tuner = Tuner::default();
        self.open(View::Tuner)
    }

    fn close_tuner(&mut self) {
        if self.view == View::Tuner {
            self.open(View::Effects);
        }
    }

    /// What can be selected for a slot.
    fn choices(&self, slot: Slot) -> impl Iterator<Item = Choice> {
        let effect = self.tone.as_ref().map(|tone| tone.effect(slot));
        let reverb_type = self.tone.as_ref().map(|tone| usize::from(tone.reverb_type));
        let is_reverb = slot == Slot::Reverb;
        let types = REVERB_TYPES
            .into_iter()
            .enumerate()
            .filter(move |_| is_reverb)
            .map(move |(number, name)| Choice {
                name,
                is_selected: reverb_type == Some(number),
                command: ChoiceCommand::ReverbType(number as u8),
            });
        let models = slot
            .models(self.firmware)
            .filter(move |_| !is_reverb)
            .map(move |model| Choice {
                name: model.name,
                is_selected: effect.is_some_and(|effect| effect.model == model.id),
                command: ChoiceCommand::Model(model.id),
            });
        types.chain(models)
    }

    /// The command for selecting something from the list. If it's selected
    /// already, this turns it on.
    fn choose(&self, position: usize) -> Option<Command> {
        let View::Models { slot, page } = self.view else {
            return None;
        };
        let choice = self.choices(slot).nth(page * MODELS_PER_PAGE + position)?;
        let from = self.tone.as_ref()?.effect(slot).model.clone();
        Some(match choice.command {
            _ if choice.is_selected => Command::SwitchEffect {
                model: from,
                is_on: true,
            },
            ChoiceCommand::ReverbType(number) => Command::SetReverbType(number),
            ChoiceCommand::Model(id) => Command::ReplaceModel {
                from,
                to: ModelId::try_from(id).ok()?,
            },
        })
    }

    fn turn_page(&mut self, turn: impl Fn(usize) -> Option<usize>) {
        if let View::Models { slot, page } = self.view
            && let Some(page) = turn(page)
            && page < self.pages(slot)
        {
            self.open(View::Models { slot, page });
        }
    }

    fn pages(&self, slot: Slot) -> usize {
        self.choices(slot).count().div_ceil(MODELS_PER_PAGE)
    }

    /// Replaces what's below the bar with a message, as there's no amp to control.
    fn show_message(&mut self, message: &str) {
        self.tone = None;
        self.outlined = None;
        self.save = Save::Idle;
        self.forget_stored();
        // The tests check that all of ours fit.
        self.message = message.try_into().unwrap_or_default();
        self.open(View::Message);
    }

    /// Prepares for showing another amp instead. Afterwards this starts from the
    /// effects again, but the tuner stays open, as it's still on.
    fn leave(&mut self) {
        self.pressed = None;
        self.cancel_save();
        if matches!(self.view, View::Models { .. } | View::Dials { .. }) {
            self.view = View::Effects;
        }
    }

    fn show_preset(&mut self, preset: Option<NonZeroU8>) {
        self.preset = preset;
        self.forget_stored();
        if self.save != Save::Saving {
            self.save = Save::Idle;
        }
    }

    /// Changes the tone in a way that isn't stored in the preset.
    fn edit_tone(&mut self, change: impl FnOnce(&mut Tone)) {
        let was_edited = self.is_edited();
        self.is_changed_early |= self.stored.is_none();
        if let Some(tone) = &mut self.tone {
            change(tone);
            self.update_save(was_edited);
        }
    }

    fn show_tone(&mut self, tone: Tone) {
        self.tone = Some(tone);
        if self.view == View::Message {
            self.open(View::Effects);
        }
    }
}

/// Something that can be selected from a list.
struct Choice {
    name: &'static str,
    is_selected: bool,
    command: ChoiceCommand,
}

enum ChoiceCommand {
    Model(&'static str),
    ReverbType(u8),
}

#[cfg(test)]
mod tests;
