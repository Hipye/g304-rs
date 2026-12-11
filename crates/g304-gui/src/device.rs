//! Device worker: the only owner of the HID++ handle.
//!
//! Every `g304_core` call is blocking (worst case ~1.2 s wireless wake-up plus
//! retries), and the hidapi handles are not `Send`. So all device I/O runs on
//! a dedicated OS thread; the UI thread talks to it through two channels:
//!
//! * UI -> worker: [`Cmd`] over `std::sync::mpsc`
//! * worker -> UI: [`Evt`] over a `futures` unbounded channel
//!
//! The worker sends a full [`Snapshot`] after each command, so the UI never
//! needs to re-read the device itself.

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};

use g304_core::{
    decode_button, decode_macro, encode_button, hex, Device, G304, MACRO_SECTOR,
};

/// Commands the UI sends to the worker.
pub enum Cmd {
    /// Re-read everything and emit a [`Snapshot`].
    Refresh,
    /// Drop the current handle and open a new one.
    Reconnect,
    /// Report rate in milliseconds (2/4/8/10).
    SetRateMs(u8),
    /// Replace all five DPI slots.
    SetDpiList([u16; 5]),
    /// Default DPI slot (profile byte 1).
    SetDpiDefault(u8),
    /// Shift DPI slot (profile byte 2).
    SetDpiShift(u8),
    /// Switch the active DPI slot now (0x8100 fn 0x0C).
    SetDpiSlot(u8),
    /// Remap button `index` using a CLI button spec (`func:cycle_dpi`, ...).
    SetButton(usize, String),
    /// Indicator LED via 0x8070 fn 5.
    Led { blink: bool, persist: bool },
    MacroClear,
    MacroPlay,
    MacroStop,
    /// Write a preset macro to sector 2 and bind it to button `index`
    /// (same semantics as the CLI's `macro set`).
    MacroSet { index: usize, steps: Vec<String> },
    /// Write `backup.json` next to the executable.
    Backup,
    /// Restore all sectors from `backup.json` next to the executable.
    Restore,
}

/// Events the worker sends to the UI.
pub enum Evt {
    /// A blocking operation started/stopped.
    Busy(bool),
    /// Connection state changed.
    Status(Status),
    /// Fresh device state.
    Snapshot(Snapshot),
    /// Human-readable progress/result line for the log panel.
    Log(String),
    /// The last command failed.
    Error(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Connecting,
    Ready,
    Failed(String),
}

/// Everything the tabs render, captured in one device pass.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub protocol: Option<(u8, u8)>,
    /// `(level, next_level, status)` from feature 0x1000 fn 0.
    pub battery: Option<(u8, u8, u8)>,
    pub info: g304_core::OnboardInfo,
    /// 0 = host mode, 1 = onboard mode.
    pub mode: u8,
    pub profile_index: u8,
    /// Currently active DPI slot (0-based), when the device answers.
    pub active_dpi: Option<u8>,
    pub dpi_list: [u16; 5],
    /// Profile byte 1: index of the default DPI slot.
    pub dpi_default: u8,
    /// Profile byte 2: index of the shift DPI slot.
    pub dpi_shift: u8,
    /// Report rate period in milliseconds.
    pub rate_ms: u8,
    /// Raw 4-byte encodings, one per button.
    pub buttons: Vec<[u8; 4]>,
    /// First 96 bytes of the macro sector as hex (same as `macro show`).
    pub macro_hex: String,
    /// Decoded macro steps (`end` for an empty sector).
    pub macro_steps: Vec<String>,
}

const EMPTY_INFO: g304_core::OnboardInfo = g304_core::OnboardInfo {
    memory: 0,
    profile: 0,
    macro_slot: 0,
    count: 0,
    oob: 0,
    buttons: 0,
    sectors: 0,
    size: 0,
    shift: 0,
    gbuttons: 0,
};

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            protocol: None,
            battery: None,
            info: EMPTY_INFO,
            mode: 0,
            profile_index: 0,
            active_dpi: None,
            dpi_list: [0; 5],
            dpi_default: 0,
            dpi_shift: 0,
            rate_ms: 0,
            buttons: Vec::new(),
            macro_hex: String::new(),
            macro_steps: Vec::new(),
        }
    }
}

impl Snapshot {
    pub fn rate_hz(&self) -> u32 {
        1000 / self.rate_ms.max(1) as u32
    }

