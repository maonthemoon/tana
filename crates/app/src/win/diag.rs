//! 起動や窓の開閉をログに書く.

use std::fs::{create_dir_all, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use windows::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
use windows::Win32::System::SystemInformation::GetLocalTime;

pub fn log(message: &str) {
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let dir = PathBuf::from(base).join("Tana");
    let _ = create_dir_all(&dir);
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("tana.log"))
    {
        let time = unsafe { GetLocalTime() };
        let message = message.replace('\r', "\\r").replace('\n', "\\n");
        let line = format!(
            "{:02}:{:02}:{:02}.{:03} {message}\n",
            time.wHour, time.wMinute, time.wSecond, time.wMilliseconds,
        );
        let _ = file.write_all(line.as_bytes());
    }
}

/// Windowsの例外で落ちたときは例外コードを残す.
pub fn log_crashes() {
    unsafe {
        SetUnhandledExceptionFilter(Some(on_crash));
    }
}

unsafe extern "system" fn on_crash(info: *const EXCEPTION_POINTERS) -> i32 {
    if let Some(record) = info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) {
        log(&format!(
            "crash: code 0x{:08X}",
            record.ExceptionCode.0 as u32
        ));
    }
    // 終了はWindowsに任せる.
    0
}
