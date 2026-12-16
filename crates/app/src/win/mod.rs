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
mod fav_dialog;
mod favorites;
mod favorites_ui;
mod file_ui;
mod fileops;
mod folder_view;
mod handover;
mod icons;
mod ime_inline;
mod list_input;
mod netprobe;
mod open_file;
mod operation_windows;
mod paint;
mod panes;
mod pocket;
mod preview;
mod read_folder;
mod rename_ui;
mod settings;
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
use panes::{pane_from_control, pane_handles};
use read_folder::WM_FOLDER_READ;
use tana_core::launch::{command_from_args, starts_with_favorites, target_from_args_with, Command, LaunchTarget};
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
    GetFocus, GetKeyState, SetFocus, VK_CONTROL, VK_D, VK_ESCAPE, VK_L, VK_MENU, VK_N, VK_SHIFT, VK_W,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, SHGetKnownFolderPath, FOLDERID_Downloads,
    KF_FLAG_DONT_VERIFY,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use util::wide_os;

const FILE_STATUS_TIMER: usize = 4;
/// `TrackMouseEvent`の`TME_LEAVE`で届く. windowsクレートのこの機能の組み合わせには定数がない.
const WM_MOUSELEAVE: u32 = 0x02A3;
const FILE_STATUS_TIME: Duration = Duration::from_secs(3);
const WINDOW_CLASS: PCWSTR = w!("TanaWindow");

thread_local! {
    // 前面にした順. 最後に使った窓を閉じたら, その前の窓が末尾に残る.
    static WINDOWS: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    static NEXT_PANE: Cell<usize> = const { Cell::new(1) };
    static NEXT_NUMBER: Cell<u32> = const { Cell::new(1) };
    static SHOW_HIDDEN: Cell<bool> = const { Cell::new(false) };
}

struct Window {
    number: u32,
    // 左右の窓は別々のHWNDを持つ. タイマーのIDはHWNDごとに独立する.
    // pane_idは右の窓を閉じて開き直しても使い回さない. visitは表示先を変えるたびに進める.
    pane_id: usize,
    visit: Cell<usize>,
    parent: HWND,
    split: Cell<Option<panes::Split>>,
    active_right: Cell<bool>,
    pocket: Cell<bool>,
    pocket_view: RefCell<pocket::View>,
    preview: Cell<HWND>,
    chooser: RefCell<Option<panes::Chooser>>,
    show_hidden: Cell<bool>,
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
    /// パスの欄の下のFavoritesの一覧(子の窓).
    dropdown: Cell<HWND>,
    favorites: RefCell<favorites_ui::FavoritesView>,
    font: Cell<HFONT>,
    edit_brush: Cell<HBRUSH>,
}

/// 窓を開くときの行き先と, 左にFavoritesの欄を出して始めるか(F72).
pub struct Opening {
    pub target: LaunchTarget,
    pub favorites: bool,
}

pub enum LaunchRequest {
    Open(Opening),
    Pocket(Vec<PathBuf>),
    Settings,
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
    let request = launch_request(&launch)?;
    SHOW_HIDDEN.set(false);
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

    dark::prepare_menu();
    theme::set(tana_core::config::Theme::Auto);
    operation_windows::register(instance)?;
    favorites_ui::register(instance)?;
    fav_dialog::register(instance)?;
    settings::register(instance)?;
    let _preview_logging = preview::register(instance)?;
    let (requests, incoming) = std::sync::mpsc::channel();
    let tray = tray::Tray::new(instance, incoming)?;
    file_ui::initialize(tray.hwnd).map_err(Error::from)?;
    pocket::start(tray.hwnd).map_err(Error::from)?;
    icons::initialize(tray.hwnd);
    favorites::start(tray.hwnd);
    handover::serve(primary, tray.hwnd, requests)?;
    ui_watch::start();
    let startup_error = Rc::new(Cell::new(None));
    match request {
        LaunchRequest::Open(_) => {
            let startup_error = startup_error.clone();
            favorites::after_reload(move || {
                if let Err(error) = handle_launch(request) {
                    startup_error.set(Some(error));
                    PostQuitMessage(1);
                }
            });
        }
        _ => handle_launch(request)?,
    }
    dict::start(tray.hwnd);
    let result = message_loop();
    let windows = WINDOWS.with(|windows| windows.borrow().clone());
    for hwnd in windows {
        let _ = DestroyWindow(hwnd);
    }
    settings::close();
    startup_error.take().map_or(result, Err)
}

