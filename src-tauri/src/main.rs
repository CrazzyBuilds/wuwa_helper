// Prevents additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(err) = wuwa_helper_lib::run() {
        eprintln!("fatal: failed to launch WuWa Helper: {err}");
        std::process::exit(1);
    }
}
