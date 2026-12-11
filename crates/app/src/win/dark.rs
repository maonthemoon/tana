//! タイトルバーと窓に今のテーマを反映する.

use super::theme::{is_dark, pal};
use super::util::rgb;
use std::cell::Cell;
use std::sync::OnceLock;
use windows::core::{s, w, BOOL, PCSTR, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{
    RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Win32::UI::Controls::SetWindowTheme;
use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;

type AppMode = unsafe extern "system" fn(i32) -> i32;
type FlushMenus = unsafe extern "system" fn();
type AllowWindow = unsafe extern "system" fn(HWND, BOOL) -> BOOL;

struct ThemeApi {
    menu: Option<AppMode>,
    flush: Option<FlushMenus>,
    allow_window: Option<AllowWindow>,
    has_app_mode: bool,
}

static API: OnceLock<Option<ThemeApi>> = OnceLock::new();

/// メニューを開く前に, 裏のスレッドでuxthemeを読み込む.
pub fn prepare_menu() {
    API.get_or_init(|| unsafe {
        let build = build_number()?;
        if build < 17763 {
            return None;
        }
        // SetWindowThemeを静的にインポートしているので, DLLは起動時に読み込まれている.
        let module = GetModuleHandleW(w!("uxtheme.dll")).ok()?;
        let get = |ordinal: usize| GetProcAddress(module, PCSTR(ordinal as *const u8));
        Some(ThemeApi {
            menu: get(135).map(|f| std::mem::transmute::<_, AppMode>(f)),
            flush: get(136).map(|f| std::mem::transmute::<_, FlushMenus>(f)),
            allow_window: get(133).map(|f| std::mem::transmute::<_, AllowWindow>(f)),
            has_app_mode: build >= 18362,
        })
    });
}

/// hikidashiと同じuxthemeの呼び方で, 標準のメニューに今のテーマを反映する.
pub fn apply_menu() {
    thread_local! {
        static MODE: Cell<Option<bool>> = const { Cell::new(None) };
    }
    let Some(Some(api)) = API.get() else { return };
    let dark = is_dark();
    if MODE.replace(Some(dark)) != Some(dark) {
        unsafe {
            if let Some(set_mode) = api.menu {
                // 1809は真偽値, 1903以降はForceDark(2) / ForceLight(3).
                let mode = if api.has_app_mode { if dark { 2 } else { 3 } } else { i32::from(dark) };
                set_mode(mode);
            }
            if let Some(flush) = api.flush {
                flush();
            }
        }
    }
}

/// hikidashiの`apply_control`と同じテーマを標準コントロールに付ける.
pub(super) fn apply_control(hwnd: HWND) {
    let mut class = [0u16; 32];
    let len = unsafe { GetClassNameW(hwnd, &mut class) }.max(0) as usize;
    let dark_name = match String::from_utf16_lossy(&class[..len]).as_str() {
        "Edit" | "ComboBox" => w!("DarkMode_CFD"),
        "ListBox" | "ComboLBox" => w!("DarkMode_Explorer"),
        _ => return,
    };
    let dark = is_dark();
    unsafe {
        if let Some(allow) = API.get().and_then(Option::as_ref).and_then(|api| api.allow_window) {
            let _ = allow(hwnd, BOOL(dark as i32));
        }
        let _ = SetWindowTheme(hwnd, if dark { dark_name } else { PCWSTR::null() }, PCWSTR::null());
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
