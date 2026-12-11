//! Button binding encode/decode.
//!
//! Wire format is 4 bytes at profile offset `32 + 4*i`:
//!   `[behavior<<4 | 0, map_type, b2, b3]`
//!
//! * SEND + BUTTON          -> mouse button (`b3` = id)
//! * SEND + MODIFIER_AND_KEY-> `b2` modifier bits, `b3` HID keycode
//! * SEND + CONSUMER_KEY    -> `b2:b3` 16-bit consumer usage
//! * FUNCTION               -> `b1` function id
//! * MACRO_EXECUTE          -> sector = `(b0 & 0x0F)<<8 | b1`, addr = `b2<<8 | b3`
//!
//! Ported 1:1 from the Python tool's `encode_button` / `decode_button`.

use crate::onboard::{
    BEH_FUNCTION, BEH_MACRO_EXECUTE, BEH_MACRO_STOP, BEH_SEND, FUNC_BATTERY_STATUS,
    FUNC_CYCLE_DPI, FUNC_CYCLE_PROFILE, FUNC_DEFAULT_DPI, FUNC_G_SHIFT, FUNC_HOST_BUTTON,
    FUNC_MODE_SWITCH, FUNC_NEXT_DPI, FUNC_NEXT_PROFILE, FUNC_NO_ACTION, FUNC_PREVIOUS_DPI,
    FUNC_PREVIOUS_PROFILE, FUNC_PROFILE_SELECT, FUNC_SCROLL_DOWN, FUNC_SCROLL_UP, FUNC_SHIFT_DPI,
    FUNC_TILT_LEFT, FUNC_TILT_RIGHT, MAP_BUTTON, MAP_CONSUMER_KEY, MAP_MODIFIER_AND_KEY,
    MAP_NO_ACTION,
};

pub const MOUSE_BUTTON_IDS: &[(&str, u8)] = &[
    ("left", 0x01),
    ("right", 0x02),
    ("middle", 0x04),
    ("back", 0x08),
    ("forward", 0x10),
    ("task", 0x20),
];

pub const FUNC_NAMES: &[(&str, u8)] = &[
    ("none", FUNC_NO_ACTION),
    ("tilt_left", FUNC_TILT_LEFT),
    ("tilt_right", FUNC_TILT_RIGHT),
    ("next_dpi", FUNC_NEXT_DPI),
    ("prev_dpi", FUNC_PREVIOUS_DPI),
    ("cycle_dpi", FUNC_CYCLE_DPI),
    ("default_dpi", FUNC_DEFAULT_DPI),
    ("shift_dpi", FUNC_SHIFT_DPI),
    ("next_profile", FUNC_NEXT_PROFILE),
    ("prev_profile", FUNC_PREVIOUS_PROFILE),
    ("cycle_profile", FUNC_CYCLE_PROFILE),
    ("g_shift", FUNC_G_SHIFT),
    ("battery", FUNC_BATTERY_STATUS),
    ("profile_select", FUNC_PROFILE_SELECT),
    ("mode_switch", FUNC_MODE_SWITCH),
    ("host", FUNC_HOST_BUTTON),
    ("scroll_down", FUNC_SCROLL_DOWN),
    ("scroll_up", FUNC_SCROLL_UP),
];

/// Modifier names in insertion order (duplicated bits: first name wins in
/// decode, exactly like the Python `seen` loop).
pub const MODIFIERS: &[(&str, u8)] = &[
    ("ctrl", 0x01),
    ("lctrl", 0x01),
    ("shift", 0x02),
    ("lshift", 0x02),
    ("alt", 0x04),
    ("lalt", 0x04),
    ("gui", 0x08),
    ("win", 0x08),
    ("meta", 0x08),
    ("rctrl", 0x10),
    ("rshift", 0x20),
    ("ralt", 0x40),
    ("rgui", 0x80),
];

