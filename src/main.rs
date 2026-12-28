// SPDX-License-Identifier: MPL-2.0
#![windows_subsystem = "windows"]
mod art;
mod clipboard;
mod icons;
mod index;
mod install;
mod integration;
mod media;
mod model;
mod network;
mod office;
mod ops;
mod preview;
mod preview_types;
mod search;
mod shortcut;
mod signature;
mod trust;
mod ui;
mod updates;
fn main() {
    integration::dispatch();
    office::dispatch();
    ui::run()
}
