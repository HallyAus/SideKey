#![cfg_attr(not(test), windows_subsystem = "windows")]
mod actions;
mod battery;
mod devices;
mod edge;
mod extensions;
mod hosts;
mod input;
mod keyboard;
mod maintenance;
mod migrate;
mod model;
mod pointer;
mod profiles;
mod share;
mod special;
mod spotlight;
mod startup;
mod ui;
fn main() {
    ui::launch()
}
