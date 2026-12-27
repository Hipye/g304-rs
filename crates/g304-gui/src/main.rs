//! `g304gui.exe` — standalone GUI binary for development.
//!
//! The shipped executable is the merged `G304mouse.exe`, which calls the same
//! [`g304_gui::run_gui`].

fn main() {
    g304_gui::run_gui();
}
