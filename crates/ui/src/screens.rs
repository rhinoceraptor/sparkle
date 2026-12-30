//! Keeps what's shown for each amp that we're connected to, so that switching
//! between them is instant.

use core::convert::Infallible;

use amp_list::{LINKS, SLOTS};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use spark_protocol::AmpName;

use crate::{Action, Input, NEXT_AMP, SCREEN, Status, Ui, draw_amps};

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
    /// Which slots have an amp that's nearby.
    nearby: [bool; SLOTS],
    /// The slot of the selected one, if it's nearby.
    selected: Option<usize>,
}

impl Screens {
    /// Draws the whole screen, before anything is known.
    pub fn new<D: DrawTarget<Color = Rgb565>>(display: &mut D) -> Result<Self, D::Error> {
        let hidden = || {
            let Ok(ui) = Ui::new(&mut Hidden);
            ui
        };
        let mut amps = core::array::from_fn(|_| hidden());
        amps[0] = Ui::new(display)?;
        Ok(Self {
            amps,
            shown: 0,
            nearby: [false; SLOTS],
            selected: None,
        })
    }

    pub fn show<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        update: Update,
    ) -> Result<(), D::Error> {
        match update {
            Update::Link(link, status) if link == self.shown => {
                self.amps[link].show(display, status)
            }
            Update::Link(link, status) => {
                let Ok(()) = self.amps[link].show(&mut Hidden, status);
                Ok(())
            }
            Update::Amps {
                names,
                selected,
                link,
            } => {
                self.nearby = names.each_ref().map(Option::is_some);
                self.selected = selected;
                draw_amps(display, &names, selected)?;
                if link != self.shown {
                    let is_covered = self.amps[self.shown].leave();
                    let previous = &self.amps[self.shown];
                    self.amps[link].draw_over(display, previous, is_covered)?;
                    self.shown = link;
                }
                let message = match selected {
                    Some(_) => return Ok(()),
                    None if names.iter().any(Option::is_some) => "Select an amp",
                    None => "Looking for amps...",
                };
                self.amps[link].show_message(display, message)
            }
        }
    }

    /// Returns what the input asks for, and the link of the amp that it's for.
    pub fn input<D: DrawTarget<Color = Rgb565>>(
        &mut self,
        display: &mut D,
        input: Input,
    ) -> Result<Option<(usize, Action)>, D::Error> {
        let shown = &mut self.amps[self.shown];
        let mut action = shown.input(display, input)?;
        // While the tuner is on, this only closes it.
        if input == Input::Pedal(NEXT_AMP) && action.is_none() {
            action = self.next_amp().map(Action::SelectAmp);
        }
        Ok(action.map(|action| (self.shown, action)))
    }

    /// The slot of the next amp that's nearby, if there's another one. After the
    /// last comes the first.
    fn next_amp(&self) -> Option<usize> {
        let after = self.selected.map_or(0, |selected| selected + 1);
        (after..after + SLOTS)
            .map(|slot| slot % SLOTS)
            .find(|&slot| self.nearby[slot])
            .filter(|&slot| self.selected != Some(slot))
    }
}

/// What the amps that aren't shown draw on.
struct Hidden;

impl OriginDimensions for Hidden {
    fn size(&self) -> Size {
        SCREEN
    }
}

impl DrawTarget for Hidden {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, _: I) -> Result<(), Infallible>
    where
        I: IntoIterator<Item = Pixel<Rgb565>>,
    {
        Ok(())
    }

    fn fill_contiguous<I>(&mut self, _: &Rectangle, _: I) -> Result<(), Infallible>
    where
        I: IntoIterator<Item = Rgb565>,
    {
        Ok(())
    }

    fn fill_solid(&mut self, _: &Rectangle, _: Rgb565) -> Result<(), Infallible> {
        Ok(())
    }
}
