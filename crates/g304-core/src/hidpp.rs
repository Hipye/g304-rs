//! HID++ 2.0 transport over the Logitech receiver's vendor HID interface.
//!
//! Ported 1:1 from `hidpp.py`, whose behavior was established by probing a live
//! G304 behind receiver 046D:C53F:
//!
//! * receiver enumerates with vendor usage page 0xFF00; usage 1 is the 7-byte
//!   short channel (report id 0x10), usage 2 the 20-byte long channel (0x11)
//! * the G304 (device index 1) only answers long reports, on the usage-2 handle
//! * the first request after opening can take ~1.16 s (wireless wake-up), so
//!   the default timeout is 3000 ms; later requests answer in 25..80 ms
//! * requests are retried once because the receiver occasionally drops the
//!   first report

use std::collections::HashMap;
use std::time::{Duration, Instant};

use hidapi::{DeviceInfo, HidApi, HidDevice};

pub const VENDOR_ID: u16 = 0x046D;
pub const RECEIVER_PID: u16 = 0xC53F;

pub const SHORT_REPORT: u8 = 0x10;
pub const LONG_REPORT: u8 = 0x11;
pub const SW_ID: u8 = 0x0F;

pub const VENDOR_USAGE_PAGE: u16 = 0xFF00;
pub const USAGE_SHORT: u16 = 1;
pub const USAGE_LONG: u16 = 2;

