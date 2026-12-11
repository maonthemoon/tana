//! 起動や窓の開閉をログに書く.

use std::fs::{create_dir_all, OpenOptions};
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::PCWSTR;
use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows::Win32::Storage::FileSystem::{CreateFileW, WriteFile, FILE_APPEND_DATA, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_ALWAYS};
use windows::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, SetUnhandledExceptionFilter, EXCEPTION_POINTERS, EXCEPTION_CONTINUE_SEARCH};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{GetCurrentThreadId, SetThreadStackGuarantee};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT};

static UI_THREAD: AtomicU32 = AtomicU32::new(0);
static VECTORED_COUNT: AtomicU32 = AtomicU32::new(0);

pub fn mark_ui_thread() { UI_THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed); }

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
    std::panic::set_hook(Box::new(|info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string panic payload");
        let location = info.location().map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown:0".into());
        log(&format!("panic: {message} at {location}"));
    }));
    unsafe {
        SetUnhandledExceptionFilter(Some(on_crash));
        let mut guarantee = 64 * 1024;
        let _ = SetThreadStackGuarantee(&mut guarantee);
        let _ = AddVectoredExceptionHandler(1, Some(on_vectored_exception));
    }
}

unsafe extern "system" fn on_vectored_exception(info: *mut EXCEPTION_POINTERS) -> i32 {
    const RUST_PANIC: u32 = 0x2047_4343;
    const DEBUG_PRINT: u32 = 0x4001_0006;
    const DEBUG_PRINT_WIDE: u32 = 0x4001_000A;
    const THREAD_NAME: u32 = 0x406D_1388;
    if let Some(record) = info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) {
        let code = record.ExceptionCode.0 as u32;
        if !matches!(code, RUST_PANIC | DEBUG_PRINT | DEBUG_PRINT_WIDE | THREAD_NAME) {
            if VECTORED_COUNT.fetch_add(1, Ordering::Relaxed) < 5 {
                write_exception_line("crash", code, record.ExceptionAddress as usize);
            }
        }
    }
    EXCEPTION_CONTINUE_SEARCH
}

unsafe fn write_exception_line(prefix: &str, code: u32, address: usize) {
    let mut module = windows::Win32::Foundation::HMODULE::default();
    let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let mut name = [0u16; 32768];
    let (module_name, offset) = if GetModuleHandleExW(flags, PCWSTR(address as *const u16), &mut module).is_ok() {
        let len = GetModuleFileNameW(Some(module), &mut name);
        let full = String::from_utf16_lossy(&name[..len as usize]);
        let base = full.rsplit(['\\', '/']).next().unwrap_or(&full);
        let base_address = module.0 as usize;
        (base.to_owned(), address.saturating_sub(base_address))
    } else { ("unknown".into(), address) };
    let thread = GetCurrentThreadId();
    let ui = thread == UI_THREAD.load(Ordering::Relaxed);
    write_crash_line(&format!("{prefix}: code 0x{code:08X} module {module_name} offset 0x{offset:X} thread {thread} ui={}", if ui {"yes"} else {"no"}));
}

unsafe fn write_crash_line(message: &str) {
    let Some(base) = std::env::var_os("LOCALAPPDATA") else { return };
    let path = std::path::PathBuf::from(base).join("Tana").join("tana.log");
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let Ok(handle) = CreateFileW(PCWSTR(wide.as_ptr()), FILE_APPEND_DATA.0, FILE_SHARE_READ | FILE_SHARE_WRITE,
        None, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, None) else { return };
    if handle == INVALID_HANDLE_VALUE { return; }
    let time = GetLocalTime();
    let line = format!("{:02}:{:02}:{:02}.{:03} {message}\n", time.wHour, time.wMinute, time.wSecond, time.wMilliseconds);
    let bytes = line.as_bytes();
    let mut written = 0;
    let _ = WriteFile(handle, Some(bytes), Some(&mut written), None);
    let _ = windows::Win32::Foundation::CloseHandle(handle);
}

unsafe extern "system" fn on_crash(info: *const EXCEPTION_POINTERS) -> i32 {
    if let Some(record) = info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) {
        write_exception_line("fatal", record.ExceptionCode.0 as u32, record.ExceptionAddress as usize);
    }
    // 終了はWindowsに任せる.
    0
}