    pub fn button_label(&self, idx: usize) -> String {
        self.buttons
            .get(idx)
            .map(|b| decode_button(b))
            .unwrap_or_else(|| "?".to_string())
    }
}

/// Spawn the worker thread. Returns the command sender and the event receiver.
pub fn spawn() -> (Sender<Cmd>, UnboundedReceiver<Evt>) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    let (evt_tx, evt_rx) = unbounded::<Evt>();
    thread::Builder::new()
        .name("g304-hid".to_string())
        .spawn(move || worker_main(cmd_rx, evt_tx))
        .expect("failed to spawn g304-hid thread");
    (cmd_tx, evt_rx)
}

fn send(tx: &UnboundedSender<Evt>, evt: Evt) {
    // The UI is gone: nothing left to report to.
    let _ = tx.unbounded_send(evt);
}

fn worker_main(rx: Receiver<Cmd>, tx: UnboundedSender<Evt>) {
    let mut g: Option<G304> = None;
    send(&tx, Evt::Status(Status::Connecting));
    send(&tx, Evt::Log("opening G304 on the receiver's HID++ interface...".into()));

    while let Ok(cmd) = rx.recv() {
        if matches!(cmd, Cmd::Reconnect) {
            g = None;
            send(&tx, Evt::Status(Status::Connecting));
        }
        send(&tx, Evt::Busy(true));
        let result = handle(&mut g, cmd, &tx);
        if let Err(e) = result {
            send(&tx, Evt::Error(e));
        }
        send(&tx, Evt::Busy(false));
    }
}

fn open(tx: &UnboundedSender<Evt>) -> Result<G304, String> {
    match G304::new(1) {
        Ok(g) => {
            send(tx, Evt::Status(Status::Ready));
            send(
                tx,
                Evt::Log(format!(
                    "connected: {} profile(s), {} button(s), {} sector(s) x {} B",
                    g.info.count, g.info.buttons, g.info.sectors, g.info.size
                )),
            );
            Ok(g)
        }
        Err(e) => {
            let msg = e.to_string();
            send(tx, Evt::Status(Status::Failed(msg.clone())));
            Err(format!(
                "{msg} (is the receiver plugged in, and is G HUB closed?)"
            ))
        }
    }
}

fn handle(g: &mut Option<G304>, cmd: Cmd, tx: &UnboundedSender<Evt>) -> Result<(), String> {
    if g.is_none() {
        *g = Some(open(tx)?);
    }
    let dev = g.as_mut().expect("device opened above");

    let result = execute(dev, cmd, tx);
    if let Err(ref e) = result {
        if is_transport_error(e) {
            // The handle is dead; next command reopens it.
            *g = None;
            send(tx, Evt::Status(Status::Failed(e.to_string())));
        }
    }
    result
}

fn is_transport_error(e: &str) -> bool {
    // Errors surfaced by `req`/`read_sector`/`write_sector` are already strings;
    // transport failures are the only ones worth reopening the handle for.
    e.starts_with("HID error")
        || e.contains("no response")
        || e.contains("no HID++ interface")
        || e.contains("write failed")
}

