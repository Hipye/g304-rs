//! High-level G304 handle: device + cached onboard descriptor + profile
//! sector map, mirroring the Python tool's `G304` class.

use crate::hidpp::HidppError;
use crate::onboard::{Device, OnboardInfo};

pub struct G304 {
    pub d: Device,
    pub info: OnboardInfo,
    /// Sector table from sector 0: `(sector, enabled)` per profile.
    pub headers: Vec<(u16, u8)>,
    pub ctrl: Vec<u8>,
}

impl G304 {
    pub fn new(dev_index: u8) -> Result<Self, HidppError> {
        let mut d = Device::new(dev_index)?;
        let info = d.info()?;
        let (headers, ctrl) = d.profile_headers()?;
        Ok(Self {
            d,
            info,
            headers,
            ctrl,
        })
    }

    pub fn close(&mut self) {
        self.d.close();
    }

    /// Sector number backing profile `index` (1-based, like the CLI).
    pub fn profile_sector(&self, index: usize) -> Result<u16, HidppError> {
        self.headers
            .get(index.wrapping_sub(1))
            .map(|(sector, _)| *sector)
            .ok_or_else(|| HidppError::Message(format!("no profile {index}")))
    }

    pub fn read_profile(&mut self, index: usize) -> Result<Vec<u8>, HidppError> {
        let sector = self.profile_sector(index)?;
        self.d.read_sector(sector, self.info.size)
    }

    /// Recompute the CRC and write the profile sector. Returns the finalized
    /// bytes that were sent.
    pub fn write_profile(&mut self, data: &[u8], index: usize) -> Result<Vec<u8>, HidppError> {
        let sector = self.profile_sector(index)?;
        let finalized = Device::finalize(data);
        self.d.write_sector(sector, &finalized)?;
        Ok(finalized)
    }
}
