//! Win32の窓とメッセージの処理.

mod address;
mod box_folder;
mod clipboard;
mod context_menu;
mod dark;
mod diag;
mod dict;
mod drag_drop;
mod drag_out;
mod file_ui;
mod fileops;
mod folder_view;
mod handover;
mod icons;
mod list_input;
mod netprobe;
mod open_file;
mod operation_windows;
mod paint;
mod read_folder;
mod rename_ui;
mod single_instance;
mod theme;
mod tray;
mod ui_watch;
mod util;
mod watch_folder;
mod within;

use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use folder_view::{FolderView, HIGHLIGHT_TIMER, LOADING_TIMER, READ_TIMER};
use list_input::WM_HIDDEN_CHANGED;
use read_folder::WM_FOLDER_READ;
use tana_core::launch::{target_from_args_with, LaunchTarget};
use tana_core::placement::{initial_window_rect, Rect};
use windows::core::{w, Error, PCWSTR, Result};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::SS_OWNERDRAW;
use windows::Win32::Storage::FileSystem::GetFullPathNameW;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, SetFocus, VK_CONTROL, VK_ESCAPE, VK_L, VK_MENU, VK_N, VK_SHIFT, VK_W,
};
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, FOLDERID_Downloads, KF_FLAG_DONT_VERIFY};
use windows::Win32::UI::WindowsAndMessaging::*;

use util::wide_os;

const FILE_STATUS_TIMER: usize = 4;
const FILE_STATUS_TIME: Duration = Duration::from_secs(3);
const WINDOW_CLASS: PCWSTR = w!("TanaWindow");

thread_local! {
    // 前面にした順. 最後に使った窓を閉じたら, その前の窓が末尾に残る.
    static WINDOWS: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    static SHOW_HIDDEN: Cell<bool> = const { Cell::new(false) };
    static NEXT_NUMBER: Cell<u32> = const { Cell::new(1) };
}

struct Window {
    number: u32,
    view: RefCell<FolderView>,
    e2e: bool,
    scrollbar: Cell<HWND>,
    last_click: Cell<Option<OsString>>,
    drag_press: RefCell<Option<list_input::DragPress>>,
    context_menu: RefCell<Option<context_menu::Pending>>,
    drop_registered: Cell<bool>,
    dpi: Cell<u32>,
    edit: Cell<HWND>,
    filter_edit: Cell<HWND>,
    rename_edit: RefCell<Option<rename_ui::RenameEdit>>,
    rename_composing: Cell<bool>,
    pending_folder_edit: RefCell<Option<PathBuf>>,
    completions: Cell<HWND>,
    address: RefCell<address::Address>,
    writing_address: Cell<bool>,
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
    diag::mark_ui_thread();
    diag::log_crashes();
    let startup = (|| {
        let launch = handover::Launch::current().map_err(Error::from)?;
        let primary = single_instance::acquire(&launch)?;
        Ok::<_, Error>((launch, primary))
    })();
    let (launch, primary) = match startup {
        Ok((launch, Some(primary))) => (launch, primary),
        Ok((_, None)) => return,
        Err(error) => {
            diag::log(&format!("error: {error}"));
            std::process::exit(1);
        }
    };
    diag::log(&format!(
        "start: Tana {} pid={}",
        env!("CARGO_PKG_VERSION"),
        std::process::id()
    ));
    let exit_code = match unsafe { run_windows(&primary, launch) } {
        Ok(()) => 0,
        Err(error) => {
            diag::log(&format!("error: {error}"));
            1
        }
    };
    diag::log("exit");
    // Windowsがプロセスを片付けるまでミューテックスを保持する.
    std::process::exit(exit_code);
}

