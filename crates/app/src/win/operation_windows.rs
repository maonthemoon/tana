//! 同名の確認と, 操作中にフォーカスを取らずに出す知らせ.

use super::paint::{draw_text, fill, font};
use super::theme::pal;
use super::{dark, diag, icons, util};
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use tana_core::fileops::ConflictAnswer;
use tana_core::placement::scale;
use windows::core::{Error, PCWSTR, Result, w};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED, SetScrollInfo};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CONFLICT_CLASS: PCWSTR = w!("TanaConflict");
const TOAST_CLASS: PCWSTR = w!("TanaTransferToast");
const CONFLICT_STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
const BUTTON_ID: usize = 100;
const BUTTONS: [(&str, ConflictAnswer); 4] = [
    ("Replace all", ConflictAnswer::ReplaceAll),
    ("Keep both", ConflictAnswer::KeepBoth),
    ("Skip these", ConflictAnswer::SkipThese),
    ("Cancel", ConflictAnswer::Cancel),
];
const KEEP_BOTH: usize = 1;
const ROW_TOP: i32 = 47;
const ROW_HEIGHT: i32 = 25;
const MAX_VISIBLE_ROWS: usize = 7;

pub const TOAST_WIDTH: i32 = 360;
pub const TOAST_HEIGHT: i32 = 98;
pub const POCKET_NOTICE_WIDTH: i32 = 330;
pub const POCKET_NOTICE_HEIGHT: i32 = 56;

pub unsafe fn register(instance: HINSTANCE) -> Result<()> {
    let cursor = LoadCursorW(None, IDC_ARROW)?;
    let classes: [(PCWSTR, WNDPROC); 2] =
        [(CONFLICT_CLASS, Some(conflict_proc)), (TOAST_CLASS, Some(toast_proc))];
    for (class, proc) in classes {
        if RegisterClassW(&WNDCLASSW {
            hInstance: instance,
            hCursor: cursor,
            lpfnWndProc: proc,
            lpszClassName: class,
            ..Default::default()
        }) == 0
        {
            return Err(Error::from_thread());
        }
    }
    Ok(())
}

pub struct ConflictRow {
    pub name: OsString,
    pub dates: String,
}

struct ConflictWindow {
    owner: HWND,
    previous_focus: HWND,
    blocked: Cell<bool>,
    answer: Cell<Option<mpsc::Sender<ConflictAnswer>>>,
    dpi: u32,
    font: HFONT,
    body: String,
    hint: String,
    rows: Vec<ConflictRow>,
    page: usize,
    top: Cell<usize>,
    buttons: Cell<[HWND; BUTTONS.len()]>,
    scrollbar: Cell<HWND>,
    wheel_remainder: Cell<i32>,
}

impl Drop for ConflictWindow {
    fn drop(&mut self) {
        // 作成に失敗して窓が返らなかったときにもワーカーを解放する.
        self.reply(ConflictAnswer::Cancel);
        let _ = unsafe { DeleteObject(self.font.into()) };
    }
}

impl ConflictWindow {
    fn reply(&self, choice: ConflictAnswer) {
        if let Some(answer) = self.answer.take() {
            let _ = answer.send(choice);
        }
    }

    unsafe fn unblock_owner(&self) {
        if self.blocked.replace(false) {
            let _ = EnableWindow(self.owner, true);
        }
    }

    fn scroll_info(&self, mask: SCROLLINFO_MASK) -> SCROLLINFO {
        SCROLLINFO {
            cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
            fMask: mask,
            nMin: 0,
            nMax: self.rows.len().saturating_sub(1) as i32,
            nPage: self.page as u32,
            nPos: self.top.get() as i32,
            ..Default::default()
        }
    }