fn execute(dev: &mut G304, cmd: Cmd, tx: &UnboundedSender<Evt>) -> Result<(), String> {
    match cmd {
        Cmd::Refresh => {
            let snap = snapshot(dev)?;
            send(tx, Evt::Snapshot(snap));
            Ok(())
        }
        Cmd::Reconnect => {
            // handled by worker_main; reaching here means we already reopened
            let snap = snapshot(dev)?;
            send(tx, Evt::Snapshot(snap));
            Ok(())
        }
        Cmd::SetRateMs(ms) => {
            let data = dev.read_profile(1).map_err(|e| e.to_string())?;
            let new = Device::set_rate_ms(&data, ms);
            dev.write_profile(&new, 1).map_err(|e| e.to_string())?;
            let snap = snapshot(dev)?;
            send(tx, Evt::Log(format!("report rate -> {} Hz", snap.rate_hz())));
            send(tx, Evt::Snapshot(snap));
            Ok(())
        }
        Cmd::SetDpiList(values) => {
            let data = dev.read_profile(1).map_err(|e| e.to_string())?;
            let new = Device::set_dpi_list(&data, &values);
            dev.write_profile(&new, 1).map_err(|e| e.to_string())?;
            let snap = snapshot(dev)?;
            send(tx, Evt::Log(format!("DPI list -> {:?}", snap.dpi_list)));
            send(tx, Evt::Snapshot(snap));
            Ok(())
        }
        Cmd::SetDpiDefault(idx) => {
            let mut data = dev.read_profile(1).map_err(|e| e.to_string())?;
            data[1] = idx;
            dev.write_profile(&data, 1).map_err(|e| e.to_string())?;
            let snap = snapshot(dev)?;
            send(tx, Evt::Log(format!("default DPI slot -> {idx}")));
            send(tx, Evt::Snapshot(snap));
            Ok(())
        }
        Cmd::SetDpiShift(idx) => {
            let mut data = dev.read_profile(1).map_err(|e| e.to_string())?;
            data[2] = idx;
            dev.write_profile(&data, 1).map_err(|e| e.to_string())?;
            let snap = snapshot(dev)?;
            send(tx, Evt::Log(format!("shift DPI slot -> {idx}")));
            send(tx, Evt::Snapshot(snap));
            Ok(())
        }
        Cmd::SetDpiSlot(slot) => {
            let active = dev.d.set_active_resolution(slot).map_err(|e| e.to_string())?;
            let snap = snapshot(dev)?;
            send(tx, Evt::Log(format!("active DPI slot -> {active} (0-based)")));
            send(tx, Evt::Snapshot(snap));
            Ok(())
        }
        Cmd::SetButton(idx, spec) => {
            let enc = encode_button(&spec)?;
            let data = dev.read_profile(1).map_err(|e| e.to_string())?;
            let new = Device::set_button(&data, idx, enc);
            dev.write_profile(&new, 1).map_err(|e| e.to_string())?;
            let snap = snapshot(dev)?;
            send(
                tx,
                Evt::Log(format!(
                    "button {idx} -> {}",
                    snap.button_label(idx)
                )),
            );
            send(tx, Evt::Snapshot(snap));
            Ok(())
        }
        Cmd::Led { blink, persist } => {
            let eff = if blink { 2u8 } else { 1u8 };
            let persist = if persist { 1u8 } else { 0u8 };
            let resp = dev
                .d
                .req(0x8070, 0x05, &[0, eff, persist])
                .map_err(|e| e.to_string())?;
            send(
                tx,
                Evt::Log(format!(
                    "LED {}: effect={eff} persist={persist} -> {}",
                    if blink { "blink" } else { "on" },
                    hex(&resp[..resp.len().min(4)])
                )),
            );
            Ok(())
        }
        Cmd::MacroClear => {
            let size = dev.info.size;
            dev.d
                .write_sector(MACRO_SECTOR, &vec![0xFF; size])
                .map_err(|e| e.to_string())?;
            send(tx, Evt::Log(format!("macro sector {MACRO_SECTOR} cleared")));
            let snap = snapshot(dev)?;
            send(tx, Evt::Snapshot(snap));
            Ok(())
        }
        Cmd::MacroPlay => {
            dev.d
                .execute_macro(MACRO_SECTOR, 0)
                .map_err(|e| e.to_string())?;
            send(tx, Evt::Log("macro executed from offset 0".into()));
            Ok(())
        }
        Cmd::MacroStop => {
            let size = dev.info.size;
            dev.d
                .execute_macro(MACRO_SECTOR, size.saturating_sub(16) as u16)
                .map_err(|e| e.to_string())?;
            send(tx, Evt::Log("macro engine stopped".into()));
            Ok(())
        }
        Cmd::MacroSet { index, steps } => {
            let size = dev.info.size;
            let refs: Vec<&str> = steps.iter().map(|s| s.as_str()).collect();
            let rec = g304_core::encode_macro(&refs).map_err(|e| e.to_string())?;
            if rec.len() > size - 16 {
                return Err(format!(
                    "macro too long ({} bytes, max {})",
                    rec.len(),
                    size - 16
                ));
            }
            let mut payload = rec.clone();
            payload.resize(size, 0xFF);
            dev.d
                .write_sector(MACRO_SECTOR, &payload)
                .map_err(|e| e.to_string())?;
            let data = dev.read_profile(1).map_err(|e| e.to_string())?;
            let enc = g304_core::encode_macro_binding(MACRO_SECTOR, 0);
            let new = Device::set_button(&data, index, enc);
            dev.write_profile(&new, 1).map_err(|e| e.to_string())?;
            send(
                tx,
                Evt::Log(format!(
                    "macro written ({} bytes) to sector {MACRO_SECTOR}; button {index} now executes it",
                    rec.len()
                )),
            );
            let snap = snapshot(dev)?;
            send(tx, Evt::Snapshot(snap));
            Ok(())
        }
        Cmd::Backup => {
            let path = backup_path();
            let count = write_backup(dev, &path)?;
            send(
                tx,
                Evt::Log(format!(
                    "backup written to {} ({count} sectors)",
                    path.display()
                )),
            );
            Ok(())
        }
        Cmd::Restore => {
            let path = backup_path();
            let count = read_backup(dev, &path, tx)?;
            send(
                tx,
                Evt::Log(format!(
                    "restored {count} sector(s) from {}",
                    path.display()
                )),
            );
            let snap = snapshot(dev)?;
            send(tx, Evt::Snapshot(snap));
            Ok(())
        }
    }
}

