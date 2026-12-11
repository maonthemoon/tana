//! Favoritesから外すかを確かめる小さな窓(F67, F105. wakudoriの×と同じ形).
//! 同じ名前の画面(`operation_windows.rs`)と同じく, 操作した窓を止めてその上に出し, テーマの色で自分で描く.

use super::operation_windows::{draw_colored_button, message_state, paint_window, window_state};
use super::paint::{draw_text, fill, font};
use super::theme::pal;
use super::{dark, diag, util, window_of};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use tana_core::favorites::display_name;
use tana_core::i18n::{tr, Lang};
use tana_core::placement::scale;
use windows::core::{w, Error, PCWSTR, Result};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("TanaConfirm");
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
const BUTTON_ID: usize = 100;
const LABELS: [&str; 2] = ["Cancel", "Remove"];
const CANCEL: usize = 0;
const REMOVE: usize = 1;
const DANGER: u32 = 0xB3261E;
const DANGER_PRESSED: u32 = 0x8C1D17;
const WIDTH: i32 = 380;
const HEIGHT: i32 = 128;

struct Confirm {
    owner: HWND,
    previous_focus: HWND,
    blocked: Cell<bool>,
    answered: Cell<bool>,
    heading: String,
    detail: &'static str,
    lang: Option<Lang>,
    answer: RefCell<Option<Box<dyn FnOnce(bool)>>>,
    dpi: u32,
    font: HFONT,
    heading_font: HFONT,
    buttons: Cell<[HWND; 2]>,
}

impl Drop for Confirm {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.font.into());
            let _ = DeleteObject(self.heading_font.into());
        }
    }
}

pub unsafe fn register(instance: HINSTANCE) -> Result<()> {
    if RegisterClassW(&WNDCLASSW {
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpfnWndProc: Some(confirm_proc),
        lpszClassName: CLASS,
        ..Default::default()
    }) == 0
    {
        return Err(Error::from_thread());
    }
    Ok(())
}

/// `owner`の上に出す. 答えは`owner`の`remove_answered`に返す.
pub unsafe fn show(owner: HWND, pane: HWND, path: String) -> Result<()> {
    let heading = format!("Remove {} from Favorites?", display_name(&path));
    show_confirm(owner, heading, "The folder itself is not deleted.", None, Some(path.clone()), move |remove| {
        if let Some(window) = window_of(pane) {
            window.remove_answered(pane, &path, remove);
        }
    })
}

pub unsafe fn show_settings(owner: HWND, name: &str, favorite: bool, answer: impl FnOnce(bool) + 'static) -> Result<()> {
    let (heading, detail) = if favorite {
        (format!("Remove {name} from Favorites?"), "The folder itself is not deleted.")
    } else {
        (format!("Remove {name} from the right-click menu?"), "Tana stops showing this item. Windows keeps it.")
    };
    show_confirm(owner, heading, detail, Some(super::favorites::lang()), None, answer)
}

