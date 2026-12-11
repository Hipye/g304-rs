//! Macro record encode/decode (3-byte records).
//!
//! Layout established by probing a real G304: `[type][modifier/b2][keycode/b3]`,
//! delays big-endian. The sector ends with an `END` record; the firmware also
//! treats trailing 0xFF padding as a stop sentinel (macro length is capped at
//! `sector_size - 16` so that padding survives).
//!
//! Ported 1:1 from the Python tool's `encode_macro` / `decode_macro`.

use crate::button::{consumer_usage, mouse_button_id, KEYS, MODIFIERS};
use crate::onboard::{BEH_MACRO_EXECUTE, BEH_MACRO_STOP, MAP_NO_ACTION};

pub const MACRO_SECTOR: u16 = 2;

pub const MACRO_NOOP: u8 = 0x00;
pub const MACRO_WAIT_RELEASE: u8 = 0x01;
pub const MACRO_REPEAT_PRESSED: u8 = 0x02;
pub const MACRO_REPEAT_UNTIL_CANCEL: u8 = 0x03;
pub const MACRO_DELAY: u8 = 0x40;
pub const MACRO_BUTTON_DOWN: u8 = 0x41;
pub const MACRO_BUTTON_UP: u8 = 0x42;
pub const MACRO_KEY_PRESS: u8 = 0x43;
pub const MACRO_KEY_RELEASE: u8 = 0x44;
pub const MACRO_CONS_DOWN: u8 = 0x45;
pub const MACRO_CONS_UP: u8 = 0x46;
/// Ignored by G304 firmware regardless of byte order; decoded for completeness.
pub const MACRO_JUMP: u8 = 0x60;
pub const MACRO_END: u8 = 0xFF;

/// Build the 4-byte button binding that triggers `sector`:`address`.
pub fn encode_macro_binding(sector: u16, address: u16) -> [u8; 4] {
    [
        ((BEH_MACRO_EXECUTE << 4) | ((sector >> 8) & 0x0F) as u8),
        (sector & 0xFF) as u8,
        ((address >> 8) & 0xFF) as u8,
        (address & 0xFF) as u8,
    ]
}

/// Binding that maps a button back to "no action" (used by `macro clear`).
pub fn no_action_binding() -> [u8; 4] {
    [0x80, MAP_NO_ACTION, 0xFF, 0xFF]
}

/// Sentinel binding reserved for the Python tool's stop path.
pub fn stop_binding() -> [u8; 4] {
    [(BEH_MACRO_STOP << 4), 0, 0, 0]
}

fn push_key_pair(out: &mut Vec<u8>, mods: u8, kc: u8, press: bool, release: bool) {
    if press {
        out.extend_from_slice(&[MACRO_KEY_PRESS, mods, kc]);
    }
    if release {
        out.extend_from_slice(&[MACRO_KEY_RELEASE, mods, kc]);
    }
}

/// Parse tokens such as `delay:100`, `key:ctrl+c`, `press:a`, `release:a`,
/// `down:left`, `up:left`, `cons:vol_up`, `consup:vol_up`,
/// `wait_release`, `repeat`, `repeat_until_cancel`, `noop`.
pub fn encode_macro(steps: &[&str]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for tok in steps {
        let (kind, arg) = match tok.split_once(':') {
            Some((k, a)) => (k, a),
            None => (*tok, ""),
        };
        match kind.to_lowercase().as_str() {
            "delay" => {
                let ms: u16 = arg
                    .parse()
                    .map_err(|_| format!("bad delay value {arg:?}"))?;
                out.push(MACRO_DELAY);
                out.extend_from_slice(&ms.to_be_bytes());
            }
            "noop" => out.extend_from_slice(&[MACRO_NOOP, 0, 0]),
            "wait_release" => out.extend_from_slice(&[MACRO_WAIT_RELEASE, 0, 0]),
            "repeat" => out.extend_from_slice(&[MACRO_REPEAT_PRESSED, 0, 0]),
            "repeat_until_cancel" => out.extend_from_slice(&[MACRO_REPEAT_UNTIL_CANCEL, 0, 0]),
            "key" => {
                let (mods, kc) = crate::button::parse_key(arg)?;
                push_key_pair(&mut out, mods, kc, true, true);
            }
            "press" => {
                let (mods, kc) = crate::button::parse_key(arg)?;
                push_key_pair(&mut out, mods, kc, true, false);
            }
            "release" => {
                let (mods, kc) = crate::button::parse_key(arg)?;
                push_key_pair(&mut out, mods, kc, false, true);
            }
            "down" | "up" => {
                let bid = mouse_button_id(arg)
                    .ok_or_else(|| format!("unknown mouse button {arg:?}"))?;
                let t = if kind.eq_ignore_ascii_case("down") {
                    MACRO_BUTTON_DOWN
                } else {
                    MACRO_BUTTON_UP
                };
                out.extend_from_slice(&[t, 0, bid]);
            }
            "cons" | "consdown" => {
                let cv =
                    consumer_usage(arg).ok_or_else(|| format!("unknown consumer key {arg:?}"))?;
                out.extend_from_slice(&[MACRO_CONS_DOWN, (cv >> 8) as u8, cv as u8]);
            }
            "consup" => {
                let cv =
                    consumer_usage(arg).ok_or_else(|| format!("unknown consumer key {arg:?}"))?;
                out.extend_from_slice(&[MACRO_CONS_UP, (cv >> 8) as u8, cv as u8]);
            }
            _ => return Err(format!("bad macro token {tok:?}")),
        }
    }
    out.extend_from_slice(&[MACRO_END, 0, 0]);
    Ok(out)
}

