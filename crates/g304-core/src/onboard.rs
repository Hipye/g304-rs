//! Onboard profile memory (feature 0x8100) read/write and shared constants.
//!
//! Ported 1:1 from `core.py`. All device configuration (DPI, report rate,
//! buttons, macros) lives in sector memory; there is no `0x2201 AdjustableDpi`
//! on the G304.

use crate::hidpp::{Hidpp, HidppError};

// ---- 0x8100 function ids (wire nibble) ----
pub const FN_GET_DESCR: u8 = 0x00;
pub const FN_SET_MODE: u8 = 0x01;
pub const FN_GET_MODE: u8 = 0x02;
pub const FN_SET_CURRENT_PROFILE: u8 = 0x03;
pub const FN_GET_CURRENT_PROFILE: u8 = 0x04;
pub const FN_MEMORY_READ: u8 = 0x05;
pub const FN_MEMORY_ADDR_WRITE: u8 = 0x06;
pub const FN_MEMORY_WRITE: u8 = 0x07;
pub const FN_MEMORY_WRITE_END: u8 = 0x08;
pub const FN_EXECUTE_MACRO: u8 = 0x09;
pub const FN_GET_CRC: u8 = 0x0A;
pub const FN_GET_ACTIVE_RESOLUTION: u8 = 0x0B;
pub const FN_SET_ACTIVE_RESOLUTION: u8 = 0x0C;

// ---- button behavior nibbles ----
pub const BEH_MACRO_EXECUTE: u8 = 0x0;
pub const BEH_MACRO_STOP: u8 = 0x1;
pub const BEH_SEND: u8 = 0x8;
pub const BEH_FUNCTION: u8 = 0x9;

// ---- button map types ----
pub const MAP_NO_ACTION: u8 = 0x0;
pub const MAP_BUTTON: u8 = 0x1;
pub const MAP_MODIFIER_AND_KEY: u8 = 0x2;
pub const MAP_CONSUMER_KEY: u8 = 0x3;

// ---- FUNCTION behavior values ----
pub const FUNC_NO_ACTION: u8 = 0x0;
pub const FUNC_TILT_LEFT: u8 = 0x1;
pub const FUNC_TILT_RIGHT: u8 = 0x2;
pub const FUNC_NEXT_DPI: u8 = 0x3;
pub const FUNC_PREVIOUS_DPI: u8 = 0x4;
pub const FUNC_CYCLE_DPI: u8 = 0x5;
pub const FUNC_DEFAULT_DPI: u8 = 0x6;
pub const FUNC_SHIFT_DPI: u8 = 0x7;
pub const FUNC_NEXT_PROFILE: u8 = 0x8;
pub const FUNC_PREVIOUS_PROFILE: u8 = 0x9;
pub const FUNC_CYCLE_PROFILE: u8 = 0xA;
pub const FUNC_G_SHIFT: u8 = 0xB;
pub const FUNC_BATTERY_STATUS: u8 = 0xC;
pub const FUNC_PROFILE_SELECT: u8 = 0xD;
pub const FUNC_MODE_SWITCH: u8 = 0xE;
pub const FUNC_HOST_BUTTON: u8 = 0xF;
pub const FUNC_SCROLL_DOWN: u8 = 0x10;
pub const FUNC_SCROLL_UP: u8 = 0x11;

/// CRC-16/CCITT-FALSE: poly 0x1021, init 0xFFFF, MSB-first, no final xor.
/// Matches the device-computed CRCs stored in the last two bytes of each sector.
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            if crc & 0x8000 != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

#[derive(Clone, Debug)]
pub struct OnboardInfo {
    pub memory: u8,
    pub profile: u8,
    /// Macro storage sector reported by the device ("macro" in the wire descr).
    pub macro_slot: u8,
    pub count: u8,
    pub oob: u8,
    pub buttons: u8,
    pub sectors: u8,
    pub size: usize,
    pub shift: u8,
    pub gbuttons: u8,
}

pub struct Device {
    pub h: Hidpp,
    info: Option<OnboardInfo>,
}

impl Device {
    pub fn new(dev_index: u8) -> Result<Self, HidppError> {
        let h = Hidpp::connect(dev_index)?;
        Ok(Self { h, info: None })
    }

    pub fn close(&mut self) {
        self.h.close();
    }