pub const KEYS: &[(&str, u8)] = &[
    ("a", 0x04),
    ("b", 0x05),
    ("c", 0x06),
    ("d", 0x07),
    ("e", 0x08),
    ("f", 0x09),
    ("g", 0x0A),
    ("h", 0x0B),
    ("i", 0x0C),
    ("j", 0x0D),
    ("k", 0x0E),
    ("l", 0x0F),
    ("m", 0x10),
    ("n", 0x11),
    ("o", 0x12),
    ("p", 0x13),
    ("q", 0x14),
    ("r", 0x15),
    ("s", 0x16),
    ("t", 0x17),
    ("u", 0x18),
    ("v", 0x19),
    ("w", 0x1A),
    ("x", 0x1B),
    ("y", 0x1C),
    ("z", 0x1D),
    ("1", 0x1E),
    ("2", 0x1F),
    ("3", 0x20),
    ("4", 0x21),
    ("5", 0x22),
    ("6", 0x23),
    ("7", 0x24),
    ("8", 0x25),
    ("9", 0x26),
    ("0", 0x27),
    ("enter", 0x28),
    ("esc", 0x29),
    ("escape", 0x29),
    ("backspace", 0x2A),
    ("tab", 0x2B),
    ("space", 0x2C),
    ("minus", 0x2D),
    ("equal", 0x2E),
    ("leftbracket", 0x2F),
    ("rightbracket", 0x30),
    ("backslash", 0x31),
    ("semicolon", 0x33),
    ("quote", 0x34),
    ("grave", 0x35),
    ("comma", 0x36),
    ("dot", 0x37),
    ("slash", 0x38),
    ("capslock", 0x39),
    ("f1", 0x3A),
    ("f2", 0x3B),
    ("f3", 0x3C),
    ("f4", 0x3D),
    ("f5", 0x3E),
    ("f6", 0x3F),
    ("f7", 0x40),
    ("f8", 0x41),
    ("f9", 0x42),
    ("f10", 0x43),
    ("f11", 0x44),
    ("f12", 0x45),
    ("insert", 0x49),
    ("home", 0x4A),
    ("pageup", 0x4B),
    ("delete", 0x4C),
    ("end", 0x4D),
    ("pagedown", 0x4E),
    ("right", 0x4F),
    ("left", 0x50),
    ("down", 0x51),
    ("up", 0x52),
    ("printscreen", 0x46),
    ("scrolllock", 0x47),
    ("pause", 0x48),
];

pub const CONSUMER: &[(&str, u16)] = &[
    ("vol_up", 0x00E9),
    ("vol_down", 0x00EA),
    ("mute", 0x00E2),
    ("play_pause", 0x00CD),
    ("next", 0x00B5),
    ("prev", 0x00B6),
    ("stop", 0x00B7),
    ("calculator", 0x0192),
    ("home", 0x0223),
    ("email", 0x018A),
    ("search", 0x0221),
    ("back", 0x0224),
    ("forward", 0x0225),
    ("refresh", 0x0227),
    ("brightness_up", 0x006F),
    ("brightness_down", 0x0070),
];

pub const BUTTON_INDEX_NAMES: &[&str] = &["left", "right", "middle", "back", "forward", "dpi"];

// ---------- lookups ----------

pub fn mouse_button_id(name: &str) -> Option<u8> {
    MOUSE_BUTTON_IDS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
}

