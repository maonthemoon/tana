//! タイトルバーと窓に今のテーマを反映する.

use super::theme::{is_dark, pal};
use super::util::rgb;
use std::cell::Cell;
use std::sync::OnceLock;
use windows::core::{s, w, BOOL, PCSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{
    RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

type AppMode = unsafe extern "system" fn(i32) -> i32;
type FlushMenus = unsafe extern "system" fn();
static MENU_API: OnceLock<Option<(AppMode, Option<FlushMenus>)>> = OnceLock::new();

/// メニューを開く前に, 裏のスレッドでuxthemeを読み込む.
pub fn prepare_menu() {
    MENU_API.get_or_init(|| unsafe {
        if build_number()? < 17763 {
            return None;
        }
        let module = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let get = |ordinal: usize| GetProcAddress(module, PCSTR(ordinal as *const u8));
        Some((std::mem::transmute::<_, AppMode>(get(135)?),
            get(136).map(|f| std::mem::transmute::<_, FlushMenus>(f))))
    });
}

/// hikidashiと同じuxthemeの呼び方で, 標準のメニューに今のテーマを反映する.
pub fn apply_menu() {
    thread_local! {
        static MODE: Cell<Option<bool>> = const { Cell::new(None) };
    }
    let Some(Some((set_mode, flush))) = MENU_API.get() else { return };
    let dark = is_dark();
    if MODE.replace(Some(dark)) != Some(dark) {
        unsafe {
            // 1809は真偽値, 1903以降はSetPreferredAppMode. 0と2は両方で使える.
            set_mode(if dark { 2 } else { 0 });
            if let Some(flush) = flush {
                flush();
            }
        }
    }
}

unsafe fn build_number() -> Option<u32> {
    let module = GetModuleHandleW(w!("ntdll.dll")).ok()?;
    let get_version: unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32 =
        std::mem::transmute(GetProcAddress(module, s!("RtlGetVersion"))?);
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    (get_version(&mut version) == 0).then_some(version.dwBuildNumber)
}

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
