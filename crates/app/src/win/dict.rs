//! hikidashiのdict.rsをもとに, ローカルのSKK-JISYO.Lを裏で読む.

use super::diag;
use std::path::PathBuf;
use std::sync::OnceLock;
use tana_core::listing::Dict;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::{MultiByteToWideChar, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_DICT_READY: u32 = WM_APP + 7;
static DICT: OnceLock<Dict> = OnceLock::new();
const FILE_NAME: &str = "SKK-JISYO.L";
// EUC-JP (JIS X 0208と0212).
const CP_EUC_JP: u32 = 20932;

pub fn get() -> Option<&'static Dict> {
    DICT.get()
}

pub fn start(tray: HWND) {
    let tray = tray.0 as usize;
    if let Err(error) = std::thread::Builder::new().name("tana-dict".into()).spawn(move || {
        let beside_exe = std::env::current_exe().ok().map(|path| path.with_file_name(FILE_NAME));
        let fallback = std::env::var_os("LOCALAPPDATA")
            .map(|dir| PathBuf::from(dir).join("Hikidashi").join(FILE_NAME));
        for path in beside_exe.into_iter().chain(fallback) {
            let Ok(bytes) = std::fs::read(path) else { continue };
            let Some(text) = decode(&bytes) else { continue };
            let dict = Dict::parse(&text);
            if dict.is_empty() {
                continue;
            }
            let count = dict.len();
            let _ = DICT.set(dict);
            diag::log(&format!("dict: {count} words"));
            let _ = unsafe {
                PostMessageW(Some(HWND(tray as *mut _)), WM_DICT_READY, WPARAM(0), LPARAM(0))
            };
            return;
        }
        diag::log("dict: not found");
    }) {
        diag::log(&format!("error: dict: {error}"));
        diag::log("dict: not found");
    }
}

fn decode(bytes: &[u8]) -> Option<String> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Some(text.to_owned());
    }
    let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    unsafe {
        let size = MultiByteToWideChar(CP_EUC_JP, flags, bytes, None);
        if size <= 0 {
            return None;
        }
        let mut buf = vec![0u16; size as usize];
        let size = MultiByteToWideChar(CP_EUC_JP, flags, bytes, Some(&mut buf));
        (size > 0).then(|| String::from_utf16_lossy(&buf[..size as usize]))
    }
}
