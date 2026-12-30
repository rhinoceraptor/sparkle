//! What the user interface asks of an amp, on its way there.

use core::cell::RefCell;
use core::num::NonZeroU8;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use heapless::Deque;
use spark_protocol::Command;

const CAPACITY: usize = 8;

/// There's one of these for each connection.
pub struct Requests {
    /// These are dropped while the amp isn't connected.
    pub commands: Commands,
    /// The preset to store the settings in use as.
    pub save: Signal<CriticalSectionRawMutex, NonZeroU8>,
}

impl Requests {
    pub const fn new() -> Self {
        Self {
            commands: Commands::new(),
            save: Signal::new(),
        }
    }
}

/// A queue, where turning a dial further replaces what's still waiting. That
/// way the amp doesn't fall behind while a slider is dragged.
pub struct Commands {
    queue: Mutex<CriticalSectionRawMutex, RefCell<Deque<Command, CAPACITY>>>,
    added: Signal<CriticalSectionRawMutex, ()>,
}

impl Commands {
    const fn new() -> Self {
        Self {
            queue: Mutex::new(RefCell::new(Deque::new())),
            added: Signal::new(),
        }
    }

    /// Returns the command if there's no room.
    pub fn push(&self, command: Command) -> Result<(), Command> {
        self.queue.lock(|queue| {
            let mut queue = queue.borrow_mut();
            match queue.back_mut() {
                Some(last) if command.supersedes(last) => {
                    *last = command;
                    Ok(())
                }
                _ => queue.push_back(command),
            }
        })?;
        self.added.signal(());
        Ok(())
    }

    /// Waits for the next command. Only one task can do this.
    pub async fn receive(&self) -> Command {
        loop {
            if let Some(command) = self.queue.lock(|queue| queue.borrow_mut().pop_front()) {
                return command;
            }
            self.added.wait().await;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.queue.lock(|queue| queue.borrow().is_empty())
    }

    pub fn clear(&self) {
        self.queue.lock(|queue| queue.borrow_mut().clear());
    }
}
