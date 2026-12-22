#![cfg_attr(not(test), windows_subsystem = "windows")]
mod actions;
mod assistants;
mod battery;
mod battery_history;
mod devices;
mod edge;
mod extensions;
mod hosts;
mod input;
mod keyboard;
mod maintenance;
mod microphone;
mod migrate;
mod model;
mod pointer;
mod profiles;
mod share;
mod special;
mod spotlight;
mod startup;
mod traffic;
mod ui;
fn main() {
    ui::launch()
}
