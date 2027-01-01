//! Keeps what's shown for each amp that we're connected to, so that switching
//! between them is instant.

use amp_list::{LINKS, SLOTS};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::DrawTarget;
use spark_protocol::AmpName;

use crate::button::Buttons;
use crate::{Action, Canvas, Input, NEXT_AMP, PEDALS, Status, Touch, Ui, views};

/// Something that happened, which may have to be shown.
#[derive(Clone)]
#[allow(
    clippy::large_enum_variant,
    reason = "there's no heap, and it's only this large on the host"
)]
pub enum Update {
    Amps {
        /// The amps nearby, by slot.
        names: [Option<AmpName>; SLOTS],
        /// The slot of the selected one, if it's nearby.
        selected: Option<usize>,
        /// The link of the selected one.
        link: usize,
    },
    /// Something happened with a link's amp.
    Link(usize, Status),
}

pub struct Screens {
    pub(crate) amps: [Ui; LINKS],
    /// The link of the amp that's on the screen.
    shown: usize,
    /// The amps nearby, by slot.
    names: [Option<AmpName>; SLOTS],
    /// The slot of the selected one, if it's nearby.
    selected: Option<usize>,
}

impl Default for Screens {
    fn default() -> Self {
        Self::new()
    }
}

impl Screens {
    /// Before anything is known.
    pub fn new() -> Self {
        Self {
            amps: core::array::from_fn(|_| Ui::new()),
            shown: 0,
            names: [const { None }; SLOTS],
            selected: None,
        }
    }

    /// Draws the whole screen, but only sends what's different from the last time.
    pub fn draw<D: DrawTarget<Color = Rgb565>>(
        &self,
        canvas: &mut Canvas,
        display: &mut D,
    ) -> Result<(), D::Error> {
        views::draw(self.shown(), &self.names, self.selected, canvas, display)
    }

    /// Which footswitches' LEDs should be on: those whose effect is, on the amp that's
    /// shown.
    pub fn lights(&self) -> [bool; PEDALS] {
        self.shown().lights()
    }

    fn shown(&self) -> &Ui {
        &self.amps[self.shown]
    }

    pub fn show(&mut self, update: Update) {
        match update {
            Update::Link(link, status) => self.amps[link].show(status),
            Update::Amps {
                names,
                selected,
                link,
            } => {
                self.names = names;
                self.selected = selected;
                if link != self.shown {
                    self.amps[self.shown].leave();
                    self.shown = link;
                }
                let message = match selected {
                    Some(_) => return,
                    None if self.names.iter().any(Option::is_some) => "Select an amp",
                    None => "Looking for amps...",
                };
                self.amps[link].show_message(message);
            }
        }
    }

    /// Returns what the input asks for, and the link of the amp that it's for.
    pub fn input(&mut self, input: Input) -> Option<(usize, Action)> {
        let pressed = match input {
            Input::Touch(Touch::Press(point)) => self.buttons().at(point),
            _ => None,
        };
        let mut action = self.amps[self.shown].input(input, pressed);
        // While the tuner is on, this only closes it.
        if input == Input::Pedal(NEXT_AMP) && action.is_none() {
            action = self.next_amp().map(Action::SelectAmp);
        }
        action.map(|action| (self.shown, action))
    }

    /// Where the buttons on the screen are.
    pub(crate) fn buttons(&self) -> Buttons {
        views::buttons(self.shown(), &self.names, self.selected)
    }

    /// The slot of the next amp that's nearby, if there's another one. After the
    /// last comes the first.
    fn next_amp(&self) -> Option<usize> {
        let after = self.selected.map_or(0, |selected| selected + 1);
        (after..after + SLOTS)
            .map(|slot| slot % SLOTS)
            .find(|&slot| self.names[slot].is_some())
            .filter(|&slot| self.selected != Some(slot))
    }
}