unsafe fn show_confirm(
    owner: HWND, heading: String, detail: &'static str, lang: Option<Lang>, log_path: Option<String>,
    answer: impl FnOnce(bool) + 'static,
) -> Result<()> {
    let instance = HINSTANCE(GetModuleHandleW(None)?.0);
    let dpi = match GetDpiForWindow(owner) {
        0 => 96,
        dpi => dpi,
    };
    let s = |value| scale(value, dpi);
    let mut frame = RECT { left: 0, top: 0, right: s(WIDTH), bottom: s(HEIGHT) };
    AdjustWindowRectExForDpi(&mut frame, STYLE, false, WS_EX_DLGMODALFRAME, dpi)?;
    let width = frame.right - frame.left;
    let height = frame.bottom - frame.top;
    let monitor = MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST);
    let mut monitor_info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    GetMonitorInfoW(monitor, &mut monitor_info).ok()?;
    let work = monitor_info.rcWork;
    let mut owner_rect = RECT::default();
    GetWindowRect(owner, &mut owner_rect)?;
    let x = (owner_rect.left + (owner_rect.right - owner_rect.left - width) / 2)
        .clamp(work.left, (work.right - width).max(work.left));
    let y = (owner_rect.top + (owner_rect.bottom - owner_rect.top - height) / 2)
        .clamp(work.top, (work.bottom - height).max(work.top));

    let normal = font(dpi);
    let mut heading_font = LOGFONTW::default();
    let _ = GetObjectW(normal.into(), std::mem::size_of::<LOGFONTW>() as i32, Some(std::ptr::from_mut(&mut heading_font).cast()));
    heading_font.lfHeight = -s(16);
    heading_font.lfWeight = FW_BOLD.0 as i32;
    let previous_focus = GetFocus();
    let was_active = GetForegroundWindow() == owner;
    let state = Rc::new(Confirm {
        owner,
        previous_focus,
        blocked: Cell::new(false),
        answered: Cell::new(false),
        heading,
        detail,
        lang,
        answer: RefCell::new(Some(Box::new(answer))),
        dpi,
        font: normal,
        heading_font: CreateFontIndirectW(&heading_font),
        buttons: Cell::default(),
    });
    let hwnd = CreateWindowExW(
        WS_EX_DLGMODALFRAME,
        CLASS,
        PCWSTR(util::wide_os(tr(lang.unwrap_or(Lang::En), "Tana").as_ref()).as_ptr()),
        STYLE,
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
        let _ = SetFocus(Some(state.buttons.get()[CANCEL]));
    } else {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    // e2eがボタンを押せるよう, 画面の座標を書く.
    let place = |button: HWND| {
        let mut rc = RECT::default();
        let _ = GetWindowRect(button, &mut rc);
        format!("{},{},{},{}", rc.left, rc.top, rc.right, rc.bottom)
    };
    let buttons = state.buttons.get();
    if let Some(path) = log_path {
        diag::log(&format!("dialog: fav-remove {path} cancel={} remove={}", place(buttons[CANCEL]), place(buttons[REMOVE])));
    }
    Ok(())
}

unsafe fn add_buttons(hwnd: HWND, instance: HINSTANCE, state: &Confirm) -> Result<()> {
    let mut client = RECT::default();
    GetClientRect(hwnd, &mut client)?;
    let s = |value| scale(value, state.dpi);
    let width = s(84);
    let top = client.bottom - s(14) - s(30);
    let remove_left = client.right - s(18) - width;
    let lefts = [remove_left - s(8) - width, remove_left];
    let mut buttons = [HWND::default(); 2];
    for (index, label) in LABELS.iter().enumerate() {
        let text = util::wide_os(tr(state.lang.unwrap_or(Lang::En), label).as_ref());
        buttons[index] = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BUTTON"),
            PCWSTR(text.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            lefts[index],
            top,
            width,
            s(30),
            Some(hwnd),
            Some(HMENU((BUTTON_ID + index) as *mut _)),
            Some(instance),
            None,
        )?;
    }
    state.buttons.set(buttons);
    Ok(())
}

/// 閉じて答えを返す. 閉じた後は操作した窓の元のフォーカス(パスの欄など)に戻す.
unsafe fn finish(hwnd: HWND, state: &Confirm, remove: bool) {
    if state.answered.replace(true) {
        return;
    }
    let restore = GetForegroundWindow() == hwnd;
    unblock(state);
    let _ = DestroyWindow(hwnd);
    if !IsWindow(Some(state.owner)).as_bool() {
        return;
    }
    if restore {
        let _ = SetActiveWindow(state.owner);
        let focus = state.previous_focus;
        if focus == state.owner || IsChild(state.owner, focus).as_bool() {
            let _ = SetFocus(Some(focus));
        } else {
            let _ = SetFocus(Some(state.owner));
        }
    }
    if let Some(answer) = state.answer.take() {
        answer(remove);
    }
}

unsafe fn unblock(state: &Confirm) {
    if state.blocked.replace(false) {
        let _ = EnableWindow(state.owner, true);
    }
}

/// 確かめる窓でのキー. `Esc`は`Cancel`, `Enter`はフォーカスのあるボタン, `Tab`と`←`/`→`でボタンを移る.
pub unsafe fn handle_key(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN {
        return false;
    }
    let hwnd = GetAncestor(msg.hwnd, GA_ROOT);
    let mut class = [0u16; 32];
    let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
    if &class[..len] != CLASS.as_wide() {
        return false;
    }
    let Some(state) = window_state::<Confirm>(hwnd) else { return false };
    let buttons = state.buttons.get();
    let focused = buttons.iter().position(|button| *button == GetFocus());
    match VIRTUAL_KEY(msg.wParam.0 as u16) {
        VK_ESCAPE => finish(hwnd, &state, false),
        VK_RETURN => finish(hwnd, &state, focused == Some(REMOVE)),
        VK_TAB | VK_LEFT | VK_RIGHT => {
            let next = if focused == Some(CANCEL) { REMOVE } else { CANCEL };
            let _ = SetFocus(Some(buttons[next]));
        }
        _ => return false,
    }
    true
}

