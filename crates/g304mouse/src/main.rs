//! G304mouse — one executable for the whole tool.
//!
//! * no arguments (double-click)       → GUI
//! * `--gui`                           → GUI explicitly
//! * any other argument (`info`, `dpi 400,800`, `backup`, …) → CLI
//!
//! The CLI path is the exact same code as `g304.exe`, so output stays
//! byte-identical.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let wants_gui = args.is_empty() || args[0] == "--gui";
    if wants_gui {
        // Double-clicking a console-subsystem exe allocates a console window;
        // detach so the GUI is not accompanied by a stray black window. When
        // started from an existing console this only detaches from that
        // console (the parent shell is unaffected).
        detach_console();
        g304_gui::run_gui();
    } else {
        g304ctl::run_from_env();
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn FreeConsole() -> i32;
}

#[cfg(windows)]
fn detach_console() {
    // SAFETY: FreeConsole takes no arguments; it fails harmlessly when the
    // process has no console attached.
    unsafe {
        FreeConsole();
    }
}

#[cfg(not(windows))]
fn detach_console() {}
