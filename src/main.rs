#![windows_subsystem = "windows"]
mod clipboard;
mod icons;
mod index;
mod model;
mod ops;
mod search;
mod ui;
fn main() {
    ui::run()
}
