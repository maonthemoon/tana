//! 見本ファイルの右クリックから, 設定に足すWindowsの項目を選ぶ(F101).

use super::super::{context_menu, dark, favorites, operation_windows, paint, theme, util};
use operation_windows::{draw_colored_button, message_state, paint_window, window_state};
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc};
use std::time::{Duration, Instant};
use tana_core::context_menu::windows_item_priority;
use tana_core::i18n::tr;
use tana_core::placement::scale;
use windows::core::{w, Error, PCWSTR, Result};
use windows::Win32::Foundation::{ERROR_CANCELLED, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_SETCUEBANNER, MEASUREITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED,
};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{
    DefSubclassProc, FileOpenDialog, IFileOpenDialog, SetWindowSubclass, FOS_FORCEFILESYSTEM,
    FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("TanaWindowsItems");
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
const WIDTH: i32 = 420;
const HEIGHT: i32 = 348;
const ROW_HEIGHT: i32 = 28;
const EDIT: usize = 100;
const LIST: usize = 101;
const BROWSE: usize = 102;
const CANCEL: usize = 103;
const ADD: usize = 104;
const WM_SAMPLE_READY: u32 = WM_APP + 31;
const TIMER: usize = 1;
const TIMEOUT: Duration = Duration::from_secs(5);

thread_local! {
    static ACTIVE: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
}

/// Windowsのダイアログから選んだファイルシステム上のパスを受け取る.
pub(super) unsafe fn pick(owner: HWND, folders: bool) -> Result<Option<PathBuf>> {
    let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
    let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
    if folders {
        options |= FOS_PICKFOLDERS;
    }
    dialog.SetOptions(options)?;
    let title = label(if folders { "Browse…" } else { "Sample file" });
    dialog.SetTitle(PCWSTR(title.as_ptr()))?;
    if let Err(error) = dialog.Show(Some(owner)) {
        return if error.code() == ERROR_CANCELLED.to_hresult() { Ok(None) } else { Err(error) };
    }
    let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
    let result = PathBuf::from(OsString::from_wide(PCWSTR(path.0).as_wide()));
    CoTaskMemFree(Some(path.0.cast()));
    Ok(Some(result))
}

pub(super) unsafe fn register(instance: HINSTANCE) -> Result<()> {
    if RegisterClassW(&WNDCLASSW {
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpfnWndProc: Some(proc),
        lpszClassName: CLASS,
        ..Default::default()
    }) == 0 {
        return Err(Error::from_thread());
    }
    Ok(())
}

#[derive(Clone, Copy, Default)]
struct Controls {
    edit: HWND,
    browse: HWND,
    list: HWND,
    cancel: HWND,
    add: HWND,
}

struct Row {
    name: String,
    checked: bool,
    added: bool,
}

struct Reply {
    path: PathBuf,
    names: Option<Vec<String>>,
    ready: Instant,
}

struct Pending {
    generation: usize,
    deadline: Instant,
    cancelled: Arc<AtomicBool>,
    reply: mpsc::Receiver<Reply>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

struct Sample {
    owner: HWND,
    previous_focus: HWND,
    blocks_owner: Cell<bool>,
    dpi: Cell<u32>,
    font: Cell<HFONT>,
    brush: Cell<HBRUSH>,
    controls: Cell<Controls>,
    generation: Cell<usize>,
    pending: RefCell<Option<Pending>>,
    failed: Cell<bool>,
    composing: Cell<bool>,
    rows: RefCell<Vec<Row>>,
}

impl Drop for Sample {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.font.get().into());
            let _ = DeleteObject(self.brush.get().into());
        }
    }
}

pub(super) unsafe fn show(owner: HWND) -> Result<()> {
    let dpi = GetDpiForWindow(owner).max(96);
    let frame = frame(dpi)?;
    let mut rc = RECT::default();
    GetWindowRect(owner, &mut rc)?;
    let s = Rc::new(Sample {
        owner,
        previous_focus: GetFocus(),
        blocks_owner: Cell::new(false),
        dpi: Cell::new(dpi),
        font: Cell::new(paint::font(dpi)),
        brush: Cell::new(CreateSolidBrush(util::rgb(theme::pal().field))),
        controls: Cell::default(),
        generation: Cell::new(0),
        pending: RefCell::default(),
        failed: Cell::new(false),
        composing: Cell::new(false),
        rows: RefCell::default(),
    });
    let width = frame.right - frame.left;
    let height = frame.bottom - frame.top;
    let name = label("Add Windows items");
    let hwnd = CreateWindowExW(
        WS_EX_DLGMODALFRAME, CLASS, PCWSTR(name.as_ptr()), STYLE,
        rc.left + (rc.right - rc.left - width) / 2, rc.top + (rc.bottom - rc.top - height) / 2,
        width, height, Some(owner), None, Some(GetModuleHandleW(None)?.into()),
        Some(std::ptr::from_ref(&s).cast()),
    )?;
    ACTIVE.set(hwnd);
    s.blocks_owner.set(IsWindowEnabled(owner).as_bool());
    let _ = EnableWindow(owner, false);
    dark::apply(hwnd);
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    let _ = SetActiveWindow(hwnd);
    let _ = SetFocus(Some(s.controls.get().edit));
    Ok(())
}

