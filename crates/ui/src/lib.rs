//! What's on the screen, and what touching it, the footswitches and the knob do. There's a bar of amps along
//! the top. Below it are the presets, the amp model and the effects in use, or a
//! list of models to choose from, or the dials of one, or the tuner.
//!
//! This doesn't touch the hardware, so it can draw to anything.

#![no_std]

mod dials;
mod layout;
mod screens;
mod symbols;
mod tuner;

use core::num::NonZeroU8;

use amp_list::SLOTS;
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{
    Line, PrimitiveStyle, PrimitiveStyleBuilder, Rectangle, StrokeAlignment,
};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use profont::{
    PROFONT_9_POINT, PROFONT_12_POINT, PROFONT_14_POINT, PROFONT_18_POINT, PROFONT_24_POINT,
};
use spark_protocol::models::{REVERB_TYPES, Slot};
use spark_protocol::{AmpName, Command, Message, ModelId, Tone};
use tinybmp::Bmp;

use crate::dials::{Setting, settings};
pub use crate::layout::SCREEN;
use crate::layout::{BODY, EFFECTS, MESSAGE, MODELS_PER_PAGE, PRESETS};
pub use crate::screens::{Screens, Update};
use crate::tuner::Tuner;

const MARGIN: i32 = 4;
/// The outline is in the margin, so drawing a button doesn't affect it.
const OUTLINE_MARGIN: i32 = 2;
const OUTLINE_WIDTH: u32 = 2;
/// Between a symbol and the name below it.
const SYMBOL_GAP: i32 = 4;
const TARGET_ARM: i32 = 15;