    /// Request a feature by id; strips the 4-byte HID++ header from the reply.
    pub fn req(&mut self, fid: u16, function: u8, params: &[u8]) -> Result<Vec<u8>, HidppError> {
        let idx = self.h.get_feature_index(fid, None)?;
        if idx == 0 {
            return Err(HidppError::FeatureUnsupported { fid });
        }
        let resp = self.h.request(idx, function, params, None)?;
        Ok(resp[4..].to_vec())
    }

    // ---------- mode / profile ----------

    pub fn info(&mut self) -> Result<OnboardInfo, HidppError> {
        if let Some(ref i) = self.info {
            return Ok(i.clone());
        }
        let p = self.req(0x8100, FN_GET_DESCR, &[])?;
        if p.len() < 10 {
            return Err(HidppError::Message(
                "short onboard descriptor reply".to_string(),
            ));
        }
        let memory = p[0];
        let profile = p[1];
        let macro_slot = p[2];
        let count = p[3];
        let oob = p[4];
        let buttons = p[5];
        let sectors = p[6];
        let size = u16::from_be_bytes([p[7], p[8]]) as usize;
        let shift = p[9];
        let info = OnboardInfo {
            memory,
            profile,
            macro_slot,
            count,
            oob,
            buttons,
            sectors,
            size,
            shift,
            gbuttons: if (shift & 0x3) == 0x2 { buttons } else { 0 },
        };
        self.info = Some(info.clone());
        Ok(info)
    }

    pub fn get_mode(&mut self) -> Result<u8, HidppError> {
        Ok(self.req(0x8100, FN_GET_MODE, &[])?[0])
    }

    pub fn set_mode(&mut self, mode: u8) -> Result<u8, HidppError> {
        Ok(self.req(0x8100, FN_SET_MODE, &[mode])?[0])
    }

    pub fn get_current_profile(&mut self) -> Result<u8, HidppError> {
        Ok(self.req(0x8100, FN_GET_CURRENT_PROFILE, &[])?[0])
    }

    pub fn set_current_profile(&mut self, i: u8) -> Result<u8, HidppError> {
        Ok(self.req(0x8100, FN_SET_CURRENT_PROFILE, &[i])?[0])
    }

    // ---------- sector memory ----------

    pub fn read_sector(&mut self, sector: u16, size: usize) -> Result<Vec<u8>, HidppError> {
        if size < 16 {
            return Err(HidppError::Message(
                "sector size must be at least 16 bytes".to_string(),
            ));
        }
        let mut out = Vec::with_capacity(size);
        let mut o: usize = 0;
        while o + 15 < size {
            out.extend_from_slice(&self.req(
                0x8100,
                FN_MEMORY_READ,
                &[
                    (sector >> 8) as u8,
                    sector as u8,
                    (o >> 8) as u8,
                    o as u8,
                ],
            )?);
            o += 16;
        }
        let chunk = self.req(
            0x8100,
            FN_MEMORY_READ,
            &[
                (sector >> 8) as u8,
                sector as u8,
                ((size - 16) >> 8) as u8,
                (size - 16) as u8,
            ],
        )?;
        out.extend_from_slice(&chunk[16 + o - size..]);
        Ok(out)
    }

    /// Write a full sector. The END command is silent on some sectors
    /// (the macro sector in particular), so its error is ignored.
    pub fn write_sector(&mut self, sector: u16, data: &[u8]) -> Result<(), HidppError> {
        let len = data.len();
        self.req(
            0x8100,
            FN_MEMORY_ADDR_WRITE,
            &[
                (sector >> 8) as u8,
                sector as u8,
                0,
                0,
                (len >> 8) as u8,
                len as u8,
            ],
        )?;
        let mut o = 0usize;
        while o + 1 < len {
            let end = (o + 16).min(len);
            self.req(0x8100, FN_MEMORY_WRITE, &data[o..end])?;
            o += 16;
        }
        let _ = self.req(0x8100, FN_MEMORY_WRITE_END, &[]);
        Ok(())
    }

    /// fn9: execute (or abort) a macro stored in `sector` at `offset`.
    pub fn execute_macro(&mut self, sector: u16, offset: u16) -> Result<Vec<u8>, HidppError> {
        self.req(
            0x8100,
            FN_EXECUTE_MACRO,
            &[
                (sector >> 8) as u8,
                sector as u8,
                (offset >> 8) as u8,
                offset as u8,
            ],
        )
    }