    unsafe fn scroll(&self, hwnd: HWND, top: usize) {
        let top = top.min(self.rows.len().saturating_sub(self.page));
        if top != self.top.replace(top) {
            SetScrollInfo(self.scrollbar.get(), SB_CTL, &self.scroll_info(SIF_POS), true);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

pub unsafe fn show_conflict(
    owner: HWND,
    id: super::fileops::JobId,
    title: String,
    body: String,
    hint: String,
    rows: Vec<ConflictRow>,
    answer: mpsc::Sender<ConflictAnswer>,
) -> Result<HWND> {
    let instance = HINSTANCE(GetModuleHandleW(None)?.0);
    let dpi = match GetDpiForWindow(owner) {
        0 => 96,
        dpi => dpi,
    };
    let s = |value| scale(value, dpi);
    let monitor = MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST);
    let mut monitor_info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    GetMonitorInfoW(monitor, &mut monitor_info).ok()?;
    let work = monitor_info.rcWork;
    let mut owner_rect = RECT::default();
    GetWindowRect(owner, &mut owner_rect)?;
    let mut frame = RECT::default();
    AdjustWindowRectExForDpi(&mut frame, CONFLICT_STYLE, false, WS_EX_DLGMODALFRAME, dpi)?;
    let frame_height = frame.bottom - frame.top;
    let frame_width = frame.right - frame.left;
    let fit = ((work.bottom - work.top - frame_height - s(144)) / s(ROW_HEIGHT)).max(1) as usize;
    let page = rows.len().min(MAX_VISIBLE_ROWS).min(fit).max(1);
    let client_width = s(470).min((work.right - work.left - frame_width).max(s(320)));
    let client_height = s(130) + s(ROW_HEIGHT) * page as i32;
    let width = client_width + frame_width;
    let height = client_height + frame_height;
    let x = (owner_rect.left + (owner_rect.right - owner_rect.left - width) / 2)
        .clamp(work.left, (work.right - width).max(work.left));
    let y = (owner_rect.top + (owner_rect.bottom - owner_rect.top - height) / 2)
        .clamp(work.top, (work.bottom - height).max(work.top));

    let previous_focus = GetFocus();
    let was_active = GetForegroundWindow() == owner;
    let state = Rc::new(ConflictWindow {
        owner,
        previous_focus,
        blocked: Cell::new(false),
        answer: Cell::new(Some(answer)),
        dpi,
        font: font(dpi),
        body,
        hint,
        rows,
        page,
        top: Cell::new(0),
        buttons: Cell::default(),
        scrollbar: Cell::default(),
        wheel_remainder: Cell::default(),
    });
    let title = util::wide_os(title.as_ref());
    let hwnd = CreateWindowExW(
        WS_EX_DLGMODALFRAME,
        CONFLICT_CLASS,
        PCWSTR(title.as_ptr()),
        CONFLICT_STYLE,
        x,
        y,
        width,
        height,
        Some(owner),
        None,
        Some(instance),
        Some(std::ptr::from_ref(&state).cast()),
    )?;
    state.blocked.set(IsWindowEnabled(owner).as_bool());
    let _ = EnableWindow(owner, false);
    dark::apply(hwnd);
    if was_active {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetActiveWindow(hwnd);
        let _ = SetFocus(Some(state.buttons.get()[KEEP_BOTH]));
    } else {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    diag::log(&format!("dialog: conflict {id} {}", state.rows.len()));
    Ok(hwnd)
}

unsafe fn add_conflict_controls(
    hwnd: HWND,
    instance: HINSTANCE,
    state: &ConflictWindow,
) -> Result<()> {
    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client)?;
    let s = |value| scale(value, state.dpi);
    let button_width = ((client.right - s(36 + 3 * 8)) / 4).min(s(94));
    let button_top = client.bottom - s(47);
    let left = client.right - s(18 + 3 * 8) - 4 * button_width;
    let mut buttons = [HWND::default(); BUTTONS.len()];
    for (i, (label, _)) in BUTTONS.iter().enumerate() {
        let label = util::wide_os(label.as_ref());
        buttons[i] = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BUTTON"),
            PCWSTR(label.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            left + i as i32 * (button_width + s(8)),
            button_top,
            button_width,
            s(30),
            Some(hwnd),
            Some(HMENU((BUTTON_ID + i) as *mut _)),
            Some(instance),
            None,
        )?;
    }
    state.buttons.set(buttons);
    if state.rows.len() > state.page {
        let scrollbar_width = GetSystemMetricsForDpi(SM_CXVSCROLL, state.dpi);
        let scrollbar = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("SCROLLBAR"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(SBS_VERT as u32),
            client.right - s(19) - scrollbar_width,
            s(ROW_TOP),
            scrollbar_width,
            s(ROW_HEIGHT) * state.page as i32,
            Some(hwnd),
            None,
            Some(instance),
            None,
        )?;
        SetScrollInfo(scrollbar, SB_CTL, &state.scroll_info(SIF_RANGE | SIF_PAGE | SIF_POS), true);
        state.scrollbar.set(scrollbar);
    }
    Ok(())
}

unsafe fn finish_conflict(hwnd: HWND, state: &ConflictWindow, choice: ConflictAnswer) {
    state.reply(choice);
    let restore = GetForegroundWindow() == hwnd;
    state.unblock_owner();
    let _ = DestroyWindow(hwnd);
    if restore && IsWindow(Some(state.owner)).as_bool() {
        let _ = SetActiveWindow(state.owner);
        let focus = state.previous_focus;
        if focus == state.owner || IsChild(state.owner, focus).as_bool() {
            let _ = SetFocus(Some(focus));
        } else {
            let _ = SetFocus(Some(state.owner));
        }
    }
}

pub unsafe fn handle_key(msg: &MSG) -> bool {
    if !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
        return false;
    }
    let hwnd = GetAncestor(msg.hwnd, GA_ROOT);
    let mut class = [0u16; 32];
    let class_len = GetClassNameW(hwnd, &mut class).max(0) as usize;
    if &class[..class_len] != CONFLICT_CLASS.as_wide() {
        return false;
    }
    let Some(state) = window_state::<ConflictWindow>(hwnd) else { return false };
    let key = VIRTUAL_KEY(msg.wParam.0 as u16);
    let buttons = state.buttons.get();
    let focus = GetFocus();
    let focused = buttons.iter().position(|button| *button == focus);
    match (msg.message, key) {
        (WM_KEYDOWN, VK_ESCAPE) => finish_conflict(hwnd, &state, ConflictAnswer::Cancel),
        (WM_KEYDOWN, VK_RETURN) => {
            if let Some(i) = focused {
                finish_conflict(hwnd, &state, BUTTONS[i].1);
            }
        }
        (WM_KEYDOWN, VK_TAB) => {
            let step = if GetKeyState(VK_SHIFT.0 as i32) < 0 { buttons.len() - 1 } else { 1 };
            let i = focused.map_or(KEEP_BOTH, |i| (i + step) % buttons.len());
            let _ = SetFocus(Some(buttons[i]));
        }
        (WM_SYSKEYDOWN, VK_R) => finish_conflict(hwnd, &state, ConflictAnswer::ReplaceAll),
        (WM_SYSKEYDOWN, VK_K) => finish_conflict(hwnd, &state, ConflictAnswer::KeepBoth),
        (WM_SYSKEYDOWN, VK_S) => finish_conflict(hwnd, &state, ConflictAnswer::SkipThese),
        (WM_KEYDOWN, VK_PRIOR) => state.scroll(hwnd, state.top.get().saturating_sub(state.page)),
        (WM_KEYDOWN, VK_NEXT) => state.scroll(hwnd, state.top.get() + state.page),
        _ => return false,
    }
    true
}

pub unsafe fn invalidate_icons() {
    unsafe extern "system" fn redraw(hwnd: HWND, _: LPARAM) -> windows::core::BOOL {
        let mut class = [0u16; 32];
        let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
        if &class[..len] == CONFLICT_CLASS.as_wide() {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        true.into()
    }
    let _ = EnumThreadWindows(
        windows::Win32::System::Threading::GetCurrentThreadId(),
        Some(redraw),
        LPARAM(0),
    );
}

unsafe extern "system" fn conflict_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        conflict_message(hwnd, msg, wp, lp)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wp, lp))
}