fn snapshot(dev: &mut G304) -> Result<Snapshot, String> {
    let mut snap = Snapshot::default();
    snap.protocol = dev
        .d
        .h
        .protocol_version(None)
        .ok()
        .map(|(major, minor, _)| (major, minor));
    snap.battery = dev
        .d
        .req(0x1000, 0x00, &[])
        .ok()
        .filter(|b| b.len() >= 3)
        .map(|b| (b[0], b[1], b[2]));
    snap.info = dev.info.clone();
    snap.mode = dev.d.get_mode().map_err(|e| e.to_string())?;
    snap.profile_index = dev.d.get_current_profile().map_err(|e| e.to_string())?;
    snap.active_dpi = dev.d.get_active_resolution().ok();

    let data = dev.read_profile(1).map_err(|e| e.to_string())?;
    snap.dpi_list = Device::get_dpi_list(&data);
    snap.dpi_default = data[1];
    snap.dpi_shift = data[2];
    snap.rate_ms = Device::rate_ms(&data);
    snap.buttons = Device::buttons(&data, dev.info.buttons as usize);

    // The macro sector is best-effort: a read failure here should not blank
    // the rest of the snapshot.
    if let Ok(macro_data) = dev.d.read_sector(MACRO_SECTOR, dev.info.size) {
        snap.macro_hex = hex(&macro_data[..macro_data.len().min(96)]);
        snap.macro_steps = decode_macro(&macro_data);
    }
    Ok(snap)
}

// ---------------------------------------------------------------------------
// backup / restore (byte-compatible with `g304 backup` / `g304 restore`)

pub fn backup_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("backup.json")
}

fn write_backup(dev: &mut G304, path: &PathBuf) -> Result<usize, String> {
    let size = dev.info.size;
    let sectors: Vec<(u16, Vec<u8>)> = (0..dev.info.sectors)
        .filter_map(|sec| {
            dev.d.read_sector(sec as u16, size)
                .ok()
                .map(|data| (sec as u16, data))
        })
        .collect();
    let mode = dev.d.get_mode().map_err(|e| e.to_string())?;
    let profile = dev.d.get_current_profile().map_err(|e| e.to_string())?;
    let text = render_backup(&dev.info, mode, profile, &sectors);
    fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(sectors.len())
}

/// Serialize the backup document. Must stay byte-for-byte identical to the CLI's
/// `g304 backup` output: key order, 2-space indentation, no trailing newline
/// (`serde_json` is compiled with `preserve_order`, so the object literal order
/// below is what reaches the file).
pub fn render_backup(
    info: &g304_core::OnboardInfo,
    mode: u8,
    current_profile: u8,
    sectors: &[(u16, Vec<u8>)],
) -> String {
    let mut sec_map = serde_json::Map::new();
    for (sec, data) in sectors {
        sec_map.insert(
            sec.to_string(),
            serde_json::Value::String(hex(data)),
        );
    }
    let out = serde_json::json!({
        "info": {
            "memory": info.memory,
            "profile": info.profile,
            "macro": info.macro_slot,
            "count": info.count,
            "oob": info.oob,
            "buttons": info.buttons,
            "sectors": info.sectors,
            "size": info.size,
            "shift": info.shift,
            "gbuttons": info.gbuttons,
        },
        "mode": mode,
        "current_profile": current_profile,
        "sectors": sec_map,
    });
    serde_json::to_string_pretty(&out).expect("backup value is always serializable")
}