fn frame(dpi: u32) -> Result<RECT> {
    let mut frame = rect(0, 0, scale(WIDTH, dpi), scale(HEIGHT, dpi));
    unsafe { AdjustWindowRectExForDpi(&mut frame, STYLE, false, WS_EX_DLGMODALFRAME, dpi)? };
    Ok(frame)
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT { left, top, right, bottom }
}

fn label(text: &str) -> Vec<u16> {
    util::wide_os(tr(favorites::lang(), text).as_ref())
}

pub(super) unsafe fn refresh() {
    let hwnd = ACTIVE.get();
    if !hwnd.is_invalid() {
        if let Some(state) = window_state::<Sample>(hwnd) {
            state.refresh(hwnd);
        }
    }
}

pub(super) unsafe fn handle_key(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN {
        return false;
    }
    let hwnd = ACTIVE.get();
    if hwnd.is_invalid() || hwnd != GetAncestor(msg.hwnd, GA_ROOT) {
        return false;
    }
    let Some(state) = window_state::<Sample>(hwnd) else { return false };
    let controls = state.controls.get();
    let focused = GetFocus();
    if focused == controls.edit && state.composing.get() {
        return false;
    }
    match VIRTUAL_KEY(msg.wParam.0 as u16) {
        VK_ESCAPE => state.close(hwnd),
        VK_TAB => {
            if let Ok(next) = GetNextDlgTabItem(hwnd, Some(focused), GetKeyState(VK_SHIFT.0.into()) < 0) {
                let _ = SetFocus(Some(next));
            }
        }
        VK_RETURN if focused == controls.edit => state.load(hwnd),
        VK_RETURN if focused == controls.browse => state.browse(hwnd),
        VK_RETURN if focused == controls.add => state.add(hwnd),
        VK_RETURN if focused == controls.cancel => state.close(hwnd),
        VK_SPACE if focused == controls.list => {
            let selected = SendMessageW(controls.list, LB_GETCURSEL, None, None).0;
            state.toggle(selected as usize);
        }
        _ => return false,
    }
    true
}

impl Sample {
    unsafe fn create_controls(&self, hwnd: HWND, instance: HINSTANCE) -> Result<()> {
        let child = |class, title: &str, id, extra, ex| {
            let text = label(title);
            CreateWindowExW(
                ex, class, PCWSTR(text.as_ptr()), WS_CHILD | WS_VISIBLE | WS_TABSTOP | extra,
                0, 0, 0, 0, Some(hwnd), Some(HMENU(id as *mut _)), Some(instance), None,
            )
        };
        let button = |title, id| child(w!("BUTTON"), title, id, WINDOW_STYLE(BS_OWNERDRAW as u32), WINDOW_EX_STYLE(0));
        let controls = Controls {
            edit: child(w!("EDIT"), "", EDIT, WINDOW_STYLE(ES_AUTOHSCROLL as u32) | WS_BORDER, WINDOW_EX_STYLE(0))?,
            browse: button("Browse…", BROWSE)?,
            list: child(w!("LISTBOX"), "", LIST, WS_VSCROLL | WS_BORDER
                | WINDOW_STYLE((LBS_OWNERDRAWFIXED | LBS_NOINTEGRALHEIGHT) as u32), WINDOW_EX_STYLE(0))?,
            cancel: button("Cancel", CANCEL)?,
            add: button("Add", ADD)?,
        };
        self.controls.set(controls);
        let _ = SetWindowSubclass(controls.edit, Some(edit_proc), 0, 0);
        let _ = SetWindowSubclass(controls.list, Some(list_proc), 0, 0);
        self.layout();
        self.refresh(hwnd);
        Ok(())
    }

