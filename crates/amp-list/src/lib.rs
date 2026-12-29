//! Keeps track of the amps that are nearby, and which of them is selected.

#![no_std]

use spark_protocol::AmpName;

/// The most amps that are listed at once. Others are ignored.
pub const SLOTS: usize = 4;

/// How long an amp stays listed after it was last seen, in seconds.
const EXPIRY: u64 = 10;
/// The same while connected, when we only look for amps now and then.
const EXPIRY_CONNECTED: u64 = 30;

/// Shown until we know an amp's name.
const DEFAULT_NAME: &str = "Spark";

/// What an advertisement says. An amp may spread this over several.
#[derive(Clone, Copy, Default)]
pub struct Report<'a> {
    pub is_amp: bool,
    pub name: Option<&'a str>,
}

/// Amps keep their slot for as long as they're listed, so that their buttons
/// don't move.
pub struct AmpList<A> {
    slots: [Option<Amp<A>>; SLOTS],
    /// This is kept when the amp disappears, so that it's still selected if it
    /// comes back.
    selected: Option<A>,
    connected: bool,
}

struct Amp<A> {
    address: A,
    name: AmpName,
    last_seen: u64,
}

impl<A> Default for AmpList<A> {
    fn default() -> Self {
        Self {
            slots: [const { None }; SLOTS],
            selected: None,
            connected: false,
        }
    }
}

impl<A: Copy + PartialEq> AmpList<A> {
    /// Handles an advertisement. The first amp that's listed is selected, until
    /// another one is. Returns whether the names changed.
    pub fn report(&mut self, address: A, report: Report, now: u64) -> bool {
        let known = self
            .slots
            .iter_mut()
            .flatten()
            .find(|amp| amp.address == address);
        if let Some(amp) = known {
            amp.last_seen = now;
            return match report.name.map(shorten) {
                Some(name) if name != amp.name => {
                    amp.name = name;
                    true
                }
                _ => false,
            };
        }

        if !report.is_amp {
            return false;
        }
        let Some(slot) = self.slots.iter_mut().find(|slot| slot.is_none()) else {
            return false;
        };
        *slot = Some(Amp {
            address,
            name: shorten(report.name.unwrap_or(DEFAULT_NAME)),
            last_seen: now,
        });
        self.selected.get_or_insert(address);
        true
    }

    /// Tells whether we are connected to the selected amp, or about to be.
    pub fn set_connected(&mut self, connected: bool, now: u64) {
        if self.connected != connected {
            self.connected = connected;
            // Gives all of them time to be seen under the new conditions.
            for amp in self.slots.iter_mut().flatten() {
                amp.last_seen = now;
            }
        }
    }

    /// Removes amps that haven't been seen for a while, but not the one we're
    /// connected to, as it may not advertise. Returns whether any were removed.
    pub fn expire(&mut self, now: u64) -> bool {
        let (keep, expiry) = if self.connected {
            (self.selected, EXPIRY_CONNECTED)
        } else {
            (None, EXPIRY)
        };
        let mut changed = false;
        for slot in &mut self.slots {
            let expired = slot.as_ref().is_some_and(|amp| {
                Some(amp.address) != keep && now.saturating_sub(amp.last_seen) > expiry
            });
            if expired {
                *slot = None;
                changed = true;
            }
        }
        changed
    }

    /// Selects the amp in a slot. Returns whether that changed anything, which
    /// it doesn't if the slot is empty.
    pub fn select(&mut self, slot: usize) -> bool {
        let Some(Some(amp)) = self.slots.get(slot) else {
            return false;
        };
        let changed = self.selected != Some(amp.address);
        self.selected = Some(amp.address);
        changed
    }

    /// The selected amp, even if it has disappeared.
    pub fn selected(&self) -> Option<A> {
        self.selected
    }

    /// The slot of the selected amp, if it's listed.
    pub fn selected_slot(&self) -> Option<usize> {
        let selected = self.selected?;
        self.slots
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|amp| amp.address == selected))
    }

    pub fn names(&self) -> [Option<AmpName>; SLOTS] {
        self.slots
            .each_ref()
            .map(|slot| slot.as_ref().map(|amp| amp.name.clone()))
    }
}

