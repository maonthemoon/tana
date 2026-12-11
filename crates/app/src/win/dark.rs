//! タイトルバーと窓に今のテーマを反映する.

use super::theme::{is_dark, pal};
use super::util::rgb;
use windows::core::BOOL;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{
    RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
};

/// Windows 10はライトかダーク, Windows 11は色の組に合わせる.
pub fn apply(hwnd: HWND) {
    let on = BOOL(is_dark() as i32);
    let (bg, fg) = (rgb(pal().bg), rgb(pal().text));
    unsafe {
        let dark = std::ptr::from_ref(&on).cast();
        if DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, dark, 4).is_err() {
            // Windows 10の一部では19番.
            let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(19), dark, 4);
        }
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, std::ptr::from_ref(&bg).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR, std::ptr::from_ref(&fg).cast(), 4);
        let _ = RedrawWindow(
            Some(hwnd),
            None,
            None,
            RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
        );
    }
}
