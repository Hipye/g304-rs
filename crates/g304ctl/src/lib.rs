//! g304 — standalone G304 (G305/G102 family) HID++ configurator.
//!
//! Works directly over the Logitech receiver's HID++ interface; no LGS/LGHUB
//! needed. Rust port of the reverse-engineered Python tool (`g304.py`).
//!
//! Subcommands
//!   info                     show device, battery, onboard state, dpi, rate, buttons
//!   dpi [values]             get DPI list, or set it: dpi 400,800,1600,3200,6400
//!   dpi --default N --shift N
//!   dpi --slot N             switch the active DPI slot now
//!   rate [hz]                get report rate, or set it: 125/250/500/1000
//!   buttons                  list button bindings
//!   buttons set IDX SPEC     remap a button (see BUTTON SPEC below)
//!   raw [sector]             hex dump a sector (all sectors when omitted)
//!   macro show|set|clear|play|stop
//!   crc [start]              device-computed CRC16 per sector
//!   led on|blink [--persist] indicator LED (0x8070)
//!   measure                  time real polling intervals (move the mouse)
//!   backup / restore         backup.json next to the exe
//!
//! BUTTON SPEC
//!   key:left|right|middle|back|forward|task
//!   combo:ctrl+shift+c            (single key with modifiers)
//!   consumer:vol_up|vol_down|mute|play_pause|next|prev|calculator|home
//!   func:cycle_dpi|next_dpi|prev_dpi|shift_dpi|default_dpi|battery|cycle_profile|mode_switch
//!   none
//!
//! Button indices for G304: 0=left 1=right 2=middle 3=back 4=forward 5=dpi

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use clap::{Parser, Subcommand, ValueEnum};

use g304_core::{
    decode_button, decode_macro, encode_button, encode_macro, encode_macro_binding, hex,
    BUTTON_INDEX_NAMES, Device, G304, MouseInput, MACRO_SECTOR,
};

#[derive(Debug)]
enum CliErr {
    Protocol(String),
    Msg(String),
}

impl std::fmt::Display for CliErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliErr::Protocol(s) => write!(f, "{s}"),
            CliErr::Msg(s) => write!(f, "{s}"),
        }
    }
}

impl From<String> for CliErr {
    fn from(s: String) -> Self {
        CliErr::Msg(s)
    }
}

impl From<&str> for CliErr {
    fn from(s: &str) -> Self {
        CliErr::Msg(s.to_string())
    }
}

impl From<g304_core::HidppError> for CliErr {
    fn from(e: g304_core::HidppError) -> Self {
        CliErr::Protocol(e.to_string())
    }
}

type CliResult = Result<(), CliErr>;

#[derive(Parser)]
#[command(name = "g304", about = "G304 HID++ configurator", version)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// show device, battery, onboard state, dpi, rate, buttons
    Info,
    /// get DPI list, or set it: dpi 400,800,1600,3200,6400
    Dpi {
        /// comma or space separated DPI values
        values: Option<String>,
        /// default DPI slot index 0..4
        #[arg(long = "default")]
        default_slot: Option<u8>,
        /// shift DPI slot index 0..4
        #[arg(long)]
        shift: Option<u8>,
        /// switch the ACTIVE dpi slot now (0..4)
        #[arg(long)]
        slot: Option<u8>,
    },
    /// get report rate, or set it: 125/250/500/1000
    Rate { hz: Option<u16> },
    /// list button bindings, or remap: buttons set 3 func:cycle_dpi
    Buttons {
        #[arg(value_enum)]
        action: Option<ButtonsAction>,
        index: Option<usize>,
        spec: Option<String>,
    },
    /// hex dump a sector (all sectors when omitted)
    Raw { sector: Option<u8> },
    /// inspect or write a macro
    Macro {
        #[arg(value_enum, default_value = "show")]
        action: MacroAction,
        /// button index (set) / byte offset (play)
        index: Option<usize>,
        /// e.g. "delay:100 key:ctrl+c delay:50 key:enter"
        steps: Option<String>,
        /// execute the macro once after writing it
        #[arg(long)]
        play: bool,
    },
    /// device-computed CRC16 per sector
    Crc { start: Option<u16> },
    /// indicator LED (0x8070)
    Led {
        #[arg(value_enum)]
        action: LedAction,
        /// save the effect to NVRAM
        #[arg(long)]
        persist: bool,
    },
    /// measure the real polling rate (move the mouse)
    Measure {
        #[arg(long, default_value_t = 4.0)]
        seconds: f64,
    },
    /// write backup.json next to the exe
    Backup,
    /// restore all sectors from backup.json
    Restore,
}