unsafe fn run_windows(primary: &single_instance::Primary, launch: handover::Launch) -> Result<()> {
    let _ole = drag_drop::Ole::initialize()?;
    let target = launch_target(&launch)?;
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let instance = HINSTANCE(GetModuleHandleW(None)?.0);
    if RegisterClassW(&WNDCLASSW {
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpfnWndProc: Some(window_proc),
        lpszClassName: WINDOW_CLASS,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        ..Default::default()
    }) == 0
    {
        return Err(Error::from_thread());
    }

    theme::update_from_windows();
    operation_windows::register(instance)?;
    let (requests, incoming) = std::sync::mpsc::channel();
    let tray = tray::Tray::new(instance, incoming)?;
    file_ui::initialize(tray.hwnd).map_err(Error::from)?;
    icons::initialize(tray.hwnd);
    handover::serve(primary, tray.hwnd, requests)?;
    ui_watch::start();
    create_window(target)?;
    dict::start(tray.hwnd);
    let result = message_loop();
    let windows = WINDOWS.with(|windows| windows.borrow().clone());
    for hwnd in windows {
        let _ = DestroyWindow(hwnd);
    }
    result
}

fn launch_target(launch: &handover::Launch) -> Result<LaunchTarget> {
    if let Some(target) = target_from_args_with(&launch.args, &launch.cwd, |arg| {
        diag::log(&format!("args: ignored {}", arg.to_string_lossy()));
    }, |path| {
        let path = full_path(path).ok()?;
        match address::check_target(&path)? {
            address::Target::Folder(folder) => Some(LaunchTarget { folder, select: None }),
            address::Target::File(path) => Some(LaunchTarget {
                folder: path.parent()?.to_path_buf(),
                select: Some(path.file_name()?.to_os_string()),
            }),
            address::Target::Unavailable(_) => None,
        }
    }) {
        Ok(target)
    } else {
        Ok(LaunchTarget { folder: start_folder()?, select: None })
    }
}

fn full_path(path: &std::path::Path) -> Result<PathBuf> {
    let input: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut output = vec![0u16; 32_768];
    let written = unsafe { GetFullPathNameW(PCWSTR(input.as_ptr()), Some(&mut output), None) };
    if written == 0 || written >= output.len() as u32 {
        return Err(Error::from_thread());
    }
    output.truncate(written as usize);
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&output)))
}

fn forwarded_target(launch: handover::Launch) -> Result<LaunchTarget> {
    let args: Vec<_> = launch.args.iter().map(|arg| arg.to_string_lossy()).collect();
    diag::log(&format!("handover: {}", args.join(" ")));
    launch_target(&launch)
}

fn open_default_window() {
    log_open_result(start_folder().and_then(open_window));
}

fn log_open_result(result: Result<()>) -> bool {
    if let Err(error) = result {
        diag::log(&format!("error: {error}"));
        return false;
    }
    true
}

unsafe fn show_last_window() {
    let last = WINDOWS.with(|windows| windows.borrow().last().copied());
    if let Some(hwnd) = last {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    } else {
        open_default_window();
    }
}

fn open_window(folder: PathBuf) -> Result<()> {
    open_target(LaunchTarget { folder, select: None })
}

fn open_target(target: LaunchTarget) -> Result<()> {
    unsafe { create_window(target) }
}