fn read_backup(
    dev: &mut G304,
    path: &PathBuf,
    tx: &UnboundedSender<Evt>,
) -> Result<usize, String> {
    if !path.exists() {
        return Err(format!("no backup at {}", path.display()));
    }
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let b: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let sectors = b
        .get("sectors")
        .and_then(|v| v.as_object())
        .ok_or("backup has no sectors")?;
    let mut entries: Vec<(u16, String)> = sectors
        .iter()
        .filter_map(|(k, v)| {
            let sec = k.parse::<u16>().ok()?;
            let hx = v.as_str()?.to_string();
            Some((sec, hx))
        })
        .collect();
    entries.sort_by_key(|(sec, _)| *sec);
    let mut restored = 0;
    for (sec, hx) in entries.iter() {
        let data = hex_decode(hx)?;
        // Same rule as the CLI: unprogrammed sectors are all 0xFF and are
        // skipped, because writing them back is a no-op at best.
        if data.iter().all(|&b| b == 0xFF) {
            send(tx, Evt::Log(format!("sector {sec}: skipped (empty)")));
            continue;
        }
        match dev.d.write_sector(*sec, &data) {
            Ok(()) => {
                restored += 1;
                send(tx, Evt::Log(format!("sector {sec}: restored")));
            }
            Err(e) => send(tx, Evt::Log(format!("sector {sec}: <{e}>"))),
        }
    }
    Ok(restored)
}

fn hex_decode(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) {
        return Err("odd-length hex string".to_string());
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(s.len() / 2);
    for i in (0..bytes.len()).step_by(2) {
        let hi = (bytes[i] as char)
            .to_digit(16)
            .ok_or_else(|| "bad hex digit".to_string())? as u8;
        let lo = (bytes[i + 1] as char)
            .to_digit(16)
            .ok_or_else(|| "bad hex digit".to_string())? as u8;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// button binding choices for the UI

/// `(label, CLI spec)` pairs offered by the button-binding picker.
pub fn binding_options() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![("None".into(), "none".into())];
    for (label, spec) in [
        ("Left click", "key:left"),
        ("Right click", "key:right"),
        ("Middle click", "key:middle"),
        ("Back", "key:back"),
        ("Forward", "key:forward"),
        ("Task view", "key:task"),
    ] {
        out.push((label.into(), spec.into()));
    }
    for (label, spec) in [
        ("Cycle DPI", "func:cycle_dpi"),
        ("Next DPI", "func:next_dpi"),
        ("Previous DPI", "func:prev_dpi"),
        ("Shift DPI", "func:shift_dpi"),
        ("Default DPI", "func:default_dpi"),
        ("Battery status", "func:battery"),
        ("Cycle profile", "func:cycle_profile"),
        ("Previous profile", "func:prev_profile"),
        ("Mode switch", "func:mode_switch"),
        ("G-Shift", "func:g_shift"),
        ("Scroll up", "func:scroll_up"),
        ("Scroll down", "func:scroll_down"),
        ("Tilt left", "func:tilt_left"),
        ("Tilt right", "func:tilt_right"),
    ] {
        out.push((label.into(), spec.into()));
    }
    for (label, spec) in [
        ("Volume up", "consumer:vol_up"),
        ("Volume down", "consumer:vol_down"),
        ("Mute", "consumer:mute"),
        ("Play / pause", "consumer:play_pause"),
        ("Next track", "consumer:next"),
        ("Previous track", "consumer:prev"),
        ("Calculator", "consumer:calculator"),
        ("Browser home", "consumer:home"),
    ] {
        out.push((label.into(), spec.into()));
    }
    for (label, spec) in [
        ("Copy (Ctrl+C)", "combo:ctrl+c"),
        ("Paste (Ctrl+V)", "combo:ctrl+v"),
        ("Cut (Ctrl+X)", "combo:ctrl+x"),
        ("Undo (Ctrl+Z)", "combo:ctrl+z"),
        ("Redo (Ctrl+Y)", "combo:ctrl+y"),
        ("Select all (Ctrl+A)", "combo:ctrl+a"),
        ("Save (Ctrl+S)", "combo:ctrl+s"),
        ("Find (Ctrl+F)", "combo:ctrl+f"),
        ("Alt+Tab", "combo:alt+tab"),
        ("Alt+F4", "combo:alt+f4"),
        ("Ctrl+Shift+Esc", "combo:ctrl+shift+escape"),
    ] {
        out.push((label.into(), spec.into()));
    }
    out
}

/// Macro presets offered by the GUI. Every preset is a fixed token list, so the
/// user never has to type (which would drag in the Windows IME).
pub fn macro_presets() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("Copy — Ctrl+C", vec!["key:ctrl+c"]),
        ("Paste — Ctrl+V", vec!["key:ctrl+v"]),
        ("Cut — Ctrl+X", vec!["key:ctrl+x"]),
        ("Undo — Ctrl+Z", vec!["key:ctrl+z"]),
        ("Redo — Ctrl+Y", vec!["key:ctrl+y"]),
        ("Select all — Ctrl+A", vec!["key:ctrl+a"]),
        ("Save — Ctrl+S", vec!["key:ctrl+s"]),
        ("Find — Ctrl+F", vec!["key:ctrl+f"]),
        ("Alt+Tab", vec!["key:alt+tab"]),
        ("Alt+F4", vec!["key:alt+f4"]),
        (
            "Task Manager — Ctrl+Shift+Esc",
            vec!["key:ctrl+shift+escape"],
        ),
        ("Enter", vec!["key:enter"]),
        ("Escape", vec!["key:escape"]),
        ("Volume up", vec!["cons:vol_up", "delay:30", "consup:vol_up"]),
        (
            "Volume down",
            vec!["cons:vol_down", "delay:30", "consup:vol_down"],
        ),
    ]
}