unsafe fn conflict_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(state) = message_state::<ConflictWindow>(hwnd, msg, lp) else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_CREATE => {
            let instance = (*(lp.0 as *const CREATESTRUCTW)).hInstance;
            if add_conflict_controls(hwnd, instance, &state).is_err() {
                return LRESULT(-1);
            }
        }
        WM_SETFOCUS => {
            let _ = SetFocus(Some(state.buttons.get()[KEEP_BOTH]));
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | super::theme::WM_APPLY_THEME => {
            super::theme::update_from_windows();
            dark::apply(hwnd);
            let _ = InvalidateRect(Some(hwnd), None, false);
            for button in state.buttons.get() {
                let _ = InvalidateRect(Some(button), None, false);
            }
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => paint_window(hwnd, state.font, |hdc, client| {
            draw_conflict(hdc, client, &state);
        }),
        WM_DRAWITEM if lp.0 != 0 => {
            let item = &*(lp.0 as *const DRAWITEMSTRUCT);
            let index = (item.CtlID as usize).wrapping_sub(BUTTON_ID);
            if let Some(&(label, _)) = BUTTONS.get(index) {
                let old = SelectObject(item.hDC, state.font.into());
                let _ = SetBkMode(item.hDC, TRANSPARENT);
                draw_button(
                    item.hDC,
                    item.rcItem,
                    label,
                    index == 0,
                    item.itemState.0 & ODS_SELECTED.0 != 0,
                    item.itemState.0 & ODS_FOCUS.0 != 0,
                    state.dpi,
                );
                SelectObject(item.hDC, old);
                return LRESULT(1);
            }
        }
        WM_COMMAND if lp.0 != 0 && (wp.0 >> 16) as u32 == BN_CLICKED => {
            let index = (util::loword(wp.0) as usize).wrapping_sub(BUTTON_ID);
            if let Some(&(_, choice)) = BUTTONS.get(index) {
                finish_conflict(hwnd, &state, choice);
            }
        }
        WM_MOUSEWHEEL => {
            let delta = (wp.0 >> 16) as i16 as i32;
            let offset = state.wheel_remainder.get() + delta;
            state.wheel_remainder.set(offset % WHEEL_DELTA as i32);
            let rows = offset / WHEEL_DELTA as i32 * 3;
            state.scroll(hwnd, state.top.get().saturating_add_signed(-(rows as isize)));
        }
        WM_VSCROLL if state.scrollbar.get().0 as isize == lp.0 => {
            let current = state.top.get();
            let top = match SCROLLBAR_COMMAND(util::loword(wp.0).into()) {
                SB_LINEUP => current.saturating_sub(1),
                SB_LINEDOWN => current + 1,
                SB_PAGEUP => current.saturating_sub(state.page),
                SB_PAGEDOWN => current + state.page,
                SB_TOP => 0,
                SB_BOTTOM => state.rows.len(),
                SB_THUMBTRACK | SB_THUMBPOSITION => {
                    let mut info = state.scroll_info(SIF_TRACKPOS);
                    let _ = GetScrollInfo(state.scrollbar.get(), SB_CTL, &mut info);
                    info.nTrackPos.max(0) as usize
                }
                _ => current,
            };
            state.scroll(hwnd, top);
        }
        WM_CLOSE => finish_conflict(hwnd, &state, ConflictAnswer::Cancel),
        WM_DESTROY => {
            state.reply(ConflictAnswer::Cancel);
            state.unblock_owner();
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

unsafe fn draw_conflict(hdc: HDC, client: RECT, state: &ConflictWindow) {
    let c = pal();
    let s = |value| scale(value, state.dpi);
    let inset = s(18);
    let right = client.right - inset;
    let list_top = s(ROW_TOP);
    let row_height = s(ROW_HEIGHT);
    let list_bottom = list_top + state.page as i32 * row_height;
    fill(hdc, &client, c.bg);
    draw_text(
        hdc, &state.body, c.text,
        rect(inset, s(12), right, s(37)), DT_END_ELLIPSIS,
    );
    fill(hdc, &rect(inset, list_top - 1, right, list_bottom + 1), c.border_faint);
    fill(hdc, &rect(inset + 1, list_top, right - 1, list_bottom), c.field);
    let row_right = if state.scrollbar.get().is_invalid() {
        right - s(9)
    } else {
        right - s(9) - GetSystemMetricsForDpi(SM_CXVSCROLL, state.dpi)
    };
    let dates_left = (row_right - s(184)).max(inset + s(90));
    for (index, row) in state.rows.iter().skip(state.top.get()).take(state.page).enumerate() {
        let top = list_top + index as i32 * row_height;
        let bottom = top + row_height;
        if index > 0 {
            fill(hdc, &rect(inset + 1, top, row_right, top + 1), c.border_faint);
        }
        icons::draw_file(hdc, &row.name, inset + s(9), top + (row_height - s(16)) / 2, s(16));
        draw_text(
            hdc, &row.name.to_string_lossy(), c.text,
            rect(inset + s(33), top, dates_left - s(8), bottom), DT_END_ELLIPSIS,
        );
        draw_text(
            hdc, &row.dates, c.text_tertiary,
            rect(dates_left, top, row_right, bottom), DT_RIGHT | DT_END_ELLIPSIS,
        );
    }
    draw_text(
        hdc, &state.hint, c.text_tertiary,
        rect(inset, list_bottom + s(7), right, list_bottom + s(30)), DT_END_ELLIPSIS,
    );
}

struct ToastText {
    title: String,
    line: String,
    fraction: f64,
    finished: bool,
}

struct Toast {
    cancel: Option<Arc<AtomicBool>>,
    text: RefCell<ToastText>,
    dpi: u32,
    font: HFONT,
    title_font: HFONT,
    pressed: Cell<bool>,
}

impl Drop for Toast {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.font.into());
            let _ = DeleteObject(self.title_font.into());
        }
    }
}