fn launch_target(launch: &handover::Launch) -> Result<Opening> {
    let favorites = starts_with_favorites(&launch.args);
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
        Ok(Opening { target, favorites })
    } else {
        Ok(Opening { target: LaunchTarget { folder: start_folder()?, select: None }, favorites })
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

fn launch_request(launch: &handover::Launch) -> Result<LaunchRequest> {
    match command_from_args(&launch.args, &launch.cwd) {
        Command::Pocket(paths) => Ok(LaunchRequest::Pocket(paths)),
        Command::Settings => Ok(LaunchRequest::Settings),
        _ => launch_target(launch).map(LaunchRequest::Open),
    }
}

fn forwarded_target(launch: handover::Launch) -> Result<LaunchRequest> {
    let args: Vec<_> = launch.args.iter().map(|arg| arg.to_string_lossy()).collect();
    diag::log(&format!("handover: {}", args.join(" ")));
    launch_request(&launch)
}

fn handle_launch(request: LaunchRequest) -> Result<()> {
    match request {
        LaunchRequest::Open(opening) => open_target(opening),
        LaunchRequest::Settings => {
            settings::open();
            Ok(())
        }
        LaunchRequest::Pocket(paths) => {
            pocket::import(paths);
            Ok(())
        }
    }
}

/// 窓がないときにトレイから開くときと, トレイの`New window`. Downloadsを左の欄を出して開く(F72).
fn open_default_window() {
    log_open_result(start_folder().and_then(|folder| {
        open_target(Opening { target: LaunchTarget { folder, select: None }, favorites: true })
    }));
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

/// `Ctrl+N`など. 左の欄は出さない.
fn open_window(folder: PathBuf) -> Result<()> {
    open_target(Opening { target: LaunchTarget { folder, select: None }, favorites: false })
}

fn open_target(opening: Opening) -> Result<()> {
    unsafe { create_window(opening) }
}

/// 棚の窓の状態. `hwnd`が棚の窓でなければ`None`.
unsafe fn window_of(hwnd: HWND) -> Option<Rc<Window>> {
    if hwnd.is_invalid() {
        return None;
    }
    let root = GetAncestor(hwnd, GA_ROOT);
    if !WINDOWS.with(|windows| windows.borrow().contains(&root)) {
        return None;
    }
    if hwnd != root {
        let root = window_of(root)?;
        if root.right_handle() != hwnd {
            return None;
        }
    }
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window;
    if state.is_null() {
        return None;
    }
    Rc::increment_strong_count(state);
    Some(Rc::from_raw(state))
}

unsafe fn create_window(opening: Opening) -> Result<()> {
    let Opening { target, favorites: column } = opening;
    let instance = HINSTANCE(GetModuleHandleW(None)?.0);
    let view = FolderView::new(&target.folder, target.select);
    let title = view.title();
    let (rect, dpi) = startup_placement()?;
    let window = Rc::new(Window::new(view, NEXT_NUMBER.get(), dpi, column, HWND::default()));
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
    window.view.borrow_mut().start(hwnd, window.pane_id);
    window.start_favorites();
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
            || operation_windows::handle_key(&msg) || fav_dialog::handle_key(&msg)
            || settings::handle_key(&msg)
            || handle_window_shortcut(&msg)
        {
            continue;
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

/// 入力欄の日本語入力をオンかオフにする.
unsafe fn set_ime_open(edit: HWND, open: bool) {
    use windows::Win32::UI::Input::Ime::{ImmGetContext, ImmReleaseContext, ImmSetOpenStatus};
    let context = ImmGetContext(edit);
    if !context.is_invalid() {
        let _ = ImmSetOpenStatus(context, open);
        let _ = ImmReleaseContext(edit, context);
    }
}

unsafe fn handle_window_shortcut(msg: &MSG) -> bool {
    if !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
        return false;
    }
    let Some((hwnd, window)) = pane_from_control(msg.hwnd) else { return false };
    if msg.wParam.0 == VK_ESCAPE.0 as usize && window.cancel_context_menu(hwnd) {
        return true;
    }
    if window.rename_handle() == msg.hwnd {
        return window.rename_key(hwnd, msg);
    }
    if preview::list_key(hwnd, &window, msg) || window.pane_shortcut(hwnd, msg) {
        return true;
    }
    // 編集欄にフォーカスがあっても窓のショートカットは使える.
    if msg.message == WM_KEYDOWN
        && GetKeyState(VK_CONTROL.0 as i32) < 0
        && GetKeyState(VK_SHIFT.0 as i32) >= 0
    {
        if msg.wParam.0 == VK_L.0 as usize && GetKeyState(VK_MENU.0 as i32) >= 0 {
            if !window.pocket.get() {
                window.focus_address();
                if window.has_folder() {
                    window.show_dropdown(hwnd);
                }
            }
            return true;
        }
        if msg.wParam.0 == VK_D.0 as usize && GetKeyState(VK_MENU.0 as i32) >= 0 {
            // 押したままにしても繰り返し足さない.
            if msg.lParam.0 & (1 << 30) == 0 {
                if window.has_visible_folder() {
                    window.add_favorite(hwnd);
                }
            }
            return true;
        }
        if msg.wParam.0 == VK_W.0 as usize {
            SendMessageW(window.root(hwnd), WM_CLOSE, None, None);
            return true;
        }
        if msg.wParam.0 == VK_N.0 as usize {
            if let Some(left) = window_of(window.root(hwnd)) {
                let folder = left.view.borrow().folder().to_path_buf();
                log_open_result(open_window(folder));
            }
            return true;
        }
    }
    if window.pocket.get() {
        return window.pocket_key(hwnd, msg);
    }
    window.dropdown_key(hwnd, msg)
        || (window.has_visible_folder() || msg.hwnd == window.edit.get()) && window.on_list_key(hwnd, msg)
}

/// パスの欄と絞り込みの欄のサブクラス. 変換中の文字を欄の中に描き(F106), パスの欄を押したらFavoritesを出す(F38).
unsafe extern "system" fn field_proc(
    hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, _data: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        ime_inline::clear(hwnd);
        let _ = RemoveWindowSubclass(hwnd, Some(field_proc), id);
        return DefSubclassProc(hwnd, msg, wp, lp);
    }
    if let Some(result) = ime_inline::subclass_message(hwnd, msg, wp, lp) {
        return result;
    }
    let result = DefSubclassProc(hwnd, msg, wp, lp);
    if matches!(msg, WM_LBUTTONDOWN | WM_PAINT) {
        let parent = GetParent(hwnd).unwrap_or_default();
        if let Some(window) = window_of(parent).filter(|pane| pane.edit.get() == hwnd) {
            if msg == WM_LBUTTONDOWN && window.has_folder() && !window.dropdown_open() {
                window.show_dropdown(parent);
            }
            if msg == WM_PAINT && !window.has_folder() && GetFocus() != hwnd {
                window.draw_address_cue(hwnd);
            }
        }
    }
    result
}

unsafe fn redraw_icons() {
    let loaded = icons::receive();
    if loaded.is_empty() {
        return;
    }
    operation_windows::invalidate_icons();
    settings::repaint();
    let folder_icon = loaded.contains(&icons::Kind::Folder);
    for hwnd in pane_handles() {
        let Some(window) = window_of(hwnd) else { continue };
        if folder_icon && window.pane_left() > 0 && !favorites::current().is_empty() {
            window.invalidate_column(hwnd);
        }
        if window.pocket.get() || window.has_folder() {
            let layout = window.list_layout(hwnd);
            let changed = if window.pocket.get() {
                window.pocket_icons_changed(layout.page, &loaded)
            } else {
                let view = window.view.borrow();
                view.rows.iter().skip(view.scroll.top()).take(layout.page + 1)
                    .any(|row| loaded.contains(&icons::Kind::entry(row.entry())))
            };
            if changed {
                let _ = InvalidateRect(Some(hwnd), Some(&layout.rows_rect()), false);
            }
        } else if folder_icon && !favorites::current().is_empty() {
            let _ = InvalidateRect(Some(hwnd), Some(&window.chooser_bounds(hwnd)), false);
        }
        preview::redraw_icons(window.preview.get(), &loaded);
    }
}

fn config_changed(previous: &tana_core::config::Config, current: &tana_core::config::Config, applied: bool) {
    if previous.theme != current.theme {
        theme::set(current.theme);
    }
    unsafe { settings::config_changed(previous, current, applied) };
    if previous.box_folder != current.box_folder || previous.box_data_folder != current.box_data_folder {
        for hwnd in unsafe { pane_handles() } {
            if let Some(window) = unsafe { window_of(hwnd) }.filter(|window| window.has_visible_folder()) {
                window.view.borrow_mut().reread(hwnd, window.pane_id, false);
            }
        }
    }
}

unsafe fn refresh_filters() {
    for hwnd in pane_handles() {
        SendMessageW(hwnd, dict::WM_DICT_READY, None, None);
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
            // 一覧では日本語入力を使わない. 打った文字はローマ字のまま絞り込みの欄へ入る(F115).
            // 使うと, 変換中の文字が画面の左上の小窓に出て, 絞り込みの欄が出なかった.
            let _ = windows::Win32::UI::Input::Ime::ImmAssociateContextEx(hwnd, windows::Win32::UI::Input::Ime::HIMC::default(), 0);
            let path = wide_os(window.view.borrow().folder().as_os_str());
            let instance = (*(lp.0 as *const CREATESTRUCTW)).hInstance;
            let Ok(edit) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                PCWSTR(path.as_ptr()),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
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
            let Ok(dropdown) = favorites_ui::create_dropdown(hwnd, instance) else {
                return LRESULT(-1);
            };
            for field in [edit, filter_edit] {
                if !SetWindowSubclass(field, Some(field_proc), 0, 0).as_bool() {
                    diag::log("error: subclassing an edit field");
                }
            }
            window.edit.set(edit);
            window.filter_edit.set(filter_edit);
            window.completions.set(completions);
            window.dropdown.set(dropdown);
            window.scrollbar.set(scrollbar);
            window.update_font();
            window.update_edit_brush();
            if window.parent.is_invalid() {
                dark::apply(hwnd);
            }
            window.layout(hwnd);
            LRESULT(0)
        }
        WM_SIZE => {
            if wp.0 != SIZE_MINIMIZED as usize {
                window.note_split_size(hwnd);
            }
            window.layout(hwnd);
            window.refresh_list(hwnd);
            preview::reposition(window.preview.get(), hwnd);
            LRESULT(0)
        }
        WM_MOVE if window.parent.is_invalid() => {
            preview::reposition(window.preview.get(), hwnd);
            LRESULT(0)
        }
        WM_DPICHANGED if window.parent.is_invalid() => {
            window.dpi.set(util::loword(wp.0).into());
            window.update_font();
            let bounds = &*(lp.0 as *const RECT);
            window.begin_split_adjustment();
            let _ = SetWindowPos(
                hwnd,
                None,
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            window.end_split_adjustment(hwnd);
            window.layout(hwnd);
            window.refresh_list(hwnd);
            preview::reposition(window.preview.get(), hwnd);
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | theme::WM_APPLY_THEME => {
            theme::update_from_windows();
            window.update_edit_brush();
            if window.parent.is_invalid() {
                dark::apply(hwnd);
                if let Some(right) = window_of(window.right_handle()) {
                    right.update_edit_brush();
                    let _ = InvalidateRect(Some(window.right_handle()), None, false);
                }
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_ACTIVATE if window.parent.is_invalid() && util::loword(wp.0) != WA_INACTIVE as u16 => {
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
            paint::paint(hwnd, &window);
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
                EN_CHANGE => {
                    let typed = !window.writing_address.get();
                    window.address_changed(hwnd, false);
                    if typed {
                        window.dropdown_query_changed(hwnd);
                    }
                }
                EN_SETFOCUS => {
                    window.activate_pane(hwnd);
                    if !window.has_folder() {
                        let _ = InvalidateRect(Some(window.edit.get()), None, false);
                    }
                }
                EN_KILLFOCUS => {
                    window.address_changed(hwnd, true);
                    window.address_lost_focus();
                    if !window.has_folder() {
                        let _ = InvalidateRect(Some(window.edit.get()), None, false);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        favorites::WM_FAVORITES_CHANGED => {
            window.favorites_changed(hwnd);
            LRESULT(0)
        }
        WM_COMMAND if lp.0 == window.filter_edit.get().0 as isize && lp.0 != 0 => {
            match (wp.0 >> 16) as u32 {
                EN_SETFOCUS => window.activate_pane(hwnd),
                EN_CHANGE => {
                    if let Ok(text) = util::edit_text(window.filter_edit.get()).into_string() {
                        window.set_filter(hwnd, text);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CHAR if window.has_visible_folder() && wp.0 >= 0x20 && wp.0 != 0x7f => {
            if wp.0 != b' ' as usize {
                let edit = window.filter_edit.get();
                let _ = ShowWindow(edit, SW_SHOWNA);
                let _ = SetFocus(Some(edit));
                // 一覧で打ち始めた絞り込みは, 日本語入力をオフにして始める(F115). 漢字で打つときは欄の中でオンにする.
                set_ime_open(edit, false);
                SendMessageW(edit, WM_CHAR, Some(wp), Some(lp));
            }
            LRESULT(0)
        }
        address::WM_ADDRESS_READY if lp.0 as usize == window.pane_id => {
            window.address_ready(hwnd, wp.0);
            LRESULT(0)
        }
        dict::WM_DICT_READY => {
            if !window.view.borrow().navigation.filter().is_empty() {
                window.update_rows(hwnd);
            }
            LRESULT(0)
        }
        WM_FOLDER_READ if lp.0 as usize == window.pane_id => {
            window.view.borrow_mut().schedule_read(hwnd, wp.0);
            LRESULT(0)
        }
        rename_ui::WM_RENAME_CLICK => {
            if wp.0 == window.rename_handle().0 as usize {
                window.commit_outside_rename(hwnd);
            }
            LRESULT(0)
        }
        watch_folder::WM_FOLDER_WATCH if lp.0 as usize == window.pane_id => {
            let page = window.folder_layout(hwnd).page;
            if window.view.borrow_mut().watch_message(hwnd, wp.0, window.pane_id, window.number, window.show_hidden.get(), page)
                && window.has_visible_folder()
            {
                window.refresh_list(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == HIGHLIGHT_TIMER => {
            // ポケットを開いている間も, 裏で監視しているフォルダーの強調表示は期限どおり消す.
            if window.view.borrow_mut().highlight_tick(hwnd) && window.has_visible_folder() {
                let rows = window.folder_layout(hwnd).rows_rect();
                let _ = InvalidateRect(Some(hwnd), Some(&rows), false);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == READ_TIMER => {
            let page = window.folder_layout(hwnd).page;
            if window.view.borrow_mut().receive(hwnd, window.pane_id, window.number, window.show_hidden.get(), page)
                && window.has_visible_folder()
            {
                window.refresh_list(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == FILE_STATUS_TIMER => {
            if window.view.borrow_mut().expire_file_status() {
                let _ = KillTimer(Some(hwnd), FILE_STATUS_TIMER);
                window.refresh_file_status(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == LOADING_TIMER => {
            if window.view.borrow_mut().loading_timeout(hwnd) && window.has_visible_folder() {
                window.refresh_list(hwnd);
            }
            LRESULT(0)
        }
        context_menu::WM_READY if lp.0 as usize == window.pane_id => {
            window.context_ready(hwnd);
            LRESULT(0)
        }
        context_menu::WM_INVOKE_FAILED => {
            if wp.0 == window.pane_id && lp.0 as usize == window.visit.get() {
                window.show_file_status(hwnd, "Couldn't run Windows item".into());
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == context_menu::TIMER => {
            window.context_ready(hwnd);
            LRESULT(0)
        }
        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK if window.has_visible_folder() => {
            window.context_press(hwnd, lp);
            LRESULT(0)
        }
        WM_RBUTTONUP if window.has_visible_folder() => {
            window.context_release(hwnd, lp);
            LRESULT(0)
        }
        WM_SETFOCUS => {
            window.activate_pane(hwnd);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_KILLFOCUS => {
            window.cancel_context_menu(hwnd);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            window.cancel_context_menu(hwnd);
            let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
            if window.pocket.get() {
                window.pocket_click(hwnd, wp, x, y);
            } else if !window.split_click(hwnd, x, y) && !window.favorites_click(hwnd, x, y)
                && window.has_visible_folder() {
                window.on_list_click(hwnd, wp, lp, msg == WM_LBUTTONDBLCLK);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE if wp.0 & 1 != 0 => {
            window.on_list_drag(hwnd, lp);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            window.column_hover(hwnd, lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            window.column_leave(hwnd);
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
            window.wheel_at(hwnd, lp, (wp.0 >> 16) as i16);
            LRESULT(0)
        }
        WM_VSCROLL if lp.0 == window.scrollbar.get().0 as isize && lp.0 != 0 => {
            if GetFocus() == window.scrollbar.get() {
                let _ = SetFocus(Some(hwnd));
            }
            window.on_scroll(hwnd, SCROLLBAR_COMMAND(util::loword(wp.0).into()));
            LRESULT(0)
        }
        WM_XBUTTONUP => {
            if window.has_visible_folder() {
                window.on_mouse_history(hwnd, (wp.0 >> 16) as u16 == XBUTTON2);
            }
            LRESULT(1)
        }
        // APPCOMMAND_BROWSER_BACKWARD / APPCOMMAND_BROWSER_FORWARD
        WM_APPCOMMAND => match (lp.0 >> 16) & 0x0fff {
            command @ (1 | 2) => {
                if let Some(right) = window_of(window.right_handle()).filter(|_| window.active_right.get()) {
                    if right.has_visible_folder() {
                        right.on_mouse_history(window.right_handle(), command == 2);
                    }
                } else if window.has_visible_folder() {
                    window.on_mouse_history(hwnd, command == 2);
                }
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
            if window.parent.is_invalid() && !window.edit.get().is_invalid() {
                diag::log(&format!("window: close {}", window.number));
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

impl Window {
    fn new(view: FolderView, number: u32, dpi: u32, column: bool, parent: HWND) -> Self {
        let pane_id = NEXT_PANE.get();
        NEXT_PANE.set(pane_id + 1);
        Self {
            number,
            pane_id,
            visit: Cell::new(0),
            parent,
            split: Cell::default(),
            active_right: Cell::default(),
            pocket: Cell::default(),
            pocket_view: RefCell::default(),
            preview: Cell::default(),
            chooser: RefCell::default(),
            show_hidden: Cell::new(SHOW_HIDDEN.get()),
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
            dropdown: Cell::default(),
            favorites: RefCell::new(favorites_ui::FavoritesView::with_column(column)),
            font: Cell::default(),
            edit_brush: Cell::default(),
        }
    }

    unsafe fn show_file_status(&self, hwnd: HWND, text: String) {
        if self.e2e {
            diag::log(&format!("status: {} {text}", self.number));
        }
        {
            let mut view = self.view.borrow_mut();
            view.address_error = None;
            view.file_status = Some((text, Instant::now() + FILE_STATUS_TIME));
        }
        SetTimer(Some(hwnd), FILE_STATUS_TIMER, FILE_STATUS_TIME.as_millis() as u32, None);
        self.refresh_file_status(hwnd);
    }

    unsafe fn refresh_file_status(&self, hwnd: HWND) {
        if self.e2e && self.has_visible_folder() {
            self.view.borrow_mut().log_status(self.number);
        }
        if self.right_is_active() == self.is_right() {
            let root = self.root(hwnd);
            let mut area = RECT::default();
            if GetClientRect(root, &mut area).is_ok() {
                area.top = (area.bottom - tana_core::placement::scale(28, self.dpi.get())).max(0);
                let _ = InvalidateRect(Some(root), Some(&area), false);
            }
        }
    }

    unsafe fn update_path(&self, hwnd: HWND) {
        self.last_click.take();
        self.update_title(hwnd);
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
        if edit.is_invalid() {
            return;
        }
        self.layout_split(hwnd);
        let client = self.pane_client(hwnd);
        if self.pocket.get() {
            return;
        }
        let left = self.pane_left();
        for (field, rect) in [
            (edit, paint::edit_rect(left, client.right, self.dpi.get(), !self.is_right())),
            (self.filter_edit.get(), paint::filter_edit_rect(left, client.right, self.dpi.get())),
        ] {
            let _ = MoveWindow(field, rect.left, rect.top, rect.right - rect.left,
                rect.bottom - rect.top, true);
        }
        self.layout_completions(hwnd);
        if self.dropdown_open() {
            self.update_dropdown(hwnd);
        }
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