/// Index of the option matching a live 4-byte binding, if any.
pub fn binding_option_index(options: &[(String, String)], raw: &[u8; 4]) -> Option<usize> {
    options
        .iter()
        .position(|(_, spec)| encode_button(spec).map(|e| e == *raw).unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_binding_option_encodes() {
        for (label, spec) in binding_options() {
            encode_button(&spec).unwrap_or_else(|e| panic!("{label}: {spec}: {e}"));
        }
    }

    #[test]
    fn binding_option_index_roundtrips() {
        let options = binding_options();
        for (i, (_, spec)) in options.iter().enumerate() {
            let raw = encode_button(spec).unwrap();
            assert_eq!(binding_option_index(&options, &raw), Some(i), "{spec}");
        }
    }

    #[test]
    fn every_macro_preset_encodes() {
        let size = 255usize;
        for (label, tokens) in macro_presets() {
            let rec = g304_core::encode_macro(&tokens).unwrap_or_else(|e| panic!("{label}: {e}"));
            assert!(rec.len() <= size - 16, "{label}: {} bytes", rec.len());
        }
    }

    #[test]
    fn render_backup_matches_cli_format_byte_for_byte() {
        let info = g304_core::OnboardInfo {
            memory: 1,
            profile: 1,
            macro_slot: 1,
            count: 2,
            oob: 1,
            buttons: 6,
            sectors: 2,
            size: 255,
            shift: 10,
            gbuttons: 6,
        };
        let sectors = vec![(0u16, vec![0x00, 0xFF, 0x01]), (1u16, vec![0xFF, 0xFF, 0xFF])];
        let got = render_backup(&info, 1, 0, &sectors);
        let expected = "{\n  \"info\": {\n    \"memory\": 1,\n    \"profile\": 1,\n    \
            \"macro\": 1,\n    \"count\": 2,\n    \"oob\": 1,\n    \"buttons\": 6,\n    \
            \"sectors\": 2,\n    \"size\": 255,\n    \"shift\": 10,\n    \"gbuttons\": 6\n  },\n  \
            \"mode\": 1,\n  \"current_profile\": 0,\n  \"sectors\": {\n    \"0\": \"00ff01\",\n    \
            \"1\": \"ffffff\"\n  }\n}";
        assert_eq!(got, expected);
        // Must round-trip through serde_json as the CLI does.
        let parsed: serde_json::Value = serde_json::from_str(&got).unwrap();
        assert_eq!(parsed["info"]["memory"], 1);
        assert_eq!(parsed["sectors"]["1"], "ffffff");
    }

    #[test]
    fn hex_decode_roundtrips() {
        assert_eq!(hex_decode("00ff10").unwrap(), vec![0x00, 0xFF, 0x10]);
        assert!(hex_decode("0f0").is_err());
        assert!(hex_decode("zz").is_err());
    }

    #[test]
    fn transport_error_detection() {
        assert!(is_transport_error("no response (dev=0x01 feat=0x8100 func=5)"));
        assert!(is_transport_error("HID error: device not found"));
        assert!(!is_transport_error("feature 0x2201 not supported"));
    }
}