fn modifier_names(mods: u8) -> Vec<&'static str> {
    let mut names = Vec::new();
    let mut seen = 0u8;
    for (name, bit) in MODIFIERS {
        if mods & bit != 0 && seen & bit == 0 {
            names.push(*name);
            seen |= bit;
        }
    }
    names
}

fn key_name(code: u8) -> String {
    let mut name: Option<&str> = None;
    for (n, v) in KEYS {
        if *v == code {
            name = Some(n);
        }
    }
    name.map(|s| s.to_string()).unwrap_or_else(|| format!("0x{code:02x}"))
}

fn mouse_button_name(id: u8) -> String {
    crate::button::MOUSE_BUTTON_IDS
        .iter()
        .find(|(_, v)| *v == id)
        .map(|(n, _)| (*n).to_string())
        .unwrap_or_else(|| format!("0x{id:02x}"))
}

fn consumer_name(usage: u16) -> String {
    crate::button::CONSUMER
        .iter()
        .find(|(_, v)| *v == usage)
        .map(|(n, _)| (*n).to_string())
        .unwrap_or_else(|| format!("0x{usage:04x}"))
}

/// Decode records until END. NOOP and the 1-byte control commands consume a
/// single byte; everything else consumes three.
pub fn decode_macro(data: &[u8]) -> Vec<String> {
    let mut steps = Vec::new();
    let mut i = 0usize;
    while i < data.len() {
        let t = data[i];
        match t {
            MACRO_END => {
                steps.push("end".to_string());
                break;
            }
            MACRO_NOOP => {
                i += 1;
                continue;
            }
            MACRO_WAIT_RELEASE => {
                steps.push("wait_release".to_string());
                i += 1;
                continue;
            }
            MACRO_REPEAT_PRESSED => {
                steps.push("repeat_while_pressed".to_string());
                i += 1;
                continue;
            }
            MACRO_REPEAT_UNTIL_CANCEL => {
                steps.push("repeat_until_cancel".to_string());
                i += 1;
                continue;
            }
            MACRO_JUMP => {
                steps.push("jump(ignored by G304)".to_string());
                i += 3;
                continue;
            }
            MACRO_DELAY => {
                if i + 2 >= data.len() {
                    break;
                }
                let ms = u16::from_be_bytes([data[i + 1], data[i + 2]]);
                steps.push(format!("delay:{ms}"));
            }
            MACRO_KEY_PRESS | MACRO_KEY_RELEASE => {
                if i + 2 >= data.len() {
                    break;
                }
                let mods = data[i + 1];
                let kc = data[i + 2];
                let mut names: Vec<String> =
                    modifier_names(mods).into_iter().map(|s| s.to_string()).collect();
                names.push(key_name(kc));
                let verb = if t == MACRO_KEY_PRESS {
                    "press"
                } else {
                    "release"
                };
                steps.push(format!("{verb}:{}", names.join("+")));
            }
            MACRO_BUTTON_DOWN | MACRO_BUTTON_UP => {
                if i + 2 >= data.len() {
                    break;
                }
                let name = mouse_button_name(data[i + 2]);
                let verb = if t == MACRO_BUTTON_DOWN { "down" } else { "up" };
                steps.push(format!("{verb}:{name}"));
            }
            MACRO_CONS_DOWN | MACRO_CONS_UP => {
                if i + 2 >= data.len() {
                    break;
                }
                let cv = ((data[i + 1] as u16) << 8) | data[i + 2] as u16;
                let name = consumer_name(cv);
                let verb = if t == MACRO_CONS_DOWN { "cons" } else { "consup" };
                steps.push(format!("{verb}:{name}"));
            }
            _ => {
                let end = (i + 3).min(data.len());
                steps.push(format!("raw:{}", crate::hex(&data[i..end])));
            }
        }
        i += 3;
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macro_roundtrip() {
        let toks = [
            "delay:100",
            "key:ctrl+c",
            "down:left",
            "up:left",
            "cons:vol_up",
            "consup:vol_up",
            "press:a",
            "release:a",
            "wait_release",
            "noop",
        ];
        let enc = encode_macro(&toks).unwrap();
        assert_eq!(enc[enc.len() - 3], MACRO_END);
        let steps = decode_macro(&enc);
        assert_eq!(
            steps,
            vec![
                "delay:100",
                "press:ctrl+c",
                "release:ctrl+c",
                "down:left",
                "up:left",
                "cons:vol_up",
                "consup:vol_up",
                "press:a",
                "release:a",
                "wait_release",
                "end",
            ]
        );
    }

    #[test]
    fn delay_big_endian() {
        let enc = encode_macro(&["delay:258"]).unwrap();
        assert_eq!(&enc[..3], &[MACRO_DELAY, 0x01, 0x02]);
    }

    #[test]
    fn encode_rejects_bad_tokens() {
        assert!(encode_macro(&["bogus"]).is_err());
        assert!(encode_macro(&["key:unknownkey"]).is_err());
        assert!(encode_macro(&["delay:notanumber"]).is_err());
    }

    #[test]
    fn decode_tolerates_truncated_tail() {
        // 3-byte record cut short must not panic (Python slices auto-truncate)
        assert!(decode_macro(&[MACRO_KEY_PRESS, 0x00]).is_empty());
        assert_eq!(decode_macro(&[0x99, 0xAA]), vec!["raw:99aa"]);
    }
}
