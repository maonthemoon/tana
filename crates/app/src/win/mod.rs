//! Win32の窓とメッセージの処理.

mod dark;
mod diag;
mod paint;
mod theme;
mod util;

use std::cell::Cell;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use tana_core::placement::{initial_window_rect, Rect};
use windows::core::{w, Error, PCWSTR, Result};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT, VK_W};
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, FOLDERID_Downloads, KF_FLAG_DONT_VERIFY};
use windows::Win32::UI::WindowsAndMessaging::*;

use util::wide_os;

struct Window {
    number: u32,
    folder: PathBuf,
    dpi: Cell<u32>,
    edit: Cell<HWND>,
    font: Cell<HFONT>,
    edit_brush: Cell<HBRUSH>,
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.font.get().into());
            let _ = DeleteObject(self.edit_brush.get().into());
        }
    }
}

pub fn run() {
    diag::log(&format!(
        "start: Tana {} pid={}",
        env!("CARGO_PKG_VERSION"),
        std::process::id()
    ));
    diag::log_crashes();
    if let Err(error) = unsafe { run_window() } {
        diag::log(&format!("error: {error}"));
        std::process::exit(1);
    }
}

unsafe fn run_window() -> Result<()> {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let instance = HINSTANCE(GetModuleHandleW(None)?.0);
    let class = w!("TanaWindow");
    if RegisterClassW(&WNDCLASSW {
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpfnWndProc: Some(window_proc),
        lpszClassName: class,
        style: CS_HREDRAW | CS_VREDRAW,
        ..Default::default()
    }) == 0
    {
        return Err(Error::from_thread());
    }

    theme::update_from_windows();
    let folder = start_folder()?;
    let title = wide_os(folder.file_name().unwrap_or(folder.as_os_str()));
    let (rect, dpi) = startup_placement()?;
    // WM_NCCREATEからWM_NCDESTROYまで, 窓にこの状態のアドレスを渡す.
    let window = Window {
        number: 1,
        folder,
        dpi: Cell::new(dpi),
        edit: Cell::default(),
        font: Cell::default(),
        edit_brush: Cell::default(),
    };
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        class,
        PCWSTR(title.as_ptr()),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top,
        None,
        None,
        Some(instance),
        Some(std::ptr::from_ref(&window).cast()),
    )?;
    diag::log(&format!(
        "window: open {} {}",
        window.number,
        window.folder.display()
    ));
    let _ = ShowWindow(hwnd, SW_SHOWNORMAL);

    let mut msg = MSG::default();
    loop {
        match GetMessageW(&mut msg, None, 0, 0).0 {
            -1 => {
                let error = Error::from_thread();
                let _ = DestroyWindow(hwnd);
                return Err(error);
            }
            0 => return Ok(()),
            _ => {}
        }
        // EDITにフォーカスがあるときも, Ctrl+Wを窓に届ける.
        if (msg.hwnd == hwnd || msg.hwnd == window.edit.get())
            && msg.message == WM_KEYDOWN
            && msg.wParam.0 == VK_W.0 as usize
            && GetKeyState(VK_CONTROL.0 as i32) < 0
            && GetKeyState(VK_SHIFT.0 as i32) >= 0
        {
            SendMessageW(hwnd, WM_CLOSE, None, None);
            continue;
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

fn start_folder() -> Result<PathBuf> {
    if let Some(folder) = std::env::var_os("TANA_HOME_DIR") {
        return Ok(PathBuf::from(folder));
    }
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DONT_VERIFY, None)?;
        let folder = PathBuf::from(std::ffi::OsString::from_wide(path.as_wide()));
        CoTaskMemFree(Some(path.0.cast()));
        Ok(folder)
    }
}

unsafe fn startup_placement() -> Result<(Rect, u32)> {
    let mut cursor = POINT::default();
    GetCursorPos(&mut cursor)?;
    let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    GetMonitorInfoW(monitor, &mut info).ok()?;
    let RECT {
        left,
        top,
        right,
        bottom,
    } = info.rcWork;
    let (mut dpi, mut dpi_y) = (96, 96);
    let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
    let work_area = Rect {
        left,
        top,
        right,
        bottom,
    };
    Ok((initial_window_rect(work_area, dpi), dpi))
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = &*(lp.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
    }
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window;
    let Some(window) = state.as_ref() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_CREATE => {
            let path = wide_os(window.folder.as_os_str());
            let instance = (*(lp.0 as *const CREATESTRUCTW)).hInstance;
            let Ok(edit) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                PCWSTR(path.as_ptr()),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE((ES_AUTOHSCROLL | ES_READONLY) as u32),
                0,
                0,
                0,
                0,
                Some(hwnd),
                None,
                Some(instance),
                None,
            ) else {
                return LRESULT(-1);
            };
            window.edit.set(edit);
            window.update_font();
            window.update_edit_brush();
            dark::apply(hwnd);
            window.layout(hwnd);
            LRESULT(0)
        }
        WM_SIZE => {
            window.layout(hwnd);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            window.dpi.set(util::loword(wp.0).into());
            window.update_font();
            let bounds = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            window.layout(hwnd);
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED => {
            if theme::update_from_windows() {
                window.update_edit_brush();
                dark::apply(hwnd);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        // 読み取り専用のEDITはWM_CTLCOLORSTATICで色を問い合わせる.
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC if lp.0 == window.edit.get().0 as isize => {
            let brush = paint::edit_colors(HDC(wp.0 as *mut _), window.edit_brush.get());
            LRESULT(brush.0 as isize)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint::paint(hwnd, window.font.get(), window.dpi.get());
            LRESULT(0)
        }
        WM_DESTROY => {
            if !window.edit.get().is_invalid() {
                diag::log(&format!("window: close {}", window.number));
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

impl Window {
    unsafe fn layout(&self, hwnd: HWND) {
        let edit = self.edit.get();
        let mut client = RECT::default();
        if edit.is_invalid() || GetClientRect(hwnd, &mut client).is_err() {
            return;
        }
        let rect = paint::edit_rect(client.right, self.dpi.get());
        let _ = MoveWindow(
            edit,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            true,
        );
    }

    unsafe fn update_font(&self) {
        let new = paint::font(self.dpi.get());
        if new.is_invalid() {
            return;
        }
        let old = self.font.replace(new);
        SendMessageW(self.edit.get(), WM_SETFONT, Some(WPARAM(new.0 as usize)), None);
        let _ = DeleteObject(old.into());
    }

    unsafe fn update_edit_brush(&self) {
        let new = CreateSolidBrush(util::rgb(theme::pal().field));
        let old = self.edit_brush.replace(new);
        let _ = DeleteObject(old.into());
    }
}
