//! UTF-16など, Win32に値を渡すための変換.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Foundation::COLORREF;

/// Windowsのファイル名を, 末尾に0を付けたUTF-16にする.
pub fn wide_os(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// 0xRRGGBBをGDIのCOLORREFにする.
pub fn rgb(c: u32) -> COLORREF {
    COLORREF(((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF))
}

pub fn loword(v: usize) -> u16 {
    (v & 0xFFFF) as u16
}