    unsafe fn layout(&self) {
        let c = self.controls.get();
        let s = |value| scale(value, self.dpi.get());
        let place = |child, x, y, w, h| {
            let _ = SendMessageW(child, WM_SETFONT, Some(WPARAM(self.font.get().0 as usize)), None);
            let _ = MoveWindow(child, s(x), s(y), s(w), s(h), true);
        };
        place(c.edit, 18, 48, 284, 28);
        place(c.browse, 310, 47, 92, 30);
        place(c.list, 18, 88, 384, 206);
        place(c.cancel, 228, 304, 84, 30);
        place(c.add, 318, 304, 84, 30);
        let _ = SendMessageW(c.list, LB_SETITEMHEIGHT, None, Some(LPARAM(s(ROW_HEIGHT) as isize)));
    }

    unsafe fn refresh(&self, hwnd: HWND) {
        let c = self.controls.get();
        let old = self.brush.replace(CreateSolidBrush(util::rgb(theme::pal().field)));
        let _ = DeleteObject(old.into());
        let title = label("Add Windows items");
        let _ = SetWindowTextW(hwnd, PCWSTR(title.as_ptr()));
        for (child, title) in [(c.browse, "Browse…"), (c.cancel, "Cancel"), (c.add, "Add")] {
            let text = label(title);
            let _ = SetWindowTextW(child, PCWSTR(text.as_ptr()));
        }
        let cue = label("Sample file");
        let _ = SendMessageW(c.edit, EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(cue.as_ptr() as isize)));
        let prefixes = favorites::config().context_menu_windows;
        for row in self.rows.borrow_mut().iter_mut() {
            row.added = windows_item_priority(&row.name, &prefixes).is_some();
        }
        self.update_add();
        dark::apply_control(c.edit);
        dark::apply_control(c.list);
        dark::apply(hwnd);
    }

    unsafe fn clear(&self, hwnd: HWND) {
        self.pending.take();
        let _ = KillTimer(Some(hwnd), TIMER);
        self.failed.set(false);
        self.rows.borrow_mut().clear();
        let c = self.controls.get();
        let _ = SendMessageW(c.list, LB_RESETCONTENT, None, None);
        let _ = ShowWindow(c.list, SW_HIDE);
        self.update_add();
        let _ = InvalidateRect(Some(hwnd), None, false);
    }

    unsafe fn browse(&self, hwnd: HWND) {
        match pick(hwnd, false) {
            Ok(Some(path)) => {
                let path = util::wide_os(path.as_os_str());
                let _ = SetWindowTextW(self.controls.get().edit, PCWSTR(path.as_ptr()));
                self.load(hwnd);
            }
            Ok(None) => {}
            Err(error) => context_menu::log_menu(format!("error: settings sample picker: {error}")),
        }
    }

    unsafe fn load(&self, hwnd: HWND) {
        self.clear(hwnd);
        let edit = self.controls.get().edit;
        let path = util::edit_text(edit);
        if path.is_empty() {
            return;
        }
        let generation = self.generation.get().wrapping_add(1);
        self.generation.set(generation);
        let cancelled = Arc::new(AtomicBool::new(false));
        let (send, reply) = mpsc::channel();
        let deadline = Instant::now() + TIMEOUT;
        let destination = hwnd.0 as usize;
        *self.pending.borrow_mut() = Some(Pending { generation, deadline, cancelled: cancelled.clone(), reply });
        if SetTimer(Some(hwnd), TIMER, TIMEOUT.as_millis() as u32, None) == 0 {
            self.pending.take();
            self.failed.set(true);
            return;
        }
        context_menu::sample_items(PathBuf::from(path), cancelled, move |path, names| {
            if send.send(Reply { path, names, ready: Instant::now() }).is_ok() {
                let hwnd = HWND(destination as *mut _);
                let _ = PostMessageW(Some(hwnd), WM_SAMPLE_READY, WPARAM(generation), LPARAM(0));
            }
        });
    }

    unsafe fn receive(&self, hwnd: HWND, generation: Option<usize>) {
        let (reply, deadline) = {
            let pending = self.pending.borrow();
            let Some(pending) = pending.as_ref() else { return };
            if generation.is_some_and(|number| number != pending.generation) {
                return;
            }
            (pending.reply.try_recv(), pending.deadline)
        };
        let reply = match reply {
            Ok(reply) if reply.ready <= deadline => Some(reply),
            Err(mpsc::TryRecvError::Empty) if Instant::now() < deadline => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if SetTimer(Some(hwnd), TIMER, remaining.as_millis() as u32 + 1, None) != 0 {
                    return;
                }
                None
            }
            _ => None,
        };
        self.pending.take();
        let _ = KillTimer(Some(hwnd), TIMER);
        let result = reply.and_then(|reply| reply.names.map(|names| (reply.path, names)));
        self.failed.set(result.is_none());
        if let Some((path, names)) = result {
            let count = names.len();
            let prefixes = favorites::config().context_menu_windows;
            *self.rows.borrow_mut() = names.into_iter().map(|name| Row {
                added: windows_item_priority(&name, &prefixes).is_some(),
                name,
                checked: false,
            }).collect();
            let list = self.controls.get().list;
            for _ in 0..count {
                let _ = SendMessageW(list, LB_ADDSTRING, None, None);
            }
            let _ = SendMessageW(list, LB_SETCURSEL, Some(WPARAM(0)), None);
            let _ = ShowWindow(list, SW_SHOWNA);
            super::draw_now(hwnd);
            context_menu::log_menu(format!("settings: sample {} items={count}", path.display()));
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }

    unsafe fn toggle(&self, index: usize) {
        if let Some(row) = self.rows.borrow_mut().get_mut(index).filter(|row| !row.added) {
            row.checked = !row.checked;
        }
        let _ = InvalidateRect(Some(self.controls.get().list), None, false);
        self.update_add();
    }

    unsafe fn update_add(&self) {
        let enabled = self.rows.borrow().iter().any(|row| row.checked && !row.added);
        let _ = EnableWindow(self.controls.get().add, enabled);
    }

    unsafe fn add(&self, hwnd: HWND) {
        let names: Vec<_> = self.rows.borrow().iter()
            .filter(|row| row.checked && !row.added).map(|row| row.name.clone()).collect();
        if !names.is_empty() {
            favorites::add_windows(names);
            self.close(hwnd);
        }
    }

    unsafe fn close(&self, hwnd: HWND) {
        self.unblock();
        let _ = DestroyWindow(hwnd);
        if IsWindow(Some(self.owner)).as_bool() {
            let _ = SetActiveWindow(self.owner);
            let _ = SetFocus(Some(self.previous_focus));
        }
    }

    unsafe fn unblock(&self) {
        if self.blocks_owner.replace(false) {
            let _ = EnableWindow(self.owner, true);
        }
    }

    unsafe fn draw(&self, hdc: HDC, client: RECT) {
        let colors = theme::pal();
        let s = |value| scale(value, self.dpi.get());
        paint::fill(hdc, &client, colors.bg);
        let lang = favorites::lang();
        let mut description: Vec<_> = tr(lang, "Pick a sample file. Its right-click items are listed below.")
            .encode_utf16().collect();
        if !description.is_empty() {
            SetTextColor(hdc, util::rgb(colors.text_secondary));
            DrawTextW(hdc, &mut description, &mut rect(s(18), s(10), s(402), s(44)), DT_WORDBREAK | DT_NOPREFIX);
        }
        let status = if self.pending.borrow().is_some() {
            "Loading…"
        } else if self.failed.get() {
            "Couldn't read the right-click menu of this file."
        } else {
            ""
        };
        paint::draw_text(hdc, &tr(lang, status), colors.text_tertiary,
            rect(s(18), s(88), s(402), s(120)), DT_END_ELLIPSIS);
    }

    unsafe fn draw_item(&self, item: &DRAWITEMSTRUCT) {
        let colors = theme::pal();
        let old = SelectObject(item.hDC, self.font.get().into());
        let _ = SetBkMode(item.hDC, TRANSPARENT);
        let focused = item.itemState.0 & ODS_FOCUS.0 != 0;
        let selected = item.itemState.0 & ODS_SELECTED.0 != 0;
        let disabled = item.itemState.0 & ODS_DISABLED.0 != 0;
        let id = item.CtlID as usize;
        if id == LIST {
            self.draw_row(item, selected, focused);
        } else if let Some((title, primary)) = match id {
            BROWSE => Some(("Browse…", false)),
            CANCEL => Some(("Cancel", false)),
            ADD => Some(("Add", true)),
            _ => None,
        } {
            let (bg, fg) = if disabled {
                (colors.bg_subtle, colors.text_tertiary)
            } else if primary {
                (if selected { colors.text_tertiary } else { colors.accent }, 0xFFFFFF)
            } else {
                (if selected { colors.selected } else { colors.field }, colors.text)
            };
            draw_colored_button(item.hDC, item.rcItem, &tr(favorites::lang(), title),
                bg, fg, None, focused, self.dpi.get());
        }
        SelectObject(item.hDC, old);
    }

    unsafe fn draw_row(&self, item: &DRAWITEMSTRUCT, selected: bool, focused: bool) {
        let colors = theme::pal();
        let rc = item.rcItem;
        let s = |value| scale(value, self.dpi.get());
        let hdc = item.hDC;
        paint::fill(hdc, &rc, if selected { colors.selected } else { colors.bg });
        let rows = self.rows.borrow();
        let Some(row) = rows.get(item.itemID as usize) else { return };
        let ink = if row.added { colors.text_tertiary } else { colors.text };
        let left = rc.left + s(10);
        let top = rc.top + (rc.bottom - rc.top - s(14)) / 2;
        let bounds = rect(left, top, left + s(14), top + s(14));
        let checked = row.checked || row.added;
        let box_color = if row.added { colors.text_tertiary } else if checked { colors.accent } else { colors.border };
        paint::fill(hdc, &bounds, box_color);
        let inner = rect(bounds.left + 1, bounds.top + 1, bounds.right - 1, bounds.bottom - 1);
        if checked {
            paint::draw_text(hdc, "✓", 0xFFFFFF, bounds, DT_CENTER);
        } else {
            paint::fill(hdc, &inner, colors.field);
        }
        let name_right = rc.right - s(if row.added { 68 } else { 8 });
        paint::draw_text(hdc, &row.name, ink, rect(rc.left + s(34), rc.top, name_right, rc.bottom), DT_END_ELLIPSIS);
        if row.added {
            paint::draw_text(hdc, &tr(favorites::lang(), "added"), ink,
                rect(name_right, rc.top, rc.right - s(8), rc.bottom), DT_RIGHT);
        }
        if focused {
            let _ = DrawFocusRect(hdc, &rc);
        }
    }
}

