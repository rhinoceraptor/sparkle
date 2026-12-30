//! Keeps track of the amps that are nearby, which of them we keep a connection
//! to, and which one is selected.

#![no_std]

use spark_protocol::AmpName;

/// The most amps that are listed at once. Others are ignored.
pub const SLOTS: usize = 4;

/// How many amps to stay connected to, so that switching between them is
/// instant.
pub const LINKS: usize = 2;

/// How long an amp stays listed after it was last seen, in seconds.
const EXPIRY: u64 = 10;
/// The same while connected to any, when we only look for amps now and then.
const EXPIRY_CONNECTED: u64 = 30;

/// Shown until we know an amp's name.
const DEFAULT_NAME: &str = "Spark";

/// What an advertisement says. An amp may spread this over several.
#[derive(Clone, Copy, Default)]
pub struct Report<'a> {
    pub is_amp: bool,
    pub name: Option<&'a str>,
}

/// How hard to look for amps. This takes time away from the connections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    /// There are no connections to disturb.
    Constant,
    /// The selected amp is missing, but another is connected.
    Often,
    /// There's a connection left for another amp.
    Sometimes,
    /// Only to keep the list up to date.
    Rarely,
}

/// Amps keep their slot for as long as they're listed, so that their buttons
/// don't move.
pub struct AmpList<A> {
    slots: [Option<Amp<A>>; SLOTS],
    links: [Link<A>; LINKS],
    /// The link of the selected amp.
    selected: usize,
}

/// A connection, or one that's to be made as soon as the amp is seen.
struct Link<A> {
    /// The selected one is kept when it disappears, so that it's still selected
    /// if it comes back.
    amp: Option<A>,
    is_connected: bool,
}

/// What selecting an amp did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selected {
    pub link: usize,
    /// It didn't have a link yet, and may have taken it from another amp.
    pub is_new: bool,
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
            links: [const {
                Link {
                    amp: None,
                    is_connected: false,
                }
            }; LINKS],
            selected: 0,
        }
    }
}

impl<A: Copy + PartialEq> AmpList<A> {
    /// Handles an advertisement. The first amps that are listed get the links, and
    /// the very first is selected. Returns whether the names changed.
    pub fn report(&mut self, address: A, report: Report, now: u64) -> bool {
        let changed = self.update(address, report, now);
        let is_listed = self
            .slots
            .iter()
            .flatten()
            .any(|amp| amp.address == address);
        if is_listed
            && self.link(address).is_none()
            && let Some(free) = self.links.iter_mut().find(|link| link.amp.is_none())
        {
            free.amp = Some(address);
        }
        changed
    }

    fn update(&mut self, address: A, report: Report, now: u64) -> bool {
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
        true
    }

    /// Tells whether a link's amp is connected.
    pub fn set_connected(&mut self, link: usize, is_connected: bool, now: u64) {
        if self.links[link].is_connected != is_connected {
            self.links[link].is_connected = is_connected;
            // Gives all of them time to be seen under the new conditions.
            for amp in self.slots.iter_mut().flatten() {
                amp.last_seen = now;
            }
        }
    }

    /// Removes amps that haven't been seen for a while, but not those we're
    /// connected to, as they may not advertise. Returns whether any were removed.
    pub fn expire(&mut self, now: u64) -> bool {
        let expiry = match self.search() {
            Search::Constant => EXPIRY,
            _ => EXPIRY_CONNECTED,
        };
        let links = &mut self.links;
        let mut changed = false;
        for slot in &mut self.slots {
            let expired = slot.take_if(|amp| {
                let is_connected = links
                    .iter()
                    .any(|link| link.is_connected && link.amp == Some(amp.address));
                !is_connected && now.saturating_sub(amp.last_seen) > expiry
            });
            let Some(expired) = expired else {
                continue;
            };
            changed = true;
            // Another amp can have the link, unless this one is selected.
            for (index, link) in links.iter_mut().enumerate() {
                if index != self.selected && link.amp == Some(expired.address) {
                    link.amp = None;
                }
            }
        }
        changed
    }

    /// Selects the amp in a slot. If it has no link, it gets a free one, or else
    /// the one that was selected the longest ago. Returns nothing if this changed
    /// nothing, because the slot is empty or already selected.
    pub fn select(&mut self, slot: usize) -> Option<Selected> {
        let address = self.slots.get(slot)?.as_ref()?.address;
        let known = self.link(address);
        if known == Some(self.selected) {
            return None;
        }
        // There are only two, so it's the one that isn't selected now.
        const { assert!(LINKS == 2) };
        let link = known.unwrap_or(1 - self.selected);
        if known.is_none() {
            self.links[link] = Link {
                amp: Some(address),
                is_connected: false,
            };
        }
        self.selected = link;
        Some(Selected {
            link,
            is_new: known.is_none(),
        })
    }

    /// The link that an amp has.
    pub fn link(&self, address: A) -> Option<usize> {
        self.links.iter().position(|link| link.amp == Some(address))
    }