    /// fn10: device-computed CRC16 list, big-endian, starting at `start`.
    pub fn sector_crcs(&mut self, start: u16) -> Result<Vec<u16>, HidppError> {
        let r = self.req(
            0x8100,
            FN_GET_CRC,
            &[(start >> 8) as u8, start as u8],
        )?;
        Ok(r.chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect())
    }

    pub fn get_active_resolution(&mut self) -> Result<u8, HidppError> {
        Ok(self.req(0x8100, FN_GET_ACTIVE_RESOLUTION, &[])?[0])
    }

    pub fn set_active_resolution(&mut self, index: u8) -> Result<u8, HidppError> {
        Ok(self.req(0x8100, FN_SET_ACTIVE_RESOLUTION, &[index])?[0])
    }

    /// Sector 0: 4-byte entries `(sector BE16, enabled, 0)` terminated by 0xFFFF.
    pub fn profile_headers(&mut self) -> Result<(Vec<(u16, u8)>, Vec<u8>), HidppError> {
        let size = self.info()?.size;
        let ctrl = self.read_sector(0x00, size)?;
        let mut out = Vec::new();
        let mut i = 0usize;
        while i + 3 < ctrl.len() {
            let chunk = &ctrl[i..i + 4];
            if chunk[0] == 0xFF && chunk[1] == 0xFF {
                break;
            }
            let sector = u16::from_be_bytes([chunk[0], chunk[1]]);
            let enabled = chunk[2];
            out.push((sector, enabled));
            i += 4;
        }
        Ok((out, ctrl))
    }

    // ---------- profile field accessors ----------

    pub fn get_dpi_list(sector_data: &[u8]) -> [u16; 5] {
        let mut out = [0u16; 5];
        for (i, slot) in out.iter_mut().enumerate() {
            let o = 3 + i * 2;
            *slot = u16::from_le_bytes([sector_data[o], sector_data[o + 1]]);
        }
        out
    }

    pub fn set_dpi_list(sector_data: &[u8], values: &[u16]) -> Vec<u8> {
        let mut d = sector_data.to_vec();
        for i in 0..5 {
            let v = values.get(i).copied().unwrap_or(0);
            let o = 3 + i * 2;
            d[o..o + 2].copy_from_slice(&v.to_le_bytes());
        }
        d
    }

    pub fn rate_ms(sector_data: &[u8]) -> u8 {
        sector_data[0]
    }

    pub fn set_rate_ms(sector_data: &[u8], ms: u8) -> Vec<u8> {
        let mut d = sector_data.to_vec();
        d[0] = ms;
        d
    }

    pub fn buttons(sector_data: &[u8], n: usize) -> Vec<[u8; 4]> {
        (0..n)
            .map(|i| {
                let o = 32 + i * 4;
                [
                    sector_data[o],
                    sector_data[o + 1],
                    sector_data[o + 2],
                    sector_data[o + 3],
                ]
            })
            .collect()
    }

    pub fn set_button(sector_data: &[u8], idx: usize, enc: [u8; 4]) -> Vec<u8> {
        let mut d = sector_data.to_vec();
        d[32 + idx * 4..36 + idx * 4].copy_from_slice(&enc);
        d
    }

    /// Recompute the trailing CRC16 over everything except the last 2 bytes.
    pub fn finalize(sector_data: &[u8]) -> Vec<u8> {
        let mut d = sector_data.to_vec();
        let n = d.len();
        let c = crc16(&d[..n - 2]);
        d[n - 2..].copy_from_slice(&c.to_be_bytes());
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc16_ccitt_check() {
        // CRC-16/CCITT-FALSE of "123456789" is 0x29B1
        assert_eq!(crc16(b"123456789"), 0x29B1);
    }

    #[test]
    fn dpi_list_roundtrip() {
        let mut sector = vec![0u8; 208];
        sector[0] = 1; // 1 ms = 1000 Hz
        let vals: [u16; 5] = [400, 800, 2000, 2300, 6400];
        let updated = Device::set_dpi_list(&sector, &vals);
        assert_eq!(Device::get_dpi_list(&updated), vals);
        assert_eq!(Device::rate_ms(&updated), 1);
    }

    #[test]
    fn finalize_embeds_crc() {
        let sector = vec![0xABu8; 208];
        let fin = Device::finalize(&sector);
        assert_eq!(fin.len(), 208);
        let stored = u16::from_be_bytes([fin[206], fin[207]]);
        assert_eq!(stored, crc16(&fin[..206]));
    }
}
