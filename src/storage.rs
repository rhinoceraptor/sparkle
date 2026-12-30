//! Keeps settings in the last sector of the Pico's flash.

use defmt::{info, warn};
use embassy_rp::Peri;
use embassy_rp::flash::{ERASE_SIZE, Error, Flash};
use embassy_rp::mode::Blocking;
use embassy_rp::peripherals::FLASH;
use touch_calibration::{Calibration, STORED_LEN};

const FLASH_SIZE: usize = 4 * 1024 * 1024;
/// `memory.x` leaves this sector out, so that the program can't be put there.
const SETTINGS: u32 = (FLASH_SIZE - ERASE_SIZE) as u32;

pub struct Storage(Flash<'static, Blocking, FLASH_SIZE>);

impl Storage {
    pub fn new(flash: Peri<'static, FLASH>) -> Self {
        Self(Flash::new_blocking(flash))
    }

    pub fn load(&mut self) -> Option<Calibration> {
        let mut bytes = [0; STORED_LEN];
        if let Err(error) = self.0.blocking_read(SETTINGS, &mut bytes) {
            warn!("Couldn't read the calibration: {:?}", error);
            return None;
        }
        Calibration::from_bytes(&bytes)
    }

    /// Stops everything else, interrupts included, while the flash is busy.
    /// Don't use it while the radio is running.
    pub fn save(&mut self, calibration: Calibration) {
        match self.write(&calibration.to_bytes()) {
            Ok(()) => info!("Saved the calibration"),
            // It still works until the power is turned off.
            Err(error) => warn!("Couldn't save the calibration: {:?}", error),
        }
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.0
            .blocking_erase(SETTINGS, SETTINGS + ERASE_SIZE as u32)?;
        self.0.blocking_write(SETTINGS, bytes)
    }
}