unsafe fn create_window(target: LaunchTarget) -> Result<()> {
    let instance = HINSTANCE(GetModuleHandleW(None)?.0);
    let view = FolderView::new(&target.folder, target.select);
    let title = view.title();
    let (rect, dpi) = startup_placement()?;
    let window = Rc::new(Window {
        number: NEXT_NUMBER.get(),
        view: RefCell::new(view),
        e2e: std::env::var_os("TANA_E2E").is_some_and(|value| value == "1"),
        scrollbar: Cell::default(),
        last_click: Cell::default(),
        drag_press: RefCell::default(),
        context_menu: RefCell::default(),
        drop_registered: Cell::default(),
        dpi: Cell::new(dpi),
        edit: Cell::default(),
        filter_edit: Cell::default(),
        rename_edit: RefCell::default(),
        rename_composing: Cell::default(),
        pending_folder_edit: RefCell::default(),
        completions: Cell::default(),
        address: RefCell::default(),
        writing_address: Cell::default(),
        font: Cell::default(),
        edit_brush: Cell::default(),
    });
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        WINDOW_CLASS,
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
    NEXT_NUMBER.set(window.number + 1);
    WINDOWS.with(|windows| windows.borrow_mut().push(hwnd));
    match drag_drop::register(hwnd, &window) {
        Ok(()) => window.drop_registered.set(true),
        Err(error) => diag::log(&format!("error: registering drop target: {error}")),
    }
    diag::log(&format!(
        "window: open {} {}",
        window.number,
        window.view.borrow().folder().display()
    ));
    window.view.borrow_mut().start(hwnd);
    window.refresh_list(hwnd);
    let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
    let _ = SetForegroundWindow(hwnd);
    if GetForegroundWindow() == hwnd {
        let _ = SetFocus(Some(hwnd));
    }
    Ok(())
}

