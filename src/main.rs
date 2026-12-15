#![cfg_attr(not(test), windows_subsystem = "windows")]

mod battery;
mod bluetooth;
mod phone_update;
mod protocol;
mod ui;

fn main() {
    ui::run(std::env::args().skip(1).any(|arg| arg == "--demo"));
}
