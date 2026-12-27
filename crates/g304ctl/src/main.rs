//! `g304.exe` — thin wrapper around the shared CLI implementation.
//!
//! The merged executable (`G304mouse.exe`) calls the same
//! [`g304ctl::run_from_env`], so both binaries stay byte-identical in output.

fn main() {
    g304ctl::run_from_env();
}
