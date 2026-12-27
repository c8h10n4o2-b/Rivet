#![windows_subsystem = "windows"]
mod art;
mod clipboard;
mod icons;
mod index;
mod model;
mod ops;
mod preview;
mod search;
mod ui;
fn main() {
    ui::run()
}