unsafe fn message_loop() -> Result<()> {
    let mut msg = MSG::default();
    loop {
        match GetMessageW(&mut msg, None, 0, 0).0 {
            -1 => return Err(Error::from_thread()),
            0 => return Ok(()),
            _ => {}
        }
        if rename_ui::handle_outside_click(&msg)
            || operation_windows::handle_key(&msg) || handle_window_shortcut(&msg)
        {
            continue;
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

unsafe fn handle_window_shortcut(msg: &MSG) -> bool {
    if !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
        return false;
    }
    let hwnd = GetAncestor(msg.hwnd, GA_ROOT);
    if !WINDOWS.with(|windows| windows.borrow().contains(&hwnd)) {
        return false;
    }
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window;
    if state.is_null() {
        return false;
    }
    Rc::increment_strong_count(state);
    let window = Rc::from_raw(state);
    if msg.wParam.0 == VK_ESCAPE.0 as usize && window.cancel_context_menu(hwnd) {
        return true;
    }
    if window.rename_handle() == msg.hwnd {
        return window.rename_key(hwnd, msg);
    }
    // 編集欄にフォーカスがあっても窓のショートカットは使える.
    if msg.message == WM_KEYDOWN
        && GetKeyState(VK_CONTROL.0 as i32) < 0
        && GetKeyState(VK_SHIFT.0 as i32) >= 0
    {
        if msg.wParam.0 == VK_L.0 as usize && GetKeyState(VK_MENU.0 as i32) >= 0 {
            window.focus_address();
            return true;
        }
        if msg.wParam.0 == VK_W.0 as usize {
            SendMessageW(hwnd, WM_CLOSE, None, None);
            return true;
        }
        if msg.wParam.0 == VK_N.0 as usize {
            let folder = window.view.borrow().folder().to_path_buf();
            log_open_result(open_window(folder));
            return true;
        }
    }
    window.on_list_key(hwnd, msg)
}

unsafe fn redraw_icons() {
    if icons::receive() {
        operation_windows::invalidate_icons();
        for hwnd in WINDOWS.with(|windows| windows.borrow().clone()) {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

unsafe fn refresh_filters() {
    for hwnd in WINDOWS.with(|windows| windows.borrow().clone()) {
        SendMessageW(hwnd, dict::WM_DICT_READY, None, None);
    }
}

fn show_hidden() -> bool {
    SHOW_HIDDEN.get()
}

unsafe fn toggle_hidden() {
    SHOW_HIDDEN.set(!show_hidden());
    for hwnd in WINDOWS.with(|windows| windows.borrow().clone()) {
        SendMessageW(hwnd, WM_HIDDEN_CHANGED, None, None);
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
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        window_proc_inner(hwnd, msg, wp, lp)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wp, lp))
}

unsafe fn window_proc_inner(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = &*(lp.0 as *const CREATESTRUCTW);
        let window = &*create.lpCreateParams.cast::<Rc<Window>>();
        // 窓が持つ参照はWM_NCDESTROYで解放する.
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(window.clone()) as isize);
    }
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window;
    if state.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    if msg == WM_NCDESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        WINDOWS.with(|windows| windows.borrow_mut().retain(|&window| window != hwnd));
        drop(Rc::from_raw(state));
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    // Win32 APIの呼び出し中に窓が閉じても, この処理の間は状態を使える.
    Rc::increment_strong_count(state);
    let window = Rc::from_raw(state);
    match msg {
        WM_CREATE => {
            let path = wide_os(window.view.borrow().folder().as_os_str());
            let instance = (*(lp.0 as *const CREATESTRUCTW)).hInstance;
            let Ok(edit) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                PCWSTR(path.as_ptr()),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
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
            let Ok(filter_edit) = CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("EDIT"), w!(""),
                WS_CHILD | WS_CLIPSIBLINGS | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0, 0, 0, 0, Some(hwnd), None, Some(instance), None,
            ) else {
                return LRESULT(-1);
            };
            let Ok(completions) = CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("STATIC"), w!(""),
                WS_CHILD | WS_CLIPSIBLINGS | WINDOW_STYLE(SS_OWNERDRAW.0),
                0, 0, 0, 0, Some(hwnd), None, Some(instance), None,
            ) else {
                return LRESULT(-1);
            };
            let Ok(scrollbar) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("SCROLLBAR"),
                w!(""),
                WS_CHILD | WS_CLIPSIBLINGS | WINDOW_STYLE(SBS_VERT as u32),
                0, 0, 0, 0,
                Some(hwnd),
                None,
                Some(instance),
                None,
            ) else {
                return LRESULT(-1);
            };
            window.edit.set(edit);
            window.filter_edit.set(filter_edit);
            window.completions.set(completions);
            window.scrollbar.set(scrollbar);
            window.update_font();
            window.update_edit_brush();
            dark::apply(hwnd);
            window.layout(hwnd);
            LRESULT(0)
        }
        WM_SIZE => {
            window.layout(hwnd);
            window.refresh_list(hwnd);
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
            window.refresh_list(hwnd);
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED => {
            theme::update_from_windows();
            window.update_edit_brush();
            dark::apply(hwnd);
            let _ = InvalidateRect(Some(hwnd), None, false);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_ACTIVATE if util::loword(wp.0) != WA_INACTIVE as u16 => {
            WINDOWS.with(|windows| {
                let mut windows = windows.borrow_mut();
                if let Some(index) = windows.iter().position(|&window| window == hwnd) {
                    windows.remove(index);
                    windows.push(hwnd);
                }
            });
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CTLCOLOREDIT if [window.edit.get(), window.filter_edit.get(), window.rename_handle()]
            .iter().any(|edit| lp.0 == edit.0 as isize) => {
            let brush = paint::edit_colors(HDC(wp.0 as *mut _), window.edit_brush.get());
            LRESULT(brush.0 as isize)
        }
        WM_CTLCOLORSTATIC if lp.0 == window.rename_handle().0 as isize && lp.0 != 0 => {
            let brush = paint::edit_colors(HDC(wp.0 as *mut _), window.edit_brush.get());
            LRESULT(brush.0 as isize)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint::paint(hwnd, window.font.get(), window.dpi.get(), &window.view.borrow());
            LRESULT(0)
        }
        WM_DRAWITEM if lp.0 != 0 => {
            let item = &*(lp.0 as *const DRAWITEMSTRUCT);
            if item.hwndItem != window.completions.get() {
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            window.draw_completions(item);
            LRESULT(1)
        }
        WM_COMMAND if lp.0 == window.edit.get().0 as isize => {
            match (wp.0 >> 16) as u32 {
                EN_CHANGE => window.address_changed(hwnd, false),
                EN_KILLFOCUS => window.address_changed(hwnd, true),
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND if lp.0 == window.filter_edit.get().0 as isize && (wp.0 >> 16) as u32 == EN_CHANGE => {
            if let Ok(text) = util::edit_text(window.filter_edit.get()).into_string() {
                window.set_filter(hwnd, text);
            }
            LRESULT(0)
        }
        WM_CHAR if wp.0 >= 0x20 && wp.0 != 0x7f => {
            if wp.0 != b' ' as usize {
                let edit = window.filter_edit.get();
                let _ = ShowWindow(edit, SW_SHOWNA);
                let _ = SetFocus(Some(edit));
                SendMessageW(edit, WM_CHAR, Some(wp), Some(lp));
            }
            LRESULT(0)
        }
        address::WM_ADDRESS_READY => {
            window.address_ready(hwnd, wp.0);
            LRESULT(0)
        }
        dict::WM_DICT_READY => {
            if !window.view.borrow().navigation.filter().is_empty() {
                window.update_rows(hwnd);
            }
            LRESULT(0)
        }
        WM_FOLDER_READ => {
            window.view.borrow_mut().schedule_read(hwnd, wp.0);
            LRESULT(0)
        }
        rename_ui::WM_RENAME_CLICK => {
            if wp.0 == window.rename_handle().0 as usize {
                window.commit_outside_rename(hwnd);
            }
            LRESULT(0)
        }
        watch_folder::WM_FOLDER_WATCH => {
            let page = window.list_layout(hwnd).page;
            if window.view.borrow_mut().watch_message(hwnd, wp.0, window.number, show_hidden(), page) {
                window.refresh_list(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == HIGHLIGHT_TIMER => {
            window.view.borrow_mut().highlight_tick(hwnd);
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == READ_TIMER => {
            let page = window.list_layout(hwnd).page;
            if window.view.borrow_mut().receive(hwnd, window.number, show_hidden(), page) {
                window.refresh_list(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == FILE_STATUS_TIMER => {
            if window.view.borrow_mut().expire_file_status() {
                let _ = KillTimer(Some(hwnd), FILE_STATUS_TIMER);
                window.refresh_list(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == LOADING_TIMER => {
            if window.view.borrow_mut().loading_timeout(hwnd) {
                window.refresh_list(hwnd);
            }
            LRESULT(0)
        }
        WM_HIDDEN_CHANGED => {
            window.view.borrow_mut().clear_revealed();
            window.update_rows(hwnd);
            LRESULT(0)
        }
        context_menu::WM_READY => {
            window.context_ready(hwnd);
            LRESULT(0)
        }
        context_menu::WM_INVOKE_FAILED => {
            if wp.0 == window.number as usize {
                window.show_file_status(hwnd, "Couldn't run Windows item".into());
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == context_menu::TIMER => {
            window.context_ready(hwnd);
            LRESULT(0)
        }
        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => {
            window.context_press(hwnd, lp);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            window.context_release(hwnd, lp);
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            window.cancel_context_menu(hwnd);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            window.cancel_context_menu(hwnd);
            window.on_list_click(hwnd, wp, lp, msg == WM_LBUTTONDBLCLK);
            LRESULT(0)
        }
        WM_MOUSEMOVE if wp.0 & 1 != 0 => {
            window.on_list_drag(hwnd, lp);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            window.finish_list_press(hwnd, true);
            LRESULT(0)
        }
        WM_CANCELMODE => {
            window.cancel_context_menu(hwnd);
            window.finish_list_press(hwnd, false);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CAPTURECHANGED => {
            window.drag_press.borrow_mut().take();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            window.on_wheel(hwnd, (wp.0 >> 16) as i16);
            LRESULT(0)
        }
        WM_VSCROLL if lp.0 == window.scrollbar.get().0 as isize => {
            window.on_scroll(hwnd, SCROLLBAR_COMMAND(util::loword(wp.0).into()));
            LRESULT(0)
        }
        WM_XBUTTONUP => {
            window.on_mouse_history(hwnd, (wp.0 >> 16) as u16 == XBUTTON2);
            LRESULT(1)
        }
        // APPCOMMAND_BROWSER_BACKWARD / APPCOMMAND_BROWSER_FORWARD
        WM_APPCOMMAND => match (lp.0 >> 16) & 0x0fff {
            command @ (1 | 2) => {
                window.on_mouse_history(hwnd, command == 2);
                LRESULT(1)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        },
        WM_DESTROY => {
            window.cancel_context_menu(hwnd);
            if window.drop_registered.replace(false) {
                let _ = windows::Win32::System::Ole::RevokeDragDrop(hwnd);
            }
            window.view.borrow_mut().cancel(hwnd);
            if !window.edit.get().is_invalid() {
                diag::log(&format!("window: close {}", window.number));
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

impl Window {
    unsafe fn show_file_status(&self, hwnd: HWND, text: String) {
        {
            let mut view = self.view.borrow_mut();
            view.address_error = None;
            view.file_status = Some((text, Instant::now() + FILE_STATUS_TIME));
        }
        SetTimer(Some(hwnd), FILE_STATUS_TIMER, FILE_STATUS_TIME.as_millis() as u32, None);
        self.refresh_list(hwnd);
    }

    unsafe fn update_path(&self, hwnd: HWND) {
        let title = self.view.borrow().title();
        self.last_click.take();
        let _ = SetWindowTextW(hwnd, PCWSTR(title.as_ptr()));
        self.restore_address(hwnd);
    }

    unsafe fn set_filter(&self, hwnd: HWND, text: String) {
        self.view.borrow_mut().address_error = None;
        if self.view.borrow().navigation.filter() == text {
            return;
        }
        self.view.borrow_mut().navigation.set_filter(text);
        self.last_click.take();
        self.sync_filter_edit(hwnd);
        self.update_rows(hwnd);
    }

    unsafe fn sync_filter_edit(&self, hwnd: HWND) {
        let query = self.view.borrow().navigation.filter().to_owned();
        let edit = self.filter_edit.get();
        if util::edit_text(edit) != query.as_str() {
            let text = wide_os(query.as_ref());
            let _ = SetWindowTextW(edit, PCWSTR(text.as_ptr()));
        }
        if query.is_empty() {
            if GetFocus() == edit {
                let _ = SetFocus(Some(hwnd));
            }
            let _ = ShowWindow(edit, SW_HIDE);
        }
    }

    unsafe fn layout(&self, hwnd: HWND) {
        let edit = self.edit.get();
        let mut client = RECT::default();
        if edit.is_invalid() || GetClientRect(hwnd, &mut client).is_err() {
            return;
        }
        for (field, rect) in [
            (edit, paint::edit_rect(client.right, self.dpi.get())),
            (self.filter_edit.get(), paint::filter_edit_rect(client.right, self.dpi.get())),
        ] {
            let _ = MoveWindow(field, rect.left, rect.top, rect.right - rect.left,
                rect.bottom - rect.top, true);
        }
        self.layout_completions(hwnd);
    }

    unsafe fn update_font(&self) {
        let new = paint::font(self.dpi.get());
        if new.is_invalid() {
            return;
        }
        let old = self.font.replace(new);
        SendMessageW(self.edit.get(), WM_SETFONT, Some(WPARAM(new.0 as usize)), None);
        SendMessageW(self.filter_edit.get(), WM_SETFONT, Some(WPARAM(new.0 as usize)), None);
        let rename = self.rename_handle();
        if !rename.is_invalid() {
            SendMessageW(rename, WM_SETFONT, Some(WPARAM(new.0 as usize)), None);
        }
        let _ = DeleteObject(old.into());
    }

    unsafe fn update_edit_brush(&self) {
        let new = CreateSolidBrush(util::rgb(theme::pal().field));
        let old = self.edit_brush.replace(new);
        let _ = DeleteObject(old.into());
    }
}
