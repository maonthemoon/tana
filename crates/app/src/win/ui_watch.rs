//! 画面のスレッドが1秒以上応答しないときに記録する(rustyfilesの ui_watch.rs より).

use super::diag;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, IsWindow, SendMessageTimeoutW, HWND_MESSAGE, SMTO_BLOCK,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_NULL,
};

const INTERVAL: Duration = Duration::from_millis(250);
const STUCK: Duration = Duration::from_secs(1);

pub fn start() {
    // 画面のスレッド上に, WM_NULLに応答するだけの窓を作る.
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("STATIC"), w!("Tana UI Watch"), WINDOW_STYLE(0),
            0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None,
        )
    }) else {
        return;
    };
    let window = hwnd.0 as usize;
    if thread::Builder::new().name("tana-ui-watch".into()).spawn(move || {
        let hwnd = HWND(window as *mut _);
        let mut reported = false;
        loop {
            thread::sleep(INTERVAL);
            let asked = Instant::now();
            let responded = unsafe {
                SendMessageTimeoutW(
                    hwnd, WM_NULL, WPARAM(0), LPARAM(0), SMTO_BLOCK, STUCK.as_millis() as u32, None,
                )
            }.0 != 0;
            if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
                break;
            }
            if responded {
                reported = false;
            } else if !reported && asked.elapsed() >= STUCK {
                diag::log(&format!("stuck: ui {}ms", asked.elapsed().as_millis()));
                reported = true;
            }
        }
    }).is_err() {
        let _ = unsafe { DestroyWindow(hwnd) };
    }
}
