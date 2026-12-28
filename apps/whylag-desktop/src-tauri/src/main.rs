//! Binary entrypoint for the `WhyLag` desktop application.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    whylag_desktop_lib::run();
}
