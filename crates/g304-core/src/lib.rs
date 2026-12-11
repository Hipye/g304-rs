//! G304 (G305/G102 family) HID++ protocol library.
//!
//! Ported 1:1 from the Python reverse-engineering tool (`hidpp.py` + `core.py` +
//! `g304.py`) that was built by probing a real G304 behind a 046D:C53F
//! receiver. The wire behavior is reproduced exactly:
//!
//! * HID++ 4.2, device index 1, 26 features
//! * requests/responses travel as 20-byte LONG reports (id 0x11) on the
//!   receiver's usage-page 0xFF00 / usage 2 collection
//! * DPI / report rate / buttons / macros all live in onboard profile sectors
//!   reachable through feature 0x8100
//! * LED is driven through 0x8070 fn5 (effect 1 = on, 2 = blink)

pub mod button;
pub mod g304;
pub mod hidpp;
pub mod macros;
pub mod onboard;

pub use button::{decode_button, encode_button, BUTTON_INDEX_NAMES};
pub use g304::G304;
pub use hidpp::{Hidpp, HidppError, MouseInput};
pub use macros::{decode_macro, encode_macro, encode_macro_binding, MACRO_SECTOR};
pub use onboard::{crc16, Device, OnboardInfo};

/// Lower-case, no-separator hex (`bytes.hex()` in Python).
pub fn hex(data: &[u8]) -> String {
    let mut s = String::with_capacity(data.len() * 2);
    for b in data {
        s.push_str(&format!("{b:02x}"));
    }
    s
}