/// Cuts off whatever doesn't fit.
fn shorten(name: &str) -> AmpName {
    let mut short = AmpName::new();
    for c in name.chars() {
        if short.push(c).is_err() {
            break;
        }
    }
    short
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;

    const AMP: Report = Report {
        is_amp: true,
        name: None,
    };

    fn named(name: &str) -> Report<'_> {
        Report {
            is_amp: false,
            name: Some(name),
        }
    }

    fn names(list: &AmpList<u8>) -> [Option<std::string::String>; SLOTS] {
        list.names()
            .map(|name| name.map(|name| name.as_str().into()))
    }

    #[test]
    fn lists_only_amps() {
        let mut list = AmpList::default();
        assert!(!list.report(1, named("Headphones"), 0));
        assert_eq!(names(&list), [None, None, None, None]);
        assert_eq!(list.selected(), None);
    }

    #[test]
    fn learns_the_name_from_a_later_report() {
        let mut list = AmpList::default();
        assert!(list.report(1, AMP, 0));
        assert_eq!(names(&list)[0].as_deref(), Some("Spark"));
        assert!(list.report(1, named("Spark 2"), 0));
        assert_eq!(names(&list)[0].as_deref(), Some("Spark 2"));
        // Nothing new.
        assert!(!list.report(1, named("Spark 2"), 0));
        assert!(!list.report(1, AMP, 0));
        assert_eq!(names(&list)[0].as_deref(), Some("Spark 2"));
    }

    #[test]
    fn ignores_amps_that_dont_fit() {
        let mut list = AmpList::default();
        for address in 0..SLOTS as u8 {
            assert!(list.report(address, AMP, 0));
        }
        assert!(!list.report(100, AMP, 0));
    }

    #[test]
    fn keeps_slots_when_others_expire() {
        let mut list = AmpList::default();
        list.report(1, named("A").with_amp(), 0);
        list.report(2, named("B").with_amp(), 5);
        assert!(!list.expire(EXPIRY));
        assert!(list.expire(EXPIRY + 1));
        assert_eq!(names(&list)[0], None);
        assert_eq!(names(&list)[1].as_deref(), Some("B"));
        // The next one takes the free slot.
        list.report(3, named("C").with_amp(), 15);
        assert_eq!(names(&list)[0].as_deref(), Some("C"));
    }

    #[test]
    fn selects() {
        let mut list = AmpList::default();
        list.report(1, AMP, 0);
        list.report(2, AMP, 0);
        // The first one is selected by default.
        assert_eq!((list.selected(), list.selected_slot()), (Some(1), Some(0)));
        assert!(!list.select(0));
        assert!(!list.select(3));
        assert!(!list.select(SLOTS));
        assert!(list.select(1));
        assert!(!list.select(1));
        assert_eq!((list.selected(), list.selected_slot()), (Some(2), Some(1)));
    }

    #[test]
    fn keeps_the_connected_amp() {
        let mut list = AmpList::default();
        list.report(1, AMP, 0);
        list.report(2, AMP, 0);
        list.select(0);
        list.set_connected(true, 0);
        // The other one is seen less often while connected.
        assert!(!list.expire(EXPIRY_CONNECTED));
        assert!(list.expire(EXPIRY_CONNECTED + 1));
        assert_eq!(list.selected_slot(), Some(0));
        assert!(!list.expire(1000));
    }

    #[test]
    fn removes_the_selected_amp_after_disconnecting() {
        let mut list = AmpList::default();
        list.report(1, AMP, 0);
        list.select(0);
        list.set_connected(true, 0);
        list.set_connected(false, 1000);
        assert!(!list.expire(1000 + EXPIRY));
        assert!(list.expire(1001 + EXPIRY));
        assert_eq!(names(&list), [None, None, None, None]);
        assert_eq!(list.selected_slot(), None);

        // It's still selected when it comes back, even in another slot.
        list.report(2, AMP, 2000);
        list.report(1, AMP, 2000);
        assert_eq!((list.selected(), list.selected_slot()), (Some(1), Some(1)));
    }

    #[test]
    fn shortens_long_names() {
        assert_eq!(shorten(&"é".repeat(20)).as_str(), "é".repeat(16));
    }

    impl Report<'_> {
        fn with_amp(self) -> Self {
            Self {
                is_amp: true,
                ..self
            }
        }
    }
}