pub unsafe fn show_toast(cancel: Arc<AtomicBool>, bounds: RECT, dpi: u32) -> Result<HWND> {
    create_toast(Some(cancel), String::new(), String::new(), bounds, dpi)
}

pub unsafe fn show_pocket_notice(title: String, line: String, bounds: RECT, dpi: u32) -> Result<HWND> {
    create_toast(None, title, line, bounds, dpi)
}

unsafe fn create_toast(cancel: Option<Arc<AtomicBool>>, title: String, line: String, bounds: RECT, dpi: u32) -> Result<HWND> {
    let instance = HINSTANCE(GetModuleHandleW(None)?.0);
    let normal = font(dpi);
    let mut title_font = LOGFONTW::default();
    let _ = GetObjectW(
        normal.into(),
        std::mem::size_of::<LOGFONTW>() as i32,
        Some(std::ptr::from_mut(&mut title_font).cast()),
    );
    title_font.lfWeight = FW_BOLD.0 as i32;
    let state = Rc::new(Toast {
        cancel,
        text: RefCell::new(ToastText {
            title,
            line,
            fraction: 0.0,
            finished: false,
        }),
        dpi,
        font: normal,
        title_font: CreateFontIndirectW(&title_font),
        pressed: Cell::new(false),
    });
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        TOAST_CLASS,
        w!(""),
        WS_POPUP,
        bounds.left,
        bounds.top,
        bounds.right - bounds.left,
        bounds.bottom - bounds.top,
        None,
        None,
        Some(instance),
        Some(std::ptr::from_ref(&state).cast()),
    )?;
    if state.cancel.is_none() {
        let corner = scale(20, dpi);
        let region = CreateRoundRectRgn(0, 0, bounds.right - bounds.left, bounds.bottom - bounds.top, corner, corner);
        if !region.is_invalid() && SetWindowRgn(hwnd, Some(region), false) == 0 {
            let _ = DeleteObject(region.into());
        }
    }
    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    Ok(hwnd)
}