pub fn modifier_bit(name: &str) -> Option<u8> {
    MODIFIERS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

pub fn key_code(name: &str) -> Option<u8> {
    KEYS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

pub fn consumer_usage(name: &str) -> Option<u16> {
    CONSUMER.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

pub fn func_value(name: &str) -> Option<u8> {
    FUNC_NAMES.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

fn consumer_name(usage: u16) -> String {
    CONSUMER
        .iter()
        .find(|(_, v)| *v == usage)
        .map(|(n, _)| (*n).to_string())
        .unwrap_or_else(|| format!("0x{usage:04x}"))
}

fn func_name(value: u8) -> String {
    FUNC_NAMES
        .iter()
        .find(|(_, v)| *v == value)
        .map(|(n, _)| (*n).to_string())
        .unwrap_or_else(|| format!("0x{value:02x}"))
}

/// Python builds the reverse map with a dict comprehension, so for duplicated
/// key codes (esc/escape) the *last* name wins.
fn key_name(code: u8) -> String {
    let mut name: Option<&str> = None;
    for (n, v) in KEYS {
        if *v == code {
            name = Some(n);
        }
    }
    name.map(|s| s.to_string()).unwrap_or_else(|| format!("0x{code:02x}"))
}

// ---------- key spec ----------

/// Parse `ctrl+shift+c` into `(modifier bits, HID keycode)`.
pub fn parse_key(spec: &str) -> Result<(u8, u8), String> {
    let parts: Vec<&str> = spec.split('+').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return Err(format!("empty key spec {spec:?}"));
    }
    let mut mods = 0u8;
    for m in &parts[..parts.len() - 1] {
        let bit = modifier_bit(m).ok_or_else(|| format!("unknown modifier {m:?}"))?;
        mods |= bit;
    }
    let key = key_code(parts[parts.len() - 1])
        .ok_or_else(|| format!("unknown key {:?}", parts[parts.len() - 1]))?;
    Ok((mods, key))
}

// ---------- encode / decode ----------

pub fn encode_button(spec: &str) -> Result<[u8; 4], String> {
    let s = spec.trim().to_lowercase();
    if s == "none" {
        return Ok([0x80, MAP_NO_ACTION, 0xFF, 0xFF]);
    }
    let (kind, arg) = match s.split_once(':') {
        Some((k, a)) => (k, a),
        None => (s.as_str(), ""),
    };
    match kind {
        "key" => {
            let bid = mouse_button_id(arg).ok_or_else(|| {
                format!(
                    "unknown mouse button {arg:?}; choose from left/right/middle/back/forward/task"
                )
            })?;
            Ok([(BEH_SEND << 4), MAP_BUTTON, 0x00, bid])
        }
        "combo" => {
            let (mods, kc) = parse_key(arg)?;
            Ok([(BEH_SEND << 4), MAP_MODIFIER_AND_KEY, mods, kc])
        }
        "consumer" => {
            let usage =
                consumer_usage(arg).ok_or_else(|| format!("unknown consumer key {arg:?}"))?;
            Ok([
                (BEH_SEND << 4),
                MAP_CONSUMER_KEY,
                (usage >> 8) as u8,
                usage as u8,
            ])
        }
        "func" => {
            let fv = func_value(arg).ok_or_else(|| format!("unknown function {arg:?}"))?;
            Ok([(BEH_FUNCTION << 4), fv, 0xFF, 0x00])
        }
        _ => Err(format!(
            "bad button spec {spec:?}; use key:..., combo:mod+key, consumer:..., func:..., or none"
        )),
    }
}

pub fn decode_button(b: &[u8]) -> String {
    let beh = b[0] >> 4;
    match beh {
        BEH_SEND => {
            let mt = b[1];
            match mt {
                MAP_BUTTON => {
                    let val = ((b[2] as u16) << 8) | b[3] as u16;
                    let name = MOUSE_BUTTON_IDS
                        .iter()
                        .find(|(_, v)| *v as u16 == val)
                        .map(|(n, _)| (*n).to_string())
                        .unwrap_or_else(|| format!("0x{val:04x}"));
                    format!("key:{name}")
                }
                MAP_MODIFIER_AND_KEY => {
                    let mods = b[2];
                    let mut names: Vec<String> = Vec::new();
                    let mut seen = 0u8;
                    for (name, bit) in MODIFIERS {
                        if mods & bit != 0 && seen & bit == 0 {
                            names.push((*name).to_string());
                            seen |= bit;
                        }
                    }
                    names.push(key_name(b[3]));
                    format!("combo:{}", names.join("+"))
                }
                MAP_CONSUMER_KEY => {
                    let val = ((b[2] as u16) << 8) | b[3] as u16;
                    format!("consumer:{}", consumer_name(val))
                }
                MAP_NO_ACTION => "none".to_string(),
                t => format!("send(type={t})"),
            }
        }
        BEH_FUNCTION => format!("func:{}", func_name(b[1])),
        BEH_MACRO_EXECUTE => {
            let sector = (((b[0] & 0x0F) as u16) << 8) | b[1] as u16;
            let addr = ((b[2] as u16) << 8) | b[3] as u16;
            format!("macro(sector={sector}, addr={addr})")
        }
        BEH_MACRO_STOP => "stop_macro".to_string(),
        0x2 => "stop_all_macros".to_string(),
        0xF => "disabled".to_string(),
        _ => format!("raw:{}", crate::hex(b)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encode_macro_binding;

    fn dec_enc(spec: &str, expect_hex: &str) {
        let enc = encode_button(spec).unwrap();
        assert_eq!(crate::hex(&enc), expect_hex, "encode {spec}");
        assert_eq!(decode_button(&enc), spec, "decode {spec}");
    }

    #[test]
    fn button_roundtrip() {
        dec_enc("none", "8000ffff");
        dec_enc("key:back", "80010008");
        dec_enc("combo:ctrl+shift+c", "80020306");
        dec_enc("consumer:vol_up", "800300e9");
        dec_enc("func:cycle_dpi", "9005ff00");
    }

    #[test]
    fn decode_raw_fallback() {
        assert_eq!(decode_button(&[0x55, 0x55, 0x55, 0x55]), "raw:55555555");
    }

    #[test]
    fn decode_button_uses_16bit_value() {
        // Python looks up the full 16-bit value, so b[2] != 0 must not
        // collapse onto a valid 8-bit button id.
        assert_eq!(decode_button(&[0x80, 0x01, 0x01, 0x08]), "key:0x0108");
    }

    #[test]
    fn macro_binding() {
        // sector 2, addr 0
        let b = encode_macro_binding(2, 0);
        assert_eq!(crate::hex(&b), "00020000");
    }
}