    /// The link to connect an amp to, if we want to.
    pub fn wanted_link(&self, address: A) -> Option<usize> {
        self.link(address)
            .filter(|&link| !self.links[link].is_connected)
    }

    pub fn search(&self) -> Search {
        let connected = self.links.iter().filter(|link| link.is_connected).count();
        match connected {
            0 => Search::Constant,
            _ if !self.links[self.selected].is_connected => Search::Often,
            LINKS => Search::Rarely,
            _ => Search::Sometimes,
        }
    }

    /// The link of the selected amp.
    pub fn selected_link(&self) -> usize {
        self.selected
    }

    /// The slot of the selected amp, if it's listed.
    pub fn selected_slot(&self) -> Option<usize> {
        let selected = self.links[self.selected].amp?;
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
        assert_eq!((list.selected_slot(), list.link(1)), (None, None));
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
        for address in 1..=3 {
            list.report(address, AMP, 0);
        }
        // The first one is selected by default, and the second has a link too.
        assert_eq!((list.selected_link(), list.selected_slot()), (0, Some(0)));
        assert_eq!(
            [1, 2, 3].map(|amp| list.link(amp)),
            [Some(0), Some(1), None]
        );
        assert_eq!(list.select(0), None);
        assert_eq!(list.select(3), None);
        assert_eq!(list.select(SLOTS), None);

        let selected = |link, is_new| Some(Selected { link, is_new });
        assert_eq!(list.select(1), selected(1, false));
        assert_eq!(list.select(1), None);
        assert_eq!((list.selected_link(), list.selected_slot()), (1, Some(1)));

        // The third takes the link from the first, and then the first takes it
        // from the second.
        assert_eq!(list.select(2), selected(0, true));
        assert_eq!(
            [1, 2, 3].map(|amp| list.link(amp)),
            [None, Some(1), Some(0)]
        );
        assert_eq!(list.select(0), selected(1, true));
        assert_eq!(
            [1, 2, 3].map(|amp| list.link(amp)),
            [Some(1), None, Some(0)]
        );
    }

    #[test]
    fn a_replaced_amp_is_no_longer_connected() {
        let mut list = AmpList::default();
        for address in 1..=3 {
            list.report(address, AMP, 0);
        }
        list.set_connected(0, true, 0);
        list.set_connected(1, true, 0);
        assert_eq!([1, 2, 3].map(|amp| list.wanted_link(amp)), [None; 3]);
        list.select(2);
        assert_eq!(list.wanted_link(3), Some(1));
        assert_eq!(list.search(), Search::Often);
    }

    #[test]
    fn looks_less_once_connected() {
        let mut list = AmpList::default();
        assert_eq!(list.search(), Search::Constant);
        list.report(1, AMP, 0);
        list.report(2, AMP, 0);
        assert_eq!(list.search(), Search::Constant);
        list.set_connected(0, true, 0);
        assert_eq!(list.search(), Search::Sometimes);
        list.set_connected(1, true, 0);
        assert_eq!(list.search(), Search::Rarely);
        list.set_connected(0, false, 0);
        assert_eq!(list.search(), Search::Often);
    }

    #[test]
    fn keeps_connected_amps() {
        let mut list = AmpList::default();
        for address in 1..=3 {
            list.report(address, AMP, 0);
        }
        list.set_connected(0, true, 0);
        list.set_connected(1, true, 0);
        // The other one is seen less often while connected.
        assert!(!list.expire(EXPIRY_CONNECTED));
        assert!(list.expire(EXPIRY_CONNECTED + 1));
        assert_eq!(
            names(&list).map(|name| name.is_some()),
            [true, true, false, false]
        );
        assert!(!list.expire(1000));
    }

    #[test]
    fn frees_the_link_of_an_amp_that_disappears() {
        let mut list = AmpList::default();
        for address in 1..=3 {
            list.report(address, AMP, 0);
        }
        list.set_connected(0, true, 0);
        list.report(3, AMP, EXPIRY_CONNECTED);
        assert_eq!(list.link(3), None);
        assert!(list.expire(EXPIRY_CONNECTED + 1));
        assert_eq!(list.link(2), None);
        // The next one that's seen gets it, even if it was listed already.
        list.report(3, AMP, EXPIRY_CONNECTED + 1);
        assert_eq!(list.link(3), Some(1));
    }

    #[test]
    fn removes_the_selected_amp_after_disconnecting() {
        let mut list = AmpList::default();
        list.report(1, AMP, 0);
        list.set_connected(0, true, 0);
        list.set_connected(0, false, 1000);
        assert!(!list.expire(1000 + EXPIRY));
        assert!(list.expire(1001 + EXPIRY));
        assert_eq!(names(&list), [None, None, None, None]);
        assert_eq!(list.selected_slot(), None);

        // It's still selected when it comes back, even in another slot.
        list.report(2, AMP, 2000);
        list.report(1, AMP, 2000);
        assert_eq!((list.link(1), list.selected_slot()), (Some(0), Some(1)));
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