pub unsafe fn set_toast(hwnd: HWND, title: &str, line: &str, fraction: f64, finished: bool) {
    if let Some(state) = window_state::<Toast>(hwnd) {
        let mut text = state.text.borrow_mut();
        if text.title == title && text.line == line && text.fraction == fraction && text.finished == finished {
            return;
        }
        *text = ToastText { title: title.into(), line: line.into(), fraction, finished };
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn toast_button(width: i32, dpi: u32) -> RECT {
    let s = |value| scale(value, dpi);
    rect(width - s(81), s(36), width - s(14), s(62))
}

/// 描画と当たり判定に使うCancelの矩形を, 画面の座標に直す.
pub unsafe fn cancel_rect(hwnd: HWND) -> RECT {
    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let Some(state) = window_state::<Toast>(hwnd) else { return client };
    let rc = toast_button(client.right, state.dpi);
    let mut origin = POINT::default();
    let _ = ClientToScreen(hwnd, &mut origin);
    rect(rc.left + origin.x, rc.top + origin.y, rc.right + origin.x, rc.bottom + origin.y)
}

unsafe extern "system" fn toast_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        toast_message(hwnd, msg, wp, lp)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wp, lp))
}

unsafe fn toast_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(state) = message_state::<Toast>(hwnd, msg, lp) else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETTINGCHANGE | WM_THEMECHANGED | super::theme::WM_APPLY_THEME => {
            super::theme::update_from_windows();
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => paint_window(hwnd, state.font, |hdc, client| {
            draw_toast(hdc, client, &state);
        }),
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let Some(cancel) = &state.cancel else { return LRESULT(0) };
            let mut client = RECT::default();
            let _ = GetClientRect(hwnd, &mut client);
            let point = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
            let inside = PtInRect(&toast_button(client.right, state.dpi), point).as_bool();
            let available = !state.text.borrow().finished && !cancel.load(Ordering::Relaxed);
            if msg == WM_LBUTTONDOWN && inside && available {
                state.pressed.set(true);
                let _ = SetCapture(hwnd);
            } else if msg == WM_LBUTTONUP && state.pressed.replace(false) {
                let _ = ReleaseCapture();
                if inside && available {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        WM_CAPTURECHANGED => {
            state.pressed.set(false);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

unsafe fn draw_toast(hdc: HDC, client: RECT, state: &Toast) {
    let c = pal();
    let s = |value| scale(value, state.dpi);
    let text = state.text.borrow();
    let padding = s(14);
    let right = client.right - padding;
    if state.cancel.is_none() {
        let (bg, border, line) = if super::theme::is_dark() {
            (c.bg, c.border, c.text_secondary)
        } else {
            (0xFFFFFF, 0xCFCABF, 0x3D3D3A)
        };
        super::paint::rounded(hdc, client, s(20), bg, border);
        super::paint::rounded(hdc, rect(padding, s(12), padding + s(16), s(28)), s(8), c.accent, c.accent);
        let left = padding + s(26);
        let old_font = SelectObject(hdc, state.title_font.into());
        draw_text(hdc, &text.title, c.text, rect(left, s(8), right, s(29)), DT_END_ELLIPSIS);
        SelectObject(hdc, old_font);
        draw_text(hdc, &text.line, line, rect(left, s(29), right, s(49)), DT_END_ELLIPSIS);
        return;
    }
    fill(hdc, &client, c.border);
    fill(hdc, &rect(1, 1, client.right - 1, client.bottom - 1), c.bg);
    let old_font = SelectObject(hdc, state.title_font.into());
    draw_text(
        hdc, &text.title, c.text,
        rect(padding, s(10), right, s(33)), DT_END_ELLIPSIS,
    );
    SelectObject(hdc, old_font);
    let button = toast_button(client.right, state.dpi);
    let bar_right = if text.finished { right } else { button.left - s(10) };
    let bar = rect(padding, s(46), bar_right, s(52));
    fill(hdc, &bar, c.bg_subtle);
    let filled = padding + ((bar_right - padding) as f64 * text.fraction) as i32;
    if filled > padding {
        let color = if text.finished { 0x3F8A52 } else { c.accent };
        fill(hdc, &RECT { right: filled, ..bar }, color);
    }
    if !text.finished {
        draw_button(hdc, button, "Cancel", false, state.pressed.get(), false, state.dpi);
    }
    draw_text(
        hdc, &text.line, c.text_secondary,
        rect(padding, s(62), right, s(88)), DT_END_ELLIPSIS,
    );
}

unsafe fn draw_button(
    hdc: HDC,
    bounds: RECT,
    label: &str,
    primary: bool,
    pressed: bool,
    focused: bool,
    dpi: u32,
) {
    let c = pal();
    let bg = match (pressed, primary) {
        (true, _) => c.selected,
        (false, true) => c.accent,
        (false, false) => c.field,
    };
    let text = if primary && !pressed { 0x141413 } else { c.text };
    draw_colored_button(hdc, bounds, label, bg, text, None, focused, dpi);
}

/// 色を指定してボタンを描く. `edge`を渡さなければ, 枠はフォーカスのときアクセントの色, ほかは境界の色.
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn draw_colored_button(
    hdc: HDC,
    bounds: RECT,
    label: &str,
    bg: u32,
    text: u32,
    edge: Option<u32>,
    focused: bool,
    dpi: u32,
) {
    let c = pal();
    let border = match edge {
        Some(edge) if !focused => edge,
        _ if focused => c.accent,
        _ => c.border,
    };
    fill(hdc, &bounds, c.bg);
    let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
    let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
    SetDCPenColor(hdc, util::rgb(border));
    SetDCBrushColor(hdc, util::rgb(bg));
    let corner = scale(8, dpi);
    let _ = RoundRect(hdc, bounds.left, bounds.top, bounds.right, bounds.bottom, corner, corner);
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
    draw_text(hdc, label, text, bounds, DT_CENTER);
    if focused {
        let gap = scale(3, dpi);
        let focus = rect(bounds.left + gap, bounds.top + gap, bounds.right - gap, bounds.bottom - gap);
        let _ = DrawFocusRect(hdc, &focus);
    }
}

pub(super) unsafe fn paint_window(hwnd: HWND, font: HFONT, draw: impl FnOnce(HDC, RECT)) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut client = RECT::default();
    if GetClientRect(hwnd, &mut client).is_ok() {
        let previous = SelectObject(hdc, font.into());
        let _ = SetBkMode(hdc, TRANSPARENT);
        draw(hdc, client);
        SelectObject(hdc, previous);
    }
    let _ = EndPaint(hwnd, &ps);
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT { left, top, right, bottom }
}

pub(super) unsafe fn window_state<T>(hwnd: HWND) -> Option<Rc<T>> {
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const T;
    if state.is_null() {
        return None;
    }
    Rc::increment_strong_count(state);
    Some(Rc::from_raw(state))
}

pub(super) unsafe fn message_state<T>(hwnd: HWND, msg: u32, lp: LPARAM) -> Option<Rc<T>> {
    if msg == WM_NCCREATE {
        let create = &*(lp.0 as *const CREATESTRUCTW);
        let state = &*create.lpCreateParams.cast::<Rc<T>>();
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(state.clone()) as isize);
    }
    if msg == WM_NCDESTROY {
        let state = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *const T;
        if !state.is_null() {
            drop(Rc::from_raw(state));
        }
        return None;
    }
    window_state(hwnd)
}