#[derive(Clone, Copy, ValueEnum)]
enum ButtonsAction {
    Set,
}

#[derive(Clone, Copy, ValueEnum)]
enum MacroAction {
    Show,
    Set,
    Clear,
    Play,
    Stop,
}

#[derive(Clone, Copy, ValueEnum)]
enum LedAction {
    On,
    Blink,
}

/// Parse the process arguments and run one command.
///
/// This is the CLI entry point shared by the `g304.exe` binary and the merged
/// `G304mouse.exe`. clap itself handles `--help` / `--version` and exits.
pub fn run_from_env() {
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> CliResult {
    let mut g = G304::new(1).map_err(|e| e.to_string())?;
    match cli.cmd {
        Cmd::Info => cmd_info(&mut g),
        Cmd::Dpi {
            values,
            default_slot,
            shift,
            slot,
        } => cmd_dpi(&mut g, values, default_slot, shift, slot),
        Cmd::Rate { hz } => cmd_rate(&mut g, hz),
        Cmd::Buttons {
            action,
            index,
            spec,
        } => cmd_buttons(&mut g, action, index, spec),
        Cmd::Raw { sector } => cmd_raw(&mut g, sector),
        Cmd::Macro {
            action,
            index,
            steps,
            play,
        } => cmd_macro(&mut g, action, index, steps, play),
        Cmd::Crc { start } => cmd_crc(&mut g, start),
        Cmd::Led { action, persist } => cmd_led(&mut g, action, persist),
        Cmd::Measure { seconds } => cmd_measure(seconds),
        Cmd::Backup => cmd_backup(&mut g),
        Cmd::Restore => cmd_restore(&mut g),
    }
}

// ---------------------------------------------------------------------------
// info

fn ascii_name(raw: &[u8]) -> String {
    let s: String = raw
        .iter()
        .map(|&b| {
            if b.is_ascii() {
                b as char
            } else {
                '\u{FFFD}'
            }
        })
        .collect();
    s.trim_end_matches('\0').to_string()
}

fn cmd_info(g: &mut G304) -> CliResult {
    println!("=== device ===");
    if let Ok((major, minor, _)) = g.d.h.protocol_version(None) {
        println!("  HID++ protocol : {major}.{minor}");
    }
    if let Ok(count) = g.d.req(0x0003, 0x00, &[]).map(|v| v[0]) {
        println!("  firmware entities: {count}");
        for i in 0..count {
            if let Ok(info) = g.d.req(0x0003, 0x01, &[i]) {
                if info.len() >= 8 {
                    let name = ascii_name(&info[1..4]);
                    let major = info[4];
                    let minor = info[5];
                    let build = u16::from_be_bytes([info[6], info[7]]);
                    let ver = if build != 0 {
                        format!("{major:02X}.{minor:02X}.B{build:04X}")
                    } else {
                        format!("{major:02X}.{minor:02X}")
                    };
                    println!("    [{i}] {name:<4} {ver}");
                }
            }
        }
    }
    match g.d.req(0x1000, 0x00, &[]) {
        Ok(b) if b.len() >= 3 => {
            println!("  battery        : {}% (next {}%) status={}", b[0], b[1], b[2])
        }
        Ok(b) => println!("  battery        : {b:?}"),
        Err(e) => println!("  battery        : <{e}>"),
    }

    println!("\n=== onboard ===");
    println!(
        "  profiles={}  buttons={}  sectors={}  sector_size={}",
        g.info.count, g.info.buttons, g.info.sectors, g.info.size
    );
    println!(
        "  mode           : {} (0=host, 1=onboard)",
        g.d.get_mode().map_err(|e| e.to_string())?
    );
    println!(
        "  current profile: {}",
        g.d.get_current_profile().map_err(|e| e.to_string())?
    );

    let data = g.read_profile(1)?;
    println!("\n=== profile 1 ===");
    let ms = Device::rate_ms(&data);
    println!("  report rate    : {ms} ms = {} Hz", 1000 / ms.max(1) as u32);
    println!("  dpi list       : {:?}", Device::get_dpi_list(&data));
    println!("  dpi default idx: {}   shift idx: {}", data[1], data[2]);
    println!("  angle snapping : {}", data[17]);
    println!(
        "  write count    : {}",
        u16::from_le_bytes([data[18], data[19]])
    );
    println!("  buttons        :");
    for (idx, b) in Device::buttons(&data, g.info.buttons as usize)
        .iter()
        .enumerate()
    {
        let name = BUTTON_INDEX_NAMES.get(idx).copied().unwrap_or("?");
        println!("    [{idx}] {name:<8} {}  -> {}", hex(b), decode_button(b));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// dpi / rate

fn cmd_dpi(
    g: &mut G304,
    values: Option<String>,
    default_slot: Option<u8>,
    shift: Option<u8>,
    slot: Option<u8>,
) -> CliResult {
    if let Some(slot) = slot {
        g.d.set_active_resolution(slot)
            .map_err(|e| e.to_string())?;
        println!(
            "active dpi slot -> {} (0-based)",
            g.d.get_active_resolution().map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    let data = g.read_profile(1)?;
    let Some(values) = values else {
        println!("dpi list : {:?}", Device::get_dpi_list(&data));
        println!("default  : {}  shift: {}", data[1], data[2]);
        if let Ok(active) = g.d.get_active_resolution() {
            println!("active   : {active}");
        }
        return Ok(());
    };
    let vals: Vec<u16> = values
        .replace(',', " ")
        .split_whitespace()
        .map(|v| v.parse::<u16>().map_err(|_| format!("bad DPI value {v:?}")))
        .collect::<Result<_, _>>()?;
    let cur = Device::get_dpi_list(&data);
    for v in &vals {
        if !(100..=12000).contains(v) {
            println!("  warning: {v} outside G304 HERO range 100..12000");
        }
    }
    let mut merged: Vec<u16> = vals.clone();
    merged.extend_from_slice(&cur[vals.len().min(5)..]);
    let mut new = Device::set_dpi_list(&data, &merged);
    if let Some(d) = default_slot {
        new[1] = d;
    }
    if let Some(s) = shift {
        new[2] = s;
    }
    g.write_profile(&new, 1)?;
    let check = g.read_profile(1)?;
    println!(
        "dpi list now : {:?}  default: {}  shift: {}",
        Device::get_dpi_list(&check),
        check[1],
        check[2]
    );
    Ok(())
}

fn cmd_rate(g: &mut G304, hz: Option<u16>) -> CliResult {
    let data = g.read_profile(1)?;
    let Some(hz) = hz else {
        let ms = Device::rate_ms(&data);
        println!("report rate: {ms} ms = {} Hz", 1000 / ms.max(1) as u32);
        return Ok(());
    };
    if ![125, 250, 500, 1000].contains(&hz) {
        return Err("rate must be 125, 250, 500 or 1000".to_string().into());
    }
    let new = Device::set_rate_ms(&data, (1000 / hz) as u8);
    g.write_profile(&new, 1)?;
    let check = g.read_profile(1)?;
    let ms = Device::rate_ms(&check);
    println!("report rate now: {ms} ms = {} Hz", 1000 / ms.max(1) as u32);
    Ok(())
}

// ---------------------------------------------------------------------------
// buttons / raw

fn cmd_buttons(
    g: &mut G304,
    action: Option<ButtonsAction>,
    index: Option<usize>,
    spec: Option<String>,
) -> CliResult {
    let data = g.read_profile(1)?;
    let n = g.info.buttons as usize;
    match action {
        None => {
            for (idx, b) in Device::buttons(&data, n).iter().enumerate() {
                let name = BUTTON_INDEX_NAMES.get(idx).copied().unwrap_or("?");
                println!("[{idx}] {name:<8} {}  -> {}", hex(b), decode_button(b));
            }
        }
        Some(ButtonsAction::Set) => {
            let idx = index.ok_or("buttons set needs a button index")?;
            if idx >= n {
                return Err(format!("button index must be 0..{}", n - 1).into());
            }
            let spec = spec.ok_or("buttons set needs a spec")?;
            let enc = encode_button(&spec)?;
            let new = Device::set_button(&data, idx, enc);
            g.write_profile(&new, 1)?;
            let check = g.read_profile(1)?;
            let b = &Device::buttons(&check, n)[idx];
            println!("[{idx}] now {} -> {}", hex(b), decode_button(b));
        }
    }
    Ok(())
}

fn cmd_raw(g: &mut G304, sector: Option<u8>) -> CliResult {
    let size = g.info.size;
    let Some(sec) = sector else {
        for sec in 0..g.info.sectors {
            match g.d.read_sector(sec as u16, size) {
                Ok(data) => println!("sector {sec}: {}", hex(&data)),
                Err(e) => println!("sector {sec}: <{e}>"),
            }
        }
        return Ok(());
    };
    let data = g
        .d
        .read_sector(sec as u16, size)
        .map_err(|e| e.to_string())?;
    println!("{}", hex(&data));
    Ok(())
}

// ---------------------------------------------------------------------------
// macro

fn cmd_macro(
    g: &mut G304,
    action: MacroAction,
    index: Option<usize>,
    steps: Option<String>,
    play: bool,
) -> CliResult {
    let size = g.info.size;
    match action {
        MacroAction::Show => {
            let data = g
                .d
                .read_sector(MACRO_SECTOR, size)
                .map_err(|e| format!("cannot read macro sector: {e}"))?;
            println!(
                "macro sector {MACRO_SECTOR} (first 96 bytes): {}",
                hex(&data[..data.len().min(96)])
            );
            println!("decoded: {}", decode_macro(&data).join(" "));
            Ok(())
        }
        MacroAction::Clear => {
            g.d.write_sector(MACRO_SECTOR, &vec![0xFF; size])
                .map_err(|e| e.to_string())?;
            println!("macro sector {MACRO_SECTOR} cleared");
            Ok(())
        }
        MacroAction::Play => {
            let off = index.unwrap_or(0) as u16;
            g.d.execute_macro(MACRO_SECTOR, off)
                .map_err(|e| e.to_string())?;
            println!("executed macro at sector {MACRO_SECTOR} offset {off}");
            Ok(())
        }
        MacroAction::Stop => {
            // executing a macro that consists only of END aborts the running one
            g.d.execute_macro(MACRO_SECTOR, (size - 16) as u16)
                .map_err(|e| e.to_string())?;
            println!("macro engine stopped");
            Ok(())
        }
        MacroAction::Set => {
            let idx = index.ok_or("macro set needs a button index")?;
            if idx >= g.info.buttons as usize {
                return Err(format!("button index must be 0..{}", g.info.buttons as usize - 1).into());
            }
            let steps = steps.ok_or("macro set needs steps")?;
            let tokens: Vec<&str> = steps.split_whitespace().collect();
            let rec = encode_macro(&tokens)?;
            if rec.len() > size - 16 {
                return Err(format!(
                    "macro too long ({} bytes, max {})",
                    rec.len(),
                    size - 16
                )
                .into());
            }
            let mut payload = rec.clone();
            payload.resize(size, 0xFF);
            g.d.write_sector(MACRO_SECTOR, &payload)
                .map_err(|e| e.to_string())?;
            let data = g.read_profile(1)?;
            let enc = encode_macro_binding(MACRO_SECTOR, 0);
            let new = Device::set_button(&data, idx, enc);
            g.write_profile(&new, 1)?;
            let chk = g.read_profile(1)?;
            let b = &Device::buttons(&chk, g.info.buttons as usize)[idx];
            println!(
                "macro written ({} bytes) to sector {MACRO_SECTOR} offset 0",
                rec.len()
            );
            println!("[{idx}] now {} -> {}", hex(b), decode_button(b));
            if play {
                g.d.execute_macro(MACRO_SECTOR, 0)
                    .map_err(|e| e.to_string())?;
                println!("macro executed once for verification");
            }
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------
// crc / led

fn cmd_crc(g: &mut G304, start: Option<u16>) -> CliResult {
    let start = start.unwrap_or(0);
    let crcs = g.d.sector_crcs(start).map_err(|e| e.to_string())?;
    for (i, c) in crcs.iter().enumerate() {
        println!("sector {}: 0x{c:04X}", start as usize + i);
    }
    println!(
        "({} sectors reported; the stored CRC is the last 2 bytes of each sector)",
        crcs.len()
    );
    Ok(())
}

fn cmd_led(g: &mut G304, action: LedAction, persist: bool) -> CliResult {
    let (name, eff) = match action {
        LedAction::On => ("on", 1u8),
        LedAction::Blink => ("blink", 2u8),
    };
    let persist = if persist { 1u8 } else { 0u8 };
    let resp = g
        .d
        .req(0x8070, 0x05, &[0, eff, persist])
        .map_err(|e| e.to_string())?;
    println!(
        "LED {name}: effect={eff} persist={persist} -> {}",
        hex(&resp[..resp.len().min(4)])
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// measure

fn cmd_measure(seconds: f64) -> CliResult {
    let mouse = MouseInput::open().map_err(|e| e.to_string())?;
    println!("measuring for {seconds:?}s — MOVE THE MOUSE NOW");
    let mut stamps: Vec<Instant> = Vec::new();
    let end = Instant::now() + Duration::from_secs_f64(seconds);
    let mut buf = [0u8; 64];
    while Instant::now() < end {
        if let Ok(n) = mouse.read_timeout(&mut buf, 50) {
            if n > 0 {
                stamps.push(Instant::now());
            }
        }
    }
    if stamps.len() < 10 {
        println!(
            "only {} reports — not enough movement to measure",
            stamps.len()
        );
        return Ok(());
    }
    let mut deltas: Vec<f64> = stamps
        .windows(2)
        .map(|w| (w[1] - w[0]).as_secs_f64())
        .collect();
    deltas.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let med = deltas[deltas.len() / 2];
    println!(
        "reports: {}  median interval: {:.3} ms => ~{:.0} Hz",
        stamps.len(),
        med * 1000.0,
        1.0 / med
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// backup / restore

fn backup_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("backup.json")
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

fn cmd_backup(g: &mut G304) -> CliResult {
    let size = g.info.size;
    let mut sectors = serde_json::Map::new();
    for sec in 0..g.info.sectors {
        if let Ok(data) = g.d.read_sector(sec as u16, size) {
            sectors.insert(
                sec.to_string(),
                serde_json::Value::String(hex(&data)),
            );
        }
    }
    let out = serde_json::json!({
        "info": {
            "memory": g.info.memory,
            "profile": g.info.profile,
            "macro": g.info.macro_slot,
            "count": g.info.count,
            "oob": g.info.oob,
            "buttons": g.info.buttons,
            "sectors": g.info.sectors,
            "size": g.info.size,
            "shift": g.info.shift,
            "gbuttons": g.info.gbuttons,
        },
        "mode": g.d.get_mode().map_err(|e| e.to_string())?,
        "current_profile": g.d.get_current_profile().map_err(|e| e.to_string())?,
        "sectors": sectors,
    });
    let path = backup_path();
    let text = serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    let count = out["sectors"].as_object().map(|m| m.len()).unwrap_or(0);
    println!("backup written to {} ({count} sectors)", path.display());
    Ok(())
}

fn cmd_restore(g: &mut G304) -> CliResult {
    let path = backup_path();
    if !path.exists() {
        return Err(format!("no backup at {}", path.display()).into());
    }
    let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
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
    for (sec, hx) in entries {
        let data = hex_decode(&hx)?;
        if data.iter().all(|&b| b == 0xFF) {
            println!("sector {sec}: skipped (empty)");
            continue;
        }
        match g.d.write_sector(sec, &data) {
            Ok(()) => println!("sector {sec}: restored"),
            Err(e) => println!("sector {sec}: <{e}>"),
        }
    }
    Ok(())
}