const BACKGROUND: Rgb565 = Rgb565::BLACK;
const BUTTON: Rgb565 = Rgb565::new(6, 12, 6);
const ACTIVE_BUTTON: Rgb565 = Rgb565::new(26, 24, 0);
const TEXT: Rgb565 = Rgb565::WHITE;
/// Symbols show the button's color where they have this one.
const TRANSPARENT: Rgb565 = Rgb565::BLACK;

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
    /// Sets the dial in this row.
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
    /// The slider in this row.
    Slider(usize),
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
    /// Draws the whole screen, before anything is known.
    pub fn new<D: DrawTarget<Color = Rgb565>>(display: &mut D) -> Result<Self, D::Error> {
        clear(display)?;
        let ui = Self {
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
        };
        ui.draw_presets(display)?;
        Ok(ui)
    }

    /// Updates the parts of the screen that a status affects.
    pub fn show<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        status: Status,
    ) -> Result<(), D::Error> {
        match status {
            Status::Starting => self.show_message(display, "Starting..."),
            Status::Waiting => {
                // We don't know what preset the amp will be on.
                self.show_preset(display, None)?;
                self.show_message(display, "Waiting for amp...")
            }
            Status::Connecting => {
                self.firmware = None;
                self.is_closing_tuner = false;
                self.has_tuner = true;
                self.show_message(display, "Connecting...")
            }
            Status::Connected => self.show_message(display, "Connected!"),
            Status::Received(message) => self.receive(display, message),
            Status::Done(command) => self.done(display, command),
            Status::Failed(Command::SwitchTuner(is_on)) => {
                self.is_closing_tuner = false;
                self.has_tuner &= !is_on;
                self.draw_actions(display)
            }
            // We'll be told what the amp did instead.
            Status::Failed(_) => Ok(()),
            Status::Saved(is_saved) => {
                self.save = if is_saved { Save::Idle } else { Save::Failed };
                if is_saved {
                    // We'll be told what they are now.
                    self.forget_stored();
                }
                self.draw_actions(display)
            }
        }
    }

    fn receive<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        message: Message,
    ) -> Result<(), D::Error> {
        match message {
            // Until its tone arrives.
            Message::AmpName(name) if self.tone.is_none() => self.show_message(display, &name),
            Message::AmpName(_) | Message::Done { .. } => Ok(()),
            Message::Firmware(firmware) => {
                self.firmware = Some(firmware);
                Ok(())
            }
            Message::HardwarePreset(preset) => self.show_preset(display, preset),
            Message::Tone(tone) => {
                let was_edited = self.is_edited();
                if self.stored.is_none() && !self.is_changed_early {
                    self.stored = Some(tone.clone());
                }
                self.show_tone(display, tone)?;
                self.update_save(display, was_edited)
            }
            Message::DialTurned {
                model,
                number,
                value,
            } => self.edit_tone(display, |tone| tone.turn(&model, number, value)),
            // It may have been on since before we connected.
            Message::Tuner(pitch) if !self.is_closing_tuner => {
                self.open_tuner(display)?;
                let previous = self.tuner;
                self.tuner.hear(pitch);
                match self.view {
                    View::Tuner => self.tuner.redraw(display, &previous),
                    _ => Ok(()),
                }
            }
            Message::Tuner(_) => Ok(()),
            Message::TunerSwitched(true) => self.open_tuner(display),
            Message::TunerSwitched(false) => self.close_tuner(display),
            Message::EffectSwitched { model, is_on } => {
                self.edit_tone(display, |tone| tone.switch(&model, is_on))
            }
            Message::ModelReplaced { from, to } => {
                self.edit_tone(display, |tone| tone.replace(&from, &to))
            }
        }
    }

    fn done<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        command: Command,
    ) -> Result<(), D::Error> {
        match command {
            Command::SetHardwarePreset(preset) => self.show_preset(display, Some(preset)),
            Command::SwitchEffect { model, is_on } => {
                self.edit_tone(display, |tone| tone.switch(&model, is_on))
            }
            Command::ReplaceModel { from, to } => {
                self.edit_tone(display, |tone| tone.replace(&from, &to))
            }
            Command::SetReverbType(number) => {
                self.edit_tone(display, |tone| tone.reverb_type = number)
            }
            Command::SwitchTuner(true) if !self.is_closing_tuner => self.open_tuner(display),
            Command::SwitchTuner(true) => Ok(()),
            Command::SwitchTuner(false) => {
                self.is_closing_tuner = false;
                Ok(())
            }
            // This has been shown already.
            Command::TurnDial { .. }
            // The replies to these are messages.
            | Command::GetAmpName
            | Command::GetFirmware
            | Command::GetHardwarePreset
            | Command::GetTone
            | Command::GetStoredTone(_) => Ok(()),
        }
    }

    /// Handles an input. Changes to the amp are only shown once it has made them,
    /// except for dials, as it doesn't confirm those.
    pub fn input<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        input: Input,
    ) -> Result<Option<Action>, D::Error> {
        match input {
            Input::Touch(touch) => self.touch(display, touch),
            _ if self.view == View::Tuner => self.press(display, Button::CloseTuner, Point::zero()),
            Input::Pedal(pedal) => {
                self.cancel_save(display)?;
                self.step_on(display, pedal)
            }
            Input::Knob(knob) => {
                self.cancel_save(display)?;
                self.use_knob(display, knob)
            }
        }
    }

    /// `Screens` takes care of switching to another amp.
    fn step_on<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        pedal: Pedal,
    ) -> Result<Option<Action>, D::Error> {
        let button = match pedal {
            Pedal::Short(number) => {
                let effect = EFFECTS.get(number);
                return Ok(effect.and_then(|&slot| self.toggle(slot)).map(Action::Send));
            }
            TUNER => Some(Button::Tuner),
            Pedal::Long(number) if number < PRESETS.len() => {
                NonZeroU8::new(number as u8 + 1).map(Button::Preset)
            }
            Pedal::Long(_) => None,
        };
        match button {
            Some(button) => self.press(display, button, Point::zero()),
            None => Ok(None),
        }
    }

    fn use_knob<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        knob: Knob,
    ) -> Result<Option<Action>, D::Error> {
        match (self.view, knob) {
            (View::Message | View::Tuner, _) | (View::Effects, Knob::Hold) => {}
            (View::Effects, Knob::Turn { is_right, .. }) => {
                self.outline_next_effect(display, is_right)?;
            }
            (View::Effects, Knob::Press) => match self.outlined {
                Some(slot) => self.open(display, View::Dials { slot })?,
                None => self.outline_next_effect(display, true)?,
            },
            (View::Models { .. }, Knob::Turn { is_right, .. }) => {
                let step = if is_right { 1 } else { -1 };
                self.turn_page(display, |page| page.checked_add_signed(step))?;
            }
            (View::Models { slot, .. }, Knob::Press) => {
                self.open(display, View::Dials { slot })?;
            }
            (View::Dials { .. }, Knob::Turn { is_right, is_fast }) => {
                let step = if is_fast { FAST_STEP } else { 1 };
                return self.set_dial(display, self.dial, |setting| match setting.is_switch {
                    true if setting.is_on() == is_right => setting.value,
                    true if is_right => 100,
                    true => 0,
                    false if is_right => (setting.value + step).min(100),
                    false => setting.value.saturating_sub(step),
                });
            }
            (View::Dials { slot }, Knob::Press) => {
                let count = self.settings(slot).count().max(1);
                self.outline_dial(display, (self.dial + 1) % count)?;
            }
            (View::Models { .. } | View::Dials { .. }, Knob::Hold) => {
                self.open(display, View::Effects)?;
            }
        }
        Ok(None)
    }

    /// Moves the outline along the signal chain. It starts at the amp model, and
    /// stops at the ends.
    fn outline_next_effect<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        is_right: bool,
    ) -> Result<(), D::Error> {
        let next = match self.outlined {
            None => Slot::Amp,
            Some(slot) => {
                let step = if is_right { 1 } else { -1 };
                let index = (slot as usize).checked_add_signed(step);
                let next = index.and_then(|index| Slot::ALL.get(index));
                next.copied().unwrap_or(slot)
            }
        };
        let previous = self.outlined.replace(next);
        self.move_outline(display, previous)
    }

    /// Draws the outline on the effects, if it was somewhere else.
    fn move_outline<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        previous: Option<Slot>,
    ) -> Result<(), D::Error> {
        if previous == self.outlined {
            return Ok(());
        }
        for (slot, color) in [(previous, BACKGROUND), (self.outlined, TEXT)] {
            if let Some(slot) = slot {
                draw_outline(display, layout::effect_cell(slot), color)?;
            }
        }
        Ok(())
    }

    /// Selects the dial that the knob turns.
    fn outline_dial<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        row: usize,
    ) -> Result<(), D::Error> {
        let View::Dials { slot } = self.view else {
            return Ok(());
        };
        let count = self.settings(slot).count();
        if row == self.dial || row >= count {
            return Ok(());
        }
        let previous = core::mem::replace(&mut self.dial, row);
        for (row, color) in [(previous, BACKGROUND), (row, TEXT)] {
            if row < count {
                draw_outline(display, layout::dial_cells(row, count).all(), color)?;
            }
        }
        Ok(())
    }

    fn touch<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        touch: Touch,
    ) -> Result<Option<Action>, D::Error> {
        match touch {
            Touch::Press(point) => {
                self.pressed = None;
                let dials = match self.view {
                    View::Dials { slot } => self.settings(slot).count(),
                    _ => 0,
                };
                let button = layout::button_at(self.view, dials, point);
                // Anything else means no.
                if button != Some(Button::Save) {
                    self.cancel_save(display)?;
                }
                match button {
                    Some(button) => self.press(display, button, point),
                    None => Ok(None),
                }
            }
            Touch::Move(point) => match self.pressed {
                Some(Pressed::Slider(row)) => self.slide(display, row, point),
                _ => Ok(None),
            },
            Touch::Hold => {
                if let Some(Pressed::Effect(slot)) = self.pressed {
                    self.pressed = None;
                    self.open_models(display, slot)?;
                }
                Ok(None)
            }
            Touch::Release => Ok(match self.pressed.take() {
                Some(Pressed::Effect(slot)) => self.toggle(slot).map(Action::Send),
                _ => None,
            }),
        }
    }

    fn press<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        button: Button,
        point: Point,
    ) -> Result<Option<Action>, D::Error> {
        match button {
            Button::Amp(slot) => return Ok(Some(Action::SelectAmp(slot))),
            Button::Preset(preset) => {
                return Ok(Some(Action::Send(Command::SetHardwarePreset(preset))));
            }
            Button::Effect(slot) => self.pressed = Some(Pressed::Effect(slot)),
            Button::Model(position) => {
                let command = self.choose(position);
                if command.is_some() {
                    self.open(display, View::Effects)?;
                }
                return Ok(command.map(Action::Send));
            }
            Button::Back => self.open(display, View::Effects)?,
            Button::Dials => {
                if let View::Models { slot, .. } = self.view {
                    self.open(display, View::Dials { slot })?;
                }
            }
            Button::PreviousPage => self.turn_page(display, |page| page.checked_sub(1))?,
            Button::NextPage => self.turn_page(display, |page| Some(page + 1))?,
            Button::Decrease(row) => {
                return self.turn_dial(display, row, |value| value.saturating_sub(1));
            }
            Button::Increase(row) => {
                return self.turn_dial(display, row, |value| (value + 1).min(100));
            }
            Button::Slider(row) => {
                self.pressed = Some(Pressed::Slider(row));
                return self.slide(display, row, point);
            }
            Button::Tuner if self.has_tuner && self.tone.is_some() => {
                self.is_closing_tuner = false;
                return Ok(Some(Action::Send(Command::SwitchTuner(true))));
            }
            Button::Tuner => {}
            Button::CloseTuner => {
                self.is_closing_tuner = true;
                self.close_tuner(display)?;
                return Ok(Some(Action::Send(Command::SwitchTuner(false))));
            }
            Button::Save => return self.press_save(display),
            Button::Reset => {
                let preset = self.active_preset().filter(|_| self.save != Save::Saving);
                return Ok(preset.map(|preset| Action::Send(Command::SetHardwarePreset(preset))));
            }
        }
        Ok(None)
    }

    /// Stops asking for confirmation, if we were.
    fn cancel_save<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
    ) -> Result<(), D::Error> {
        if self.save != Save::Confirming {
            return Ok(());
        }
        self.save = Save::Idle;
        self.draw_actions(display)
    }

    /// Asks for confirmation the first time.
    fn press_save<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
    ) -> Result<Option<Action>, D::Error> {
        let Some(preset) = self.active_preset() else {
            return Ok(None);
        };
        if !self.is_edited() {
            return Ok(None);
        }
        let (next, action) = match self.save {
            Save::Idle | Save::Failed => (Save::Confirming, None),
            Save::Confirming => (Save::Saving, Some(Action::Save(preset))),
            Save::Saving => return Ok(None),
        };
        self.save = next;
        self.draw_actions(display)?;
        Ok(action)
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

    /// Shows or hides the button to save, if there's something to save now, or not
    /// anymore.
    fn update_save<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        was_edited: bool,
    ) -> Result<(), D::Error> {
        if self.is_edited() == was_edited {
            return Ok(());
        }
        if self.save != Save::Saving {
            self.save = Save::Idle;
        }
        self.draw_actions(display)
    }

    /// The preset that can be saved or reset, if everything is known.
    fn active_preset(&self) -> Option<NonZeroU8> {
        self.preset.filter(|_| self.tone.is_some())
    }

    fn slide<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        row: usize,
        point: Point,
    ) -> Result<Option<Action>, D::Error> {
        self.turn_dial(display, row, |_| {
            layout::dial_cells(row, 1).value_at(point.x)
        })
    }

    /// Turns a dial by touching it. Switches always go to the other side, but not
    /// while sliding over them.
    fn turn_dial<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        row: usize,
        turn: impl Fn(u8) -> u8,
    ) -> Result<Option<Action>, D::Error> {
        self.outline_dial(display, row)?;
        self.set_dial(display, row, |setting| match setting.is_switch {
            true if setting.is_on() => 0,
            true => 100,
            false => turn(setting.value),
        })
    }

    /// Sets a dial that's on the screen.
    fn set_dial<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        row: usize,
        value: impl Fn(&Setting) -> u8,
    ) -> Result<Option<Action>, D::Error> {
        let View::Dials { slot } = self.view else {
            return Ok(None);
        };
        let Some(setting) = self.settings(slot).nth(row) else {
            return Ok(None);
        };
        if setting.is_switch {
            self.pressed = None;
        }
        let value = value(&setting);
        let Some(tone) = self.tone.as_ref().filter(|_| value != setting.value) else {
            return Ok(None);
        };
        let model = tone.effect(slot).model.clone();
        let number = setting.number;
        self.edit_tone(display, |tone| tone.turn(&model, number, value))?;
        Ok(Some(Action::Send(Command::TurnDial {
            model,
            number,
            value,
        })))
    }

    /// The dials of what's in a slot.
    fn settings(&self, slot: Slot) -> impl Iterator<Item = Setting> {
        self.tone.iter().flat_map(move |tone| settings(tone, slot))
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
    fn open_models<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        slot: Slot,
    ) -> Result<(), D::Error> {
        if self.choices(slot).count() < 2 {
            return self.open(display, View::Dials { slot });
        }
        let selected = self.choices(slot).position(|choice| choice.is_selected);
        let page = selected.unwrap_or(0) / MODELS_PER_PAGE;
        self.open(display, View::Models { slot, page })
    }

    fn open<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        view: View,
    ) -> Result<(), D::Error> {
        self.view = view;
        self.pressed = None;
        self.dial = 0;
        self.draw_body(display)
    }

    /// Shows the tuner, unless it's open already. Without a tone, there would be
    /// nothing to go back to.
    fn open_tuner<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
    ) -> Result<(), D::Error> {
        if self.view == View::Tuner || self.tone.is_none() {
            return Ok(());
        }
        self.pressed = None;
        self.tuner = Tuner::default();
        self.open(display, View::Tuner)
    }

    fn close_tuner<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
    ) -> Result<(), D::Error> {
        if self.view != View::Tuner {
            return Ok(());
        }
        self.open(display, View::Effects)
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

    fn turn_page<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        turn: impl Fn(usize) -> Option<usize>,
    ) -> Result<(), D::Error> {
        if let View::Models { slot, page } = self.view
            && let Some(page) = turn(page)
            && page < self.pages(slot)
        {
            self.open(display, View::Models { slot, page })?;
        }
        Ok(())
    }

    fn pages(&self, slot: Slot) -> usize {
        self.choices(slot).count().div_ceil(MODELS_PER_PAGE)
    }

    /// Replaces the body with a message, as there's no amp to control.
    fn show_message<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        message: &str,
    ) -> Result<(), D::Error> {
        self.tone = None;
        self.pressed = None;
        self.outlined = None;
        self.save = Save::Idle;
        self.forget_stored();
        // The tests check that all of ours fit.
        self.message = message.try_into().unwrap_or_default();
        self.draw_actions(display)?;
        if self.view == View::Message {
            self.draw_message(display)
        } else {
            self.open(display, View::Message)
        }
    }

    fn draw_message<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        draw_label(
            display,
            MESSAGE,
            BACKGROUND,
            &PROFONT_24_POINT,
            &self.message,
        )
    }

    /// Prepares for showing another amp instead. Afterwards this starts from the
    /// effects again, but the tuner stays open, as it's still on. Returns whether
    /// something else covered up the effects.
    fn leave(&mut self) -> bool {
        self.pressed = None;
        if self.save == Save::Confirming {
            self.save = Save::Idle;
        }
        if matches!(self.view, View::Models { .. } | View::Dials { .. }) {
            self.view = View::Effects;
            return true;
        }
        false
    }

    /// Draws this over another amp, except for the bar with the amps. Redrawing
    /// everything takes a while, so this keeps what's the same.
    fn draw_over<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        previous: &Self,
        is_covered: bool,
    ) -> Result<(), D::Error> {
        self.draw_actions(display)?;
        if is_covered || (self.view, previous.view) != (View::Effects, View::Effects) {
            return self.draw_body(display);
        }
        if self.preset != previous.preset {
            self.draw_presets(display)?;
        }
        self.move_outline(display, previous.outlined)?;
        self.draw_effects(display, previous.tone.as_ref())
    }

    fn show_preset<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        preset: Option<NonZeroU8>,
    ) -> Result<(), D::Error> {
        self.preset = preset;
        self.forget_stored();
        if self.save != Save::Saving {
            self.save = Save::Idle;
        }
        self.draw_actions(display)?;
        match self.view {
            View::Message | View::Effects => self.draw_presets(display),
            // They're covered up.
            View::Models { .. } | View::Dials { .. } | View::Tuner => Ok(()),
        }
    }

    /// Changes the tone in a way that isn't stored in the preset.
    fn edit_tone<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        change: impl FnOnce(&mut Tone),
    ) -> Result<(), D::Error> {
        let was_edited = self.is_edited();
        self.is_changed_early |= self.stored.is_none();
        let Some(mut tone) = self.tone.clone() else {
            return Ok(());
        };
        change(&mut tone);
        self.show_tone(display, tone)?;
        self.update_save(display, was_edited)
    }

    /// Redraws only what's different, as redrawing everything flickers.
    fn show_tone<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        tone: Tone,
    ) -> Result<(), D::Error> {
        let previous = self.tone.replace(tone);
        if self.tone == previous {
            return Ok(());
        }
        match (self.view, previous) {
            (View::Effects, Some(previous)) => self.draw_effects(display, Some(&previous)),
            (View::Dials { slot }, Some(previous)) => self.redraw_dials(display, slot, &previous),
            (View::Tuner, _) => Ok(()),
            (View::Models { .. } | View::Dials { .. }, _) => self.draw_body(display),
            (View::Message | View::Effects, _) => {
                self.open(display, View::Effects)?;
                self.draw_actions(display)
            }
        }
    }

    fn draw_body<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        BODY.into_styled(PrimitiveStyle::with_fill(BACKGROUND))
            .draw(display)?;
        match self.view {
            View::Message => {
                self.draw_presets(display)?;
                self.draw_message(display)
            }
            View::Effects => {
                self.draw_presets(display)?;
                self.draw_effects(display, None)?;
                self.move_outline(display, None)
            }
            View::Models { slot, page } => self.draw_models(display, slot, page),
            View::Dials { slot } => self.draw_dials(display, slot),
            View::Tuner => self.tuner.draw(display),
        }
    }

    fn draw_dials<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        slot: Slot,
    ) -> Result<(), D::Error> {
        let count = self.settings(slot).count();
        for (row, setting) in self.settings(slot).enumerate() {
            setting.draw(display, row, count)?;
            if row == self.dial {
                draw_outline(display, layout::dial_cells(row, count).all(), TEXT)?;
            }
        }
        draw_navigation(display, Button::Back, "Back")?;
        let name = self.tone.as_ref().map_or("", |tone| name(tone, slot));
        let font = fitting_font(&[&PROFONT_24_POINT, &PROFONT_18_POINT], name, layout::TITLE);
        draw_label(display, layout::TITLE, BACKGROUND, font, name)
    }

    /// Draws the dials that differ from the previous ones.
    fn redraw_dials<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        slot: Slot,
        previous: &Tone,
    ) -> Result<(), D::Error> {
        let count = self.settings(slot).count();
        let is_same_model = self
            .tone
            .as_ref()
            .is_some_and(|tone| name(tone, slot) == name(previous, slot));
        if !is_same_model || settings(previous, slot).count() != count {
            return self.draw_body(display);
        }
        let changes = self.settings(slot).zip(settings(previous, slot));
        for (row, (setting, previous)) in changes.enumerate() {
            if setting != previous {
                setting.redraw(display, &previous, row, count)?;
            }
        }
        Ok(())
    }

    /// Draws the buttons to the right of the amps, as far as there's a use for
    /// them.
    fn draw_actions<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        let save = match self.save {
            Save::Idle => "Save",
            Save::Confirming => "Sure?",
            Save::Saving => "Saving",
            Save::Failed => "Failed",
        };
        let has_preset = self.active_preset().is_some();
        let is_saving = self.save == Save::Saving;
        for button in layout::ACTIONS {
            let (label, is_offered) = match button {
                Button::Tuner => ("Tuner", self.has_tuner && self.tone.is_some()),
                Button::Save => (save, has_preset && (is_saving || self.is_edited())),
                _ => ("Reset", has_preset),
            };
            let (label, color) = match is_offered {
                true => (label, button_color(button == Button::Save && !is_saving)),
                false => ("", BACKGROUND),
            };
            let area = layout::action_cell(button).offset(-MARGIN);
            draw_label(display, area, color, &PROFONT_12_POINT, label)?;
        }
        Ok(())
    }

    /// Draws the amp model and the effects that differ from the previous ones.
    fn draw_effects<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        previous: Option<&Tone>,
    ) -> Result<(), D::Error> {
        let Some(tone) = &self.tone else {
            return Ok(());
        };
        if previous.is_none_or(|previous| previous.name != tone.name) {
            let fonts = [&PROFONT_24_POINT, &PROFONT_14_POINT, &PROFONT_12_POINT];
            let font = fitting_font(&fonts, &tone.name, layout::NAME);
            draw_label(display, layout::NAME, BACKGROUND, font, &tone.name)?;
        }
        for slot in Slot::ALL {
            let effect = tone.effect(slot);
            let is_same = previous.is_some_and(|previous| {
                previous.effect(slot) == effect
                    && (slot != Slot::Reverb || previous.reverb_type == tone.reverb_type)
            });
            if is_same {
                continue;
            }
            let name = name(tone, slot);
            let area = layout::effect_cell(slot).offset(-MARGIN);
            let color = button_color(effect.is_on);
            let fonts = match slot {
                Slot::Amp => &AMP_FONTS,
                _ => &EFFECT_FONTS,
            };
            draw_effect(
                display,
                area,
                color,
                symbols::in_use(tone, slot),
                name,
                fonts,
            )?;
        }
        Ok(())
    }

    fn draw_models<D: DrawTarget<Color = Rgb565>>(
        &self,
        display: &mut D,
        slot: Slot,
        page: usize,
    ) -> Result<(), D::Error> {
        let choices = self
            .choices(slot)
            .skip(page * MODELS_PER_PAGE)
            .take(MODELS_PER_PAGE);
        for (position, choice) in choices.enumerate() {
            let area = layout::model_cell(position).offset(-MARGIN);
            let color = button_color(choice.is_selected);
            let font = fitting_font(&[&PROFONT_14_POINT, &PROFONT_12_POINT], choice.name, area);
            draw_label(display, area, color, font, choice.name)?;
        }
        let buttons = [
            (Button::Back, "Back", true),
            (Button::Dials, "Dials", true),
            (Button::PreviousPage, "<", page > 0),
            (Button::NextPage, ">", page + 1 < self.pages(slot)),
        ];
        for (button, label, is_shown) in buttons {
            if is_shown {
                draw_navigation(display, button, label)?;
            }
        }
        Ok(())
    }

    fn draw_presets<D: DrawTarget<Color = Rgb565>>(&self, display: &mut D) -> Result<(), D::Error> {
        for (index, label) in PRESETS.into_iter().enumerate() {
            let is_active = self
                .preset
                .is_some_and(|preset| usize::from(preset.get()) == index + 1);
            let area = layout::preset_cell(index).offset(-MARGIN);
            let color = button_color(is_active);
            draw_label(display, area, color, &PROFONT_24_POINT, label)?;
        }
        Ok(())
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

/// What to call what's in a slot.
fn name(tone: &Tone, slot: Slot) -> &str {
    match slot {
        Slot::Reverb => REVERB_TYPES
            .get(usize::from(tone.reverb_type))
            .copied()
            .unwrap_or("Reverb"),
        _ => slot.model_name(&tone.effect(slot).model),
    }
}

fn draw_navigation<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    button: Button,
    label: &str,
) -> Result<(), D::Error> {
    let area = layout::navigation_cell(button).offset(-MARGIN);
    draw_label(display, area, BUTTON, &PROFONT_24_POINT, label)
}