unsafe extern "system" fn confirm_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| confirm_message(hwnd, msg, wp, lp)))
        .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wp, lp))
}

unsafe fn confirm_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(state) = message_state::<Confirm>(hwnd, msg, lp) else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_CREATE => {
            let instance = (*(lp.0 as *const CREATESTRUCTW)).hInstance;
            if add_buttons(hwnd, instance, &state).is_err() {
                return LRESULT(-1);
            }
        }
        WM_SETFOCUS => {
            let _ = SetFocus(Some(state.buttons.get()[CANCEL]));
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
        WM_PAINT => paint_window(hwnd, state.font, |hdc, client| draw(hdc, client, &state)),
        WM_DRAWITEM if lp.0 != 0 => {
            let item = &*(lp.0 as *const DRAWITEMSTRUCT);
            let index = (item.CtlID as usize).wrapping_sub(BUTTON_ID);
            if let Some(label) = LABELS.get(index) {
                let pressed = item.itemState.0 & ODS_SELECTED.0 != 0;
                let focused = item.itemState.0 & ODS_FOCUS.0 != 0;
                let c = pal();
                let (bg, text, edge) = match (index == REMOVE, pressed) {
                    (true, false) => (DANGER, 0xFFFFFF, Some(DANGER)),
                    (true, true) => (DANGER_PRESSED, 0xFFFFFF, Some(DANGER_PRESSED)),
                    (false, false) => (c.field, c.text, None),
                    (false, true) => (c.selected, c.text, None),
                };
                let old = SelectObject(item.hDC, state.font.into());
                let _ = SetBkMode(item.hDC, TRANSPARENT);
                let label = tr(dialog_lang(&state), label);
                draw_colored_button(item.hDC, item.rcItem, &label, bg, text, edge, focused, state.dpi);
                SelectObject(item.hDC, old);
                return LRESULT(1);
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_COMMAND if lp.0 != 0 && (wp.0 >> 16) as u32 == BN_CLICKED => {
            match (util::loword(wp.0) as usize).wrapping_sub(BUTTON_ID) {
                CANCEL => finish(hwnd, &state, false),
                REMOVE => finish(hwnd, &state, true),
                _ => {}
            }
        }
        WM_CLOSE => finish(hwnd, &state, false),
        WM_DESTROY => {
            unblock(&state);
            // 答えずに壊れた(操作した窓が閉じたなど)ときは, 外さなかったことにする.
            if !state.answered.replace(true) {
                if let Some(answer) = state.answer.take() {
                    answer(false);
                }
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

unsafe fn draw(hdc: HDC, client: RECT, state: &Confirm) {
    let c = pal();
    let s = |value| scale(value, state.dpi);
    fill(hdc, &client, c.bg);
    let inset = s(18);
    let old = SelectObject(hdc, state.heading_font.into());
    let lang = dialog_lang(state);
    draw_text(hdc, &tr(lang, &state.heading), c.text,
        RECT { left: inset, top: s(12), right: client.right - inset, bottom: s(40) }, DT_END_ELLIPSIS);
    SelectObject(hdc, old);
    draw_text(hdc, &tr(lang, state.detail), c.text_secondary,
        RECT { left: inset, top: s(46), right: client.right - inset, bottom: s(70) }, DT_END_ELLIPSIS);
}

fn dialog_lang(state: &Confirm) -> Lang {
    state.lang.map_or(Lang::En, |_| super::favorites::lang())
}

pub unsafe fn refresh_language(owner: HWND) {
    let hwnd = GetLastActivePopup(owner);
    let mut class = [0u16; 32];
    let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
    if &class[..len] != CLASS.as_wide() {
        return;
    }
    let Some(state) = window_state::<Confirm>(hwnd) else { return };
    let lang = dialog_lang(&state);
    let text = util::wide_os(tr(lang, "Tana").as_ref());
    let _ = SetWindowTextW(hwnd, PCWSTR(text.as_ptr()));
    for (button, label) in state.buttons.get().into_iter().zip(LABELS) {
        let text = util::wide_os(tr(lang, label).as_ref());
        let _ = SetWindowTextW(button, PCWSTR(text.as_ptr()));
        let _ = InvalidateRect(Some(button), None, false);
    }
    let _ = InvalidateRect(Some(hwnd), None, false);
}
