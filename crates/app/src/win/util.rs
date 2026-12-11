//! UTF-16など, Win32に値を渡すための変換.

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextLengthW, GetWindowTextW};

/// Windowsのファイル名を, 末尾に0を付けたUTF-16にする.
pub fn wide_os(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

pub unsafe fn edit_text(edit: HWND) -> OsString {
    let mut text = vec![0; GetWindowTextLengthW(edit).max(0) as usize + 1];
    let len = GetWindowTextW(edit, &mut text).max(0) as usize;
    OsString::from_wide(&text[..len])
}

/// 0xRRGGBBをGDIのCOLORREFにする.
pub fn rgb(c: u32) -> COLORREF {
    COLORREF(((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF))
}

pub fn loword(v: usize) -> u16 {
    (v & 0xFFFF) as u16
}