pub fn clear<D: DrawTarget<Color = Rgb565>>(display: &mut D) -> Result<(), D::Error> {
    display.clear(BACKGROUND)
}

/// Draws a cross to tap, for calibrating the touch screen.
pub fn draw_target<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    target: Point,
    message: &str,
) -> Result<(), D::Error> {
    clear(display)?;
    let screen = Rectangle::new(Point::zero(), SCREEN);
    draw_label(display, screen, BACKGROUND, &PROFONT_24_POINT, message)?;
    for arm in [Point::new(TARGET_ARM, 0), Point::new(0, TARGET_ARM)] {
        Line::new(target - arm, target + arm)
            .into_styled(PrimitiveStyle::with_stroke(TEXT, 3))
            .draw(display)?;
    }
    Ok(())
}

fn draw_amps<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    names: &[Option<AmpName>; SLOTS],
    selected: Option<usize>,
) -> Result<(), D::Error> {
    for (slot, name) in names.iter().enumerate() {
        let (color, name) = match name {
            Some(name) => (button_color(selected == Some(slot)), name.as_str()),
            None => (BACKGROUND, ""),
        };
        let area = layout::amp_cell(slot).offset(-MARGIN);
        let font = fitting_font(&[&PROFONT_12_POINT, &PROFONT_9_POINT], name, area);
        draw_label(display, area, color, font, name)?;
    }
    Ok(())
}