unsafe extern "system" fn edit_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if matches!(msg, WM_IME_STARTCOMPOSITION | WM_IME_ENDCOMPOSITION | WM_KILLFOCUS) {
        if let Some(state) = window_state::<Sample>(GetAncestor(hwnd, GA_ROOT)) {
            state.composing.set(msg == WM_IME_STARTCOMPOSITION);
        }
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

unsafe extern "system" fn list_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if msg == WM_LBUTTONDOWN {
        let hit = SendMessageW(hwnd, LB_ITEMFROMPOINT, None, Some(lp)).0 as usize;
        if hit >> 16 == 0 {
            if let Some(state) = window_state::<Sample>(GetAncestor(hwnd, GA_ROOT)) {
                state.toggle(hit & 0xffff);
            }
        }
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| message(hwnd, msg, wp, lp)))
        .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wp, lp))
}

unsafe fn message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(state) = message_state::<Sample>(hwnd, msg, lp) else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_CREATE => {
            let instance = (*(lp.0 as *const CREATESTRUCTW)).hInstance;
            if state.create_controls(hwnd, instance).is_err() {
                return LRESULT(-1);
            }
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => paint_window(hwnd, state.font.get(), |hdc, client| state.draw(hdc, client)),
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let brush = paint::edit_colors(HDC(wp.0 as *mut _), state.brush.get());
            return LRESULT(brush.0 as isize);
        }
        WM_MEASUREITEM if lp.0 != 0 => {
            let item = &mut *(lp.0 as *mut MEASUREITEMSTRUCT);
            item.itemHeight = scale(ROW_HEIGHT, state.dpi.get()) as u32;
            return LRESULT(1);
        }
        WM_DRAWITEM if lp.0 != 0 => {
            state.draw_item(&*(lp.0 as *const DRAWITEMSTRUCT));
            return LRESULT(1);
        }
        WM_COMMAND => match (util::loword(wp.0) as usize, (wp.0 >> 16) as u32) {
            (EDIT, EN_CHANGE) if !state.controls.get().edit.is_invalid() => state.clear(hwnd),
            (BROWSE, BN_CLICKED) => state.browse(hwnd),
            (CANCEL, BN_CLICKED) => state.close(hwnd),
            (ADD, BN_CLICKED) => state.add(hwnd),
            _ => {}
        },
        WM_TIMER if wp.0 == TIMER => state.receive(hwnd, None),
        WM_SAMPLE_READY => state.receive(hwnd, Some(wp.0)),
        theme::WM_APPLY_THEME => state.refresh(hwnd),
        WM_DPICHANGED if lp.0 != 0 => {
            let dpi = u32::from(util::loword(wp.0));
            let bounds = &*(lp.0 as *const RECT);
            state.dpi.set(dpi);
            let old = state.font.replace(paint::font(dpi));
            let _ = SetWindowPos(hwnd, None, bounds.left, bounds.top, bounds.right - bounds.left,
                bounds.bottom - bounds.top, SWP_NOACTIVATE | SWP_NOZORDER);
            state.layout();
            let _ = DeleteObject(old.into());
        }
        WM_CLOSE => state.close(hwnd),
        WM_DESTROY => {
            state.pending.take();
            state.unblock();
            if ACTIVE.get() == hwnd {
                ACTIVE.set(HWND::default());
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}
