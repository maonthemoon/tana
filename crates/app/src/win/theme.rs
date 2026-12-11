//! ライトとダークの色. 自動のときはWindowsの「既定のアプリモード」に合わせる(F76).

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use tana_core::config::Theme;
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, SendMessageW, WM_APP};

pub const WM_APPLY_THEME: u32 = WM_APP + 17;

thread_local! {
    static SETTING: Cell<Theme> = const { Cell::new(Theme::Auto) };
}

pub struct Palette {
    pub bg: u32,
    pub bg_subtle: u32,
    pub text: u32,
    pub text_secondary: u32,
    pub text_tertiary: u32,
    pub border: u32,
    pub border_faint: u32,
    pub field: u32,
    pub selected: u32,
    pub accent: u32,
}

pub const LIGHT: Palette = Palette {
    bg: 0xFAF9F5,
    bg_subtle: 0xF0EEE6,
    text: 0x141413,
    text_secondary: 0x3D3D3A,
    text_tertiary: 0x5E5D59,
    border: 0xD1CFC5,
    border_faint: 0xE8E6DC,
    field: 0xFFFFFF,
    selected: 0xE8E6DC,
    accent: 0xD97757,
};

pub const DARK: Palette = Palette {
    bg: 0x1F1E1D,
    bg_subtle: 0x262624,
    text: 0xFAF9F5,
    text_secondary: 0xD1CFC5,
    text_tertiary: 0x9C9A92,
    border: 0x3D3D3A,
    border_faint: 0x30302E,
    field: 0x2B2A28,
    selected: 0x30302E,
    accent: 0xD97757,
};

static DARK_ON: AtomicBool = AtomicBool::new(false);

pub fn pal() -> &'static Palette {
    if is_dark() {
        &DARK
    } else {
        &LIGHT
    }
}

pub fn is_dark() -> bool {
    DARK_ON.load(Ordering::Relaxed)
}

pub fn set(setting: Theme) {
    SETTING.set(setting);
    let dark = match setting {
        Theme::Auto => windows_dark(),
        Theme::Light => false,
        Theme::Dark => true,
    };
    DARK_ON.store(dark, Ordering::Relaxed);
    apply();
}

/// Windowsの「既定のアプリモード」を読み直す. 変わったらtrue.
pub fn update_from_windows() -> bool {
    if SETTING.get() != Theme::Auto {
        return false;
    }
    let dark = windows_dark();
    let changed = DARK_ON.swap(dark, Ordering::Relaxed) != dark;
    if changed {
        apply();
    }
    changed
}

fn apply() {
    unsafe extern "system" fn notify(hwnd: HWND, _: LPARAM) -> BOOL {
        SendMessageW(hwnd, WM_APPLY_THEME, None, None);
        true.into()
    }
    super::dark::apply_menu();
    unsafe { let _ = EnumThreadWindows(GetCurrentThreadId(), Some(notify), LPARAM(0)); }
    super::context_menu::log_menu(if is_dark() { "theme: dark" } else { "theme: light" }.into());
}

fn windows_dark() -> bool {
    let mut light = 1u32;
    let mut size = std::mem::size_of_val(&light) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut light as *mut u32).cast()),
            Some(&mut size),
        )
    };
    result.is_ok() && light == 0
}