/// Draws the button of an effect or amp model: its symbol, and its name below.
fn draw_effect<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    area: Rectangle,
    color: Rgb565,
    symbol: &[u8],
    name: &str,
    fonts: &[&MonoFont<'_>],
) -> Result<(), D::Error> {
    let display = &mut display.clipped(&area);
    area.into_styled(PrimitiveStyle::with_fill(color))
        .draw(display)?;

    let lines = name_lines(name, fonts, area);
    let line_height = fonts[0].character_size.height;
    let text_height = lines.iter().flatten().count() as i32 * line_height as i32;
    // The tests check that all of the files are valid.
    let symbol = Bmp::<Rgb565>::from_slice(symbol).ok();
    let symbol_size = symbol.map_or(Size::zero(), |symbol| symbol.size());
    let height = symbol_size.height as i32 + SYMBOL_GAP + text_height;
    let center = area.center().x;
    let top = area.top_left.y + (area.size.height as i32 - height) / 2;

    if let Some(symbol) = symbol {
        let corner = Point::new(center - symbol_size.width as i32 / 2, top);
        let colors = symbol.pixels().map(|Pixel(_, pixel)| match pixel {
            TRANSPARENT => color,
            _ => pixel,
        });
        display.fill_contiguous(&Rectangle::new(corner, symbol_size), colors)?;
    }
    let mut y = top + symbol_size.height as i32 + SYMBOL_GAP;
    for line in lines.into_iter().flatten() {
        let font = fitting_font(fonts, line, area);
        let middle = Point::new(center, y + line_height as i32 / 2);
        draw_text(display, middle, Alignment::Center, font, line)?;
        y += line_height as i32;
    }
    Ok(())
}

