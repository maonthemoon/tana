//! 棚(Tana): Windows向けの軽いファイルマネージャー.
#![cfg_attr(windows, windows_subsystem = "windows")]

// windowsのCOM実装マクロが参照する型を, 既存の依存から公開する.
#[cfg(windows)]
extern crate self as windows_core;
#[cfg(windows)]
pub use windows::core::*;

#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    win::run();
}

#[cfg(not(windows))]
fn main() {}