const READ_CHUNK_MS: i32 = 100;
const READ_BUF_LEN: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum HidppError {
    #[error("HID error: {0}")]
    Hid(#[from] hidapi::HidError),

    #[error("no HID++ interface opened")]
    NoInterface,

    #[error("no response (dev=0x{dev:02x} feat=0x{feat:02x} func={func})")]
    NoResponse { dev: u8, feat: u8, func: u8 },

    #[error("HID++ error 7 (unsupported feature/function)")]
    Protocol7,

    #[error("HID++ error 9 (unsupported)")]
    Protocol9,

    #[error("feature 0x{fid:04X} not supported")]
    FeatureUnsupported { fid: u16 },

    #[error("write failed (-1)")]
    WriteFailed,

    #[error("{0}")]
    Message(String),
}

pub struct Hidpp {
    pub dev_index: u8,
    pub timeout_ms: i32,
    short: Option<HidDevice>,
    long: Option<HidDevice>,
    feature_cache: HashMap<(u16, u8), u8>,
}

impl Hidpp {
    /// Enumerate the receiver and open both vendor collections.
    pub fn connect(dev_index: u8) -> Result<Self, HidppError> {
        let api = HidApi::new()?;

        let mut short_info: Option<DeviceInfo> = None;
        let mut long_info: Option<DeviceInfo> = None;
        for info in api.device_list() {
            if info.vendor_id() != VENDOR_ID || info.usage_page() != VENDOR_USAGE_PAGE {
                continue;
            }
            match info.usage() {
                USAGE_SHORT if short_info.is_none() => short_info = Some(info.clone()),
                USAGE_LONG if long_info.is_none() => long_info = Some(info.clone()),
                _ => {}
            }
        }

        let short = match &short_info {
            Some(info) => Some(info.open_device(&api)?),
            None => None,
        };
        let long = match &long_info {
            Some(info) => Some(info.open_device(&api)?),
            None => None,
        };
        if short.is_none() && long.is_none() {
            return Err(HidppError::NoInterface);
        }

        Ok(Self {
            dev_index,
            timeout_ms: 3000,
            short,
            long,
            feature_cache: HashMap::new(),
        })
    }

    pub fn close(&mut self) {
        self.short = None;
        self.long = None;
    }

    // ---------- plumbing ----------

    fn write_long(&mut self, buf: &[u8]) -> Result<(), HidppError> {
        // Long handle first (the G304 only answers there); fall back to short.
        let mut ok = false;
        if let Some(dev) = self.long.as_ref() {
            ok = dev.write(buf).map(|n| n > 0).unwrap_or(false);
        }
        if !ok {
            if let Some(dev) = self.short.as_ref() {
                ok = dev.write(buf).map(|n| n > 0).unwrap_or(false);
            }
        }
        if ok {
            Ok(())
        } else {
            Err(HidppError::WriteFailed)
        }
    }

    fn read_one(&mut self, timeout_ms: i32) -> Option<Vec<u8>> {
        let dev = self.long.as_ref().or(self.short.as_ref())?;
        let mut buf = [0u8; READ_BUF_LEN];
        match dev.read_timeout(&mut buf, timeout_ms) {
            Ok(n) if n > 0 => Some(buf[..n].to_vec()),
            _ => None,
        }
    }

    /// Send one HID++ request and wait for its matching response.
    ///
    /// Matching is strict: report id in {0x10, 0x11}, device index, feature
    /// index and function nibble must all match, otherwise the frame is a
    /// stale/unrelated report and is skipped. Software id 0x07/0x09 means the
    /// device rejected the feature/function.
    pub fn request(
        &mut self,
        feature_index: u8,
        function: u8,
        params: &[u8],
        dev_index: Option<u8>,
    ) -> Result<Vec<u8>, HidppError> {
        let di = dev_index.unwrap_or(self.dev_index);

        let mut buf = [0u8; 20];
        buf[0] = LONG_REPORT;
        buf[1] = di;
        buf[2] = feature_index;
        buf[3] = (function << 4) | SW_ID;
        let n = params.len().min(16);
        buf[4..4 + n].copy_from_slice(&params[..n]);

        let mut deadline = Instant::now() + Duration::from_millis(self.timeout_ms as u64);
        // one retry: receivers occasionally drop the first report
        for _attempt in 0..2 {
            self.write_long(&buf)?;
            while Instant::now() < deadline {
                let Some(resp) = self.read_one(READ_CHUNK_MS) else {
                    continue;
                };
                if resp.len() < 4 {
                    continue;
                }
                if resp[0] != SHORT_REPORT && resp[0] != LONG_REPORT {
                    continue;
                }
                if resp[1] != di || resp[2] != feature_index {
                    continue;
                }
                if (resp[3] >> 4) != function {
                    continue;
                }
                match resp[3] & 0x0F {
                    0x07 => return Err(HidppError::Protocol7),
                    0x09 => return Err(HidppError::Protocol9),
                    _ => return Ok(resp),
                }
            }
            deadline = Instant::now() + Duration::from_millis(self.timeout_ms as u64);
        }

        Err(HidppError::NoResponse {
            dev: di,
            feat: feature_index,
            func: function,
        })
    }

    // ---------- root ----------

    pub fn get_feature_index(
        &mut self,
        feature_id: u16,
        dev_index: Option<u8>,
    ) -> Result<u8, HidppError> {
        let key = (feature_id, dev_index.unwrap_or(self.dev_index));
        if let Some(&idx) = self.feature_cache.get(&key) {
            return Ok(idx);
        }
        let resp = self.request(
            0x00,
            0x00,
            &[(feature_id >> 8) as u8, (feature_id & 0xFF) as u8],
            dev_index,
        )?;
        let idx = resp[4];
        self.feature_cache.insert(key, idx);
        Ok(idx)
    }

    /// Root feature, function 1: (major, minor, build) of the HID++ protocol.
    pub fn protocol_version(
        &mut self,
        dev_index: Option<u8>,
    ) -> Result<(u8, u8, u8), HidppError> {
        let resp = self.request(0x00, 0x01, &[], dev_index)?;
        Ok((resp[4], resp[5], resp[6]))
    }

    // ---------- feature set ----------

    pub fn feature_set_count(&mut self, dev_index: Option<u8>) -> Result<u8, HidppError> {
        let idx = self.get_feature_index(0x0001, dev_index)?;
        if idx == 0 {
            return Ok(0);
        }
        Ok(self.request(idx, 0x00, &[], dev_index)?[4])
    }

    pub fn feature_set_id(&mut self, i: u8, dev_index: Option<u8>) -> Result<u16, HidppError> {
        let idx = self.get_feature_index(0x0001, dev_index)?;
        if idx == 0 {
            return Ok(0);
        }
        let resp = self.request(idx, 0x01, &[i], dev_index)?;
        Ok(((resp[4] as u16) << 8) | resp[5] as u16)
    }

    pub fn device_name(&mut self, dev_index: Option<u8>) -> Result<Option<String>, HidppError> {
        let idx = self.get_feature_index(0x0005, dev_index)?;
        if idx == 0 {
            return Ok(None);
        }
        let resp = self.request(idx, 0x00, &[], dev_index)?;
        let len = resp[4] as usize;
        let raw = &resp[5..5 + len.min(resp.len().saturating_sub(5))];
        Ok(Some(String::from_utf8_lossy(raw).to_string()))
    }

    pub fn firmware_version(&mut self, dev_index: Option<u8>) -> Result<Vec<u8>, HidppError> {
        let idx = self.get_feature_index(0x0003, dev_index)?;
        if idx == 0 {
            return Ok(Vec::new());
        }
        let resp = self.request(idx, 0x00, &[], dev_index)?;
        Ok(resp[4..].to_vec())
    }

    pub fn device_type(&mut self, dev_index: Option<u8>) -> Result<Option<u8>, HidppError> {
        let idx = self.get_feature_index(0x0003, dev_index)?;
        if idx == 0 {
            return Ok(None);
        }
        let resp = self.request(idx, 0x02, &[], dev_index)?;
        Ok(Some(resp[4]))
    }
}

/// The mouse's own input collection (usage page 1, usage 2), used by `measure`
/// to time real polling intervals.
pub struct MouseInput {
    device: HidDevice,
}

impl MouseInput {
    pub fn open() -> Result<Self, HidppError> {
        let api = HidApi::new()?;
        for info in api.device_list() {
            if info.vendor_id() == VENDOR_ID && info.usage_page() == 0x0001 && info.usage() == 0x0002
            {
                return Ok(Self {
                    device: info.open_device(&api)?,
                });
            }
        }
        Err(HidppError::Message(
            "no mouse input collection found".to_string(),
        ))
    }

    pub fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize, HidppError> {
        Ok(self.device.read_timeout(buf, timeout_ms)?)
    }
}