/// For the names below symbols, from large to small.
const AMP_FONTS: [&MonoFont<'_>; 2] = [&PROFONT_18_POINT, &PROFONT_12_POINT];
const EFFECT_FONTS: [&MonoFont<'_>; 2] = [&PROFONT_12_POINT, &PROFONT_9_POINT];

/// Splits a name over two lines if it doesn't fit on one in the largest font.
fn name_lines<'a>(name: &'a str, fonts: &[&MonoFont<'_>], area: Rectangle) -> [Option<&'a str>; 2] {
    match name.split_once(' ') {
        Some((first, rest)) if !fits(fonts[0], name, area) => [Some(first), Some(rest)],
        _ => [Some(name), None],
    }
}

fn fits(font: &MonoFont<'_>, text: &str, area: Rectangle) -> bool {
    let character = font.character_size.width + font.character_spacing;
    character * text.chars().count() as u32 <= area.size.width + font.character_spacing
}

/// The largest font that some text fits in, or else the smallest one.
fn fitting_font<'a>(fonts: &[&'a MonoFont<'a>], text: &str, area: Rectangle) -> &'a MonoFont<'a> {
    let fitting = fonts.iter().find(|font| fits(font, text, area));
    fitting.unwrap_or(&fonts[fonts.len() - 1])
}

fn button_color(is_active: bool) -> Rgb565 {
    if is_active { ACTIVE_BUTTON } else { BUTTON }
}

/// Shows what the knob is for. The color of the background removes it.
fn draw_outline<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    cell: Rectangle,
    color: Rgb565,
) -> Result<(), D::Error> {
    let style = PrimitiveStyleBuilder::new()
        .stroke_color(color)
        .stroke_width(OUTLINE_WIDTH)
        .stroke_alignment(StrokeAlignment::Inside)
        .build();
    cell.offset(-OUTLINE_MARGIN)
        .into_styled(style)
        .draw(display)
}

/// Fills an area, with a label in the middle. Whatever doesn't fit is cut off.
fn draw_label<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    area: Rectangle,
    color: Rgb565,
    font: &MonoFont<'_>,
    label: &str,
) -> Result<(), D::Error> {
    let display = &mut display.clipped(&area);
    area.into_styled(PrimitiveStyle::with_fill(color))
        .draw(display)?;
    draw_text(display, area.center(), Alignment::Center, font, label)
}

/// Draws text next to a point, or around it.
fn draw_text<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    point: Point,
    alignment: Alignment,
    font: &MonoFont<'_>,
    text: &str,
) -> Result<(), D::Error> {
    Text::with_text_style(
        text,
        point,
        MonoTextStyle::new(font, TEXT),
        TextStyleBuilder::new()
            .alignment(alignment)
            .baseline(Baseline::Middle)
            .build(),
    )
    .draw(display)?;
    Ok(())
}

#[cfg(test)]
mod tests;
