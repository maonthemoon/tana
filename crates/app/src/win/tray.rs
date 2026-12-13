//! 通知領域のアイコンとメニュー. rustyfilesの tray.rs を流用.

use std::cell::Cell;
use std::sync::mpsc::Receiver;
use tana_core::i18n::tr;
use windows::core::{w, Error, PCWSTR, Result};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::handover::{Request, WM_HANDOVER};

const WM_TRAY: u32 = WM_APP + 2;
const NIN_KEYSELECT: u32 = NIN_SELECT + 1;
const NEW_WINDOW: i32 = 1;
const EXIT: i32 = 2;
const SETTINGS: i32 = 3;
const MANUAL: i32 = 4;

pub struct Tray {
    pub hwnd: HWND,
    _state: Box<State>,
}

struct State {
    icon: HICON,
    taskbar_created: u32,
    added: Cell<bool>,
    version_four: Cell<bool>,
    requests: Receiver<Request>,
}

impl Tray {
    pub unsafe fn new(instance: HINSTANCE, requests: Receiver<Request>) -> Result<Self> {
        let class = w!("TanaTray");
        if RegisterClassW(&WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(window_proc),
            lpszClassName: class,
            ..Default::default()
        }) == 0
        {
            return Err(Error::from_thread());
        }
        let state = Box::new(State {
            icon: square_icon(instance)?,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            added: Cell::new(false),
            version_four: Cell::new(false),
            requests,
        });
        // トレイとパイプの通知を受ける非表示の窓. Explorerの再起動の通知も受け取る.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            Some(std::ptr::from_ref(&*state).cast()),
        )?;
        state.add_icon(hwnd);
        Ok(Self {
            hwnd,
            _state: state,
        })
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.icon);
        }
    }
}

impl State {
    unsafe fn add_icon(&self, hwnd: HWND) {
        let mut data = icon_data(hwnd);
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = self.icon;
        data.szTip[..4].copy_from_slice(&[b'T'.into(), b'a'.into(), b'n'.into(), b'a'.into()]);
        self.added.set(Shell_NotifyIconW(NIM_ADD, &data).as_bool());
        self.version_four.set(false);
        if self.added.get() {
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            self.version_four
                .set(Shell_NotifyIconW(NIM_SETVERSION, &data).as_bool());
        }
    }
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

unsafe fn square_icon(instance: HINSTANCE) -> Result<HICON> {
    const SIDE: usize = 16;
    let mask = [0u8; (SIDE / 8) * SIDE];
    let pixels = [0xff50_6dd4u32; SIDE * SIDE];
    CreateIcon(
        Some(instance),
        SIDE as i32,
        SIDE as i32,
        1,
        32,
        mask.as_ptr(),
        pixels.as_ptr().cast(),
    )
}

unsafe fn request_menu(hwnd: HWND) {
    let mut point = POINT::default();
    if GetCursorPos(&mut point).is_err() {
        return;
    }
    let _ = SetForegroundWindow(hwnd);
    super::favorites::after_reload_timeout(Some(std::time::Duration::from_millis(300)), move || {
        if IsWindow(Some(hwnd)).as_bool() {
            menu(hwnd, point);
        }
    });
}

unsafe fn menu(hwnd: HWND, point: POINT) {
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let lang = super::favorites::lang();
    let append = |id: i32, label| {
        let label = super::util::wide_os(tr(lang, label).as_ref());
        AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(label.as_ptr())).is_ok()
    };
    super::dark::apply_menu();
    let command = if append(NEW_WINDOW, "New window")
        && append(SETTINGS, "Settings")
        && append(MANUAL, "Manual")
        && AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()).is_ok()
        && append(EXIT, "Exit")
    {
        let _ = SetForegroundWindow(hwnd);
        TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            point.x,
            point.y,
            None,
            hwnd,
            None,
        )
        .0
    } else {
        0
    };
    let _ = DestroyMenu(menu);
    // 次に開くメニューがすぐに閉じるようにする(Win32のトレイメニューの約束).
    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
    match command {
        NEW_WINDOW => super::open_default_window(),
        SETTINGS => super::settings::open(),
        MANUAL => open_manual(hwnd, lang),
        EXIT => PostQuitMessage(0),
        _ => {}
    }
}

/// 配った`docs\manual.html`(exeの隣か1つ上の`docs`)を既定のブラウザーで開く. Webのマニュアルは見にいかない(hikidashiのK46と同じ).
unsafe fn open_manual(hwnd: HWND, lang: tana_core::i18n::Lang) {
    let found = std::env::current_exe().ok()
        .and_then(|exe| exe.parent().map(tana_core::manual::candidates))
        .and_then(|paths| paths.into_iter().find(|path| path.is_file()));
    match found {
        Some(path) => {
            super::diag::log(&format!("manual: open {}", path.display()));
            super::open_file::open(path);
        }
        None => {
            super::diag::log("manual: not found");
            let text = super::util::wide_os(tr(lang, MANUAL_MISSING).as_ref());
            let title = super::util::wide_os(tr(lang, "Tana").as_ref());
            MessageBoxW(Some(hwnd), PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONINFORMATION);
        }
    }
}

const MANUAL_MISSING: &str = "The manual was not found. The docs folder (docs\\manual.html) that comes with Tana.exe is needed.";

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        window_proc_inner(hwnd, msg, wp, lp)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wp, lp))
}

unsafe fn window_proc_inner(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = &*(lp.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
    }
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State;
    let Some(state) = state.as_ref() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_TRAY => {
            match super::util::loword(lp.0 as usize) as u32 {
                WM_LBUTTONUP | NIN_SELECT | NIN_KEYSELECT => super::show_last_window(),
                WM_CONTEXTMENU => request_menu(hwnd),
                WM_RBUTTONUP if !state.version_four.get() => request_menu(hwnd),
                _ => {}
            }
        }
        WM_HANDOVER => {
            for request in state.requests.try_iter() {
                let opened = super::log_open_result(request.target.and_then(super::handle_launch));
                let _ = request.reply.send(opened);
            }
        }
        super::clipboard::WM_CLIPBOARD_RESULT => super::file_ui::clipboard_ready(),
        super::fileops::WM_FILE_OPERATION => super::file_ui::update(),
        WM_TIMER if wp.0 == super::file_ui::TIMER => super::file_ui::update(),
        super::icons::WM_ICONS_READY => super::redraw_icons(),
        super::dict::WM_DICT_READY => super::refresh_filters(),
        super::favorites::WM_CONFIG_READY => super::favorites::receive(),
        super::favorites::WM_CONFIG_TIMEOUT => super::favorites::config_timeout(wp.0),
        super::pocket::WM_POCKET_READY => super::pocket::receive(),
        WM_SETTINGCHANGE | WM_THEMECHANGED => { super::theme::update_from_windows(); }
        WM_CLOSE => PostQuitMessage(0),
        WM_ENDSESSION if wp.0 != 0 => PostQuitMessage(0),
        WM_DESTROY => {
            if state.added.get() {
                let _ = Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
            }
        }
        m if m == state.taskbar_created && m != 0 => state.add_icon(hwnd),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}
