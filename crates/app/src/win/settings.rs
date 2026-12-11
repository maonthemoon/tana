//! 設定の窓(F76). 設定ファイルとレジストリの操作は設定のワーカーに渡す.

mod rows;
mod sample;

use super::operation_windows::{draw_colored_button, message_state, paint_window, window_state};
use super::context_menu::log_menu;
use super::paint::{draw_text, fill, font};
use super::util::{edit_text, loword, rgb, wide_os};
use super::{dark, favorites, log_open_result, theme};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use tana_core::config::{Config, Language, Theme};
use tana_core::i18n::{tr, Lang};
use tana_core::placement::scale;
use windows::core::{w, Error, PCWSTR, Result};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{GetComboBoxInfo, COMBOBOXINFO, DRAWITEMSTRUCT, EM_SETCUEBANNER, ODS_FOCUS, ODS_SELECTED};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("TanaSettings");
const APPLIED_TIMER: usize = 1;
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
const NAV_WIDTH: i32 = 150;
const FOOT_HEIGHT: i32 = 52;
const NAV_TOP: i32 = 10;
const NAV_ROW: i32 = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section { General, Favorites, RightClick, Box }

const SECTIONS: [Section; 4] = [Section::General, Section::Favorites, Section::RightClick, Section::Box];

impl Section {
    fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Favorites => "Favorites",
            Self::RightClick => "Right-click",
            Self::Box => "Box",
        }
    }

    fn index(self) -> usize {
        SECTIONS.iter().position(|section| *section == self).unwrap()
    }
}

const THEMES: [Theme; 3] = [Theme::Auto, Theme::Light, Theme::Dark];
const LANGUAGES: [Language; 3] = [Language::Auto, Language::En, Language::Ja];

const THEME: usize = 1;
const LANGUAGE: usize = 2;
const AUTOSTART: usize = 3;
const ROWS: usize = 4;
const ADD: usize = 5;
const BOX_FOLDER: usize = 6;
const BOX_DATA: usize = 7;
const BROWSE_FOLDER: usize = 8;
const BROWSE_DATA: usize = 9;
const OPEN_CONFIG: usize = 10;
const CLOSE: usize = 11;
const EDIT_IDS: [usize; 2] = [BOX_FOLDER, BOX_DATA];

struct Settings {
    section: Cell<Section>,
    dpi: Cell<u32>,
    font: Cell<HFONT>,
    title_font: Cell<HFONT>,
    brush: Cell<HBRUSH>,
    applied: Cell<bool>,
    lang: Cell<Option<Lang>>,
    box_values: RefCell<[String; 2]>,
    box_initialized: Cell<bool>,
    box_composing: Cell<bool>,
    rows: RefCell<Vec<String>>,
    hot: Cell<Option<usize>>,
}

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
}

impl Drop for Settings {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.font.get().into());
            let _ = DeleteObject(self.title_font.get().into());
            let _ = DeleteObject(self.brush.get().into());
        }
    }
}

pub unsafe fn register(instance: HINSTANCE) -> Result<()> {
    if RegisterClassW(&WNDCLASSW {
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpfnWndProc: Some(window_proc),
        lpszClassName: CLASS,
        ..Default::default()
    }) == 0 {
        return Err(Error::from_thread());
    }
    sample::register(instance)
}

pub fn open() {
    favorites::refresh_autostart();
    favorites::after_reload(|| { log_open_result(unsafe { show() }); });
}

unsafe fn show() -> Result<()> {
    let hwnd = WINDOW.get();
    if !hwnd.is_invalid() {
        let popup = GetLastActivePopup(hwnd);
        let front = if IsWindowVisible(popup).as_bool() { popup } else { hwnd };
        let _ = SetForegroundWindow(front);
        log_menu("settings: show".into());
        if let Some(state) = window_state::<Settings>(hwnd) {
            log_menu(format!("settings: section {}", state.section.get().label()));
        }
        return Ok(());
    }
    let instance = HINSTANCE(GetModuleHandleW(None)?.0);
    let mut point = POINT::default();
    let _ = GetCursorPos(&mut point);
    let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    GetMonitorInfoW(monitor, &mut info).ok()?;
    let (mut dpi, mut y_dpi) = (96, 96);
    let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut y_dpi);
    let (width, height) = (scale(680, dpi), scale(450, dpi));
    let work = info.rcWork;
    let state = Rc::new(Settings {
        section: Cell::new(Section::General),
        dpi: Cell::new(dpi),
        font: Cell::default(),
        title_font: Cell::default(),
        brush: Cell::default(),
        applied: Cell::new(false),
        lang: Cell::default(),
        box_values: RefCell::default(),
        box_initialized: Cell::new(false),
        box_composing: Cell::new(false),
        rows: RefCell::default(),
        hot: Cell::default(),
    });
    let hwnd = CreateWindowExW(
        WS_EX_DLGMODALFRAME, CLASS, w!(""), STYLE,
        (work.left + (work.right - work.left - width) / 2).max(work.left),
        (work.top + (work.bottom - work.top - height) / 2).max(work.top),
        width, height, None, None, Some(instance), Some(std::ptr::from_ref(&state).cast()),
    )?;
    WINDOW.set(hwnd);
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    state.focus_section(hwnd);
    draw_now(hwnd);
    log_menu("settings: show".into());
    log_menu("settings: section General".into());
    Ok(())
}

pub unsafe fn close() {
    if !WINDOW.get().is_invalid() {
        let _ = DestroyWindow(WINDOW.get());
    }
}

pub unsafe fn repaint() {
    if let Some(list) = control(WINDOW.get(), ROWS) {
        let _ = InvalidateRect(Some(list), None, false);
    }
}

pub unsafe fn config_changed(previous: &Config, current: &Config, applied: bool) {
    let hwnd = WINDOW.get();
    if let Some(state) = window_state::<Settings>(hwnd) {
        state.sync(hwnd, previous, current);
        if applied {
            state.show_applied(hwnd);
        }
        sample::refresh();
        if previous.language != current.language {
            super::fav_dialog::refresh_language(hwnd);
        }
    }
}

fn text(lang: Lang, label: &str) -> Vec<u16> {
    wide_os(tr(lang, label).as_ref())
}

unsafe fn set_text(hwnd: HWND, label: &str) {
    let _ = SetWindowTextW(hwnd, PCWSTR(wide_os(label.as_ref()).as_ptr()));
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT { left, top, right, bottom }
}

unsafe fn draw_now(hwnd: HWND) {
    let _ = RedrawWindow(Some(hwnd), None, None, RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN);
}

unsafe fn control(hwnd: HWND, id: usize) -> Option<HWND> {
    GetDlgItem(Some(hwnd), id as i32).ok()
}

unsafe fn send(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    SendMessageW(hwnd, msg, Some(WPARAM(wp)), Some(LPARAM(lp))).0
}

unsafe fn add_control(
    owner: HWND, instance: HINSTANCE, id: usize, class: PCWSTR, style: u32, ex: WINDOW_EX_STYLE,
) -> Result<HWND> {
    CreateWindowExW(
        ex, class, w!(""), WS_CHILD | WS_TABSTOP | WINDOW_STYLE(style), 0, 0, 0, 0,
        Some(owner), Some(HMENU(id as *mut _)), Some(instance), None,
    )
}

impl Settings {
    fn s(&self, px: i32) -> i32 { scale(px, self.dpi.get()) }

    unsafe fn create(&self, hwnd: HWND, instance: HINSTANCE) -> Result<()> {
        let standard = WINDOW_EX_STYLE(0);
        for id in [THEME, LANGUAGE] {
            add_control(hwnd, instance, id, w!("COMBOBOX"), CBS_DROPDOWNLIST as u32 | WS_VSCROLL.0, standard)?;
        }
        for id in EDIT_IDS {
            let edit = add_control(hwnd, instance, id, w!("EDIT"), ES_AUTOHSCROLL as u32, WS_EX_CLIENTEDGE)?;
            if !SetWindowSubclass(edit, Some(box_edit_proc), id, 0).as_bool() {
                return Err(Error::from_thread());
            }
        }
        for id in [AUTOSTART, ADD, BROWSE_FOLDER, BROWSE_DATA, OPEN_CONFIG, CLOSE] {
            add_control(hwnd, instance, id, w!("BUTTON"), BS_OWNERDRAW as u32, standard)?;
        }
        rows::create(hwnd, instance)?;
        let dpi = GetDpiForWindow(hwnd);
        self.update_dpi(hwnd, if dpi == 0 { 96 } else { dpi });
        let config = favorites::config();
        self.sync(hwnd, &config, &config);
        self.layout(hwnd);
        self.apply_theme(hwnd);
        Ok(())
    }

    unsafe fn update_dpi(&self, hwnd: HWND, dpi: u32) {
        self.dpi.set(dpi);
        let normal = font(dpi);
        let mut title = LOGFONTW::default();
        GetObjectW(normal.into(), std::mem::size_of::<LOGFONTW>() as i32, Some(std::ptr::from_mut(&mut title).cast()));
        title.lfHeight = -self.s(18);
        title.lfWeight = FW_BOLD.0 as i32;
        let _ = DeleteObject(self.title_font.replace(CreateFontIndirectW(&title)).into());
        let old = self.font.replace(normal);
        for id in THEME..=CLOSE {
            if let Some(child) = control(hwnd, id) {
                send(child, WM_SETFONT, normal.0 as usize, 0);
            }
        }
        let _ = DeleteObject(old.into());
        if let Some(list) = control(hwnd, ROWS) {
            send(list, LB_SETITEMHEIGHT, 0, self.s(rows::STRIDE) as isize);
        }
    }

    unsafe fn apply_theme(&self, hwnd: HWND) {
        let _ = DeleteObject(self.brush.replace(CreateSolidBrush(rgb(theme::pal().field))).into());
        for id in [THEME, LANGUAGE, ROWS, BOX_FOLDER, BOX_DATA] {
            if let Some(child) = control(hwnd, id) {
                dark::apply_control(child);
                if matches!(id, THEME | LANGUAGE) {
                    let mut info = COMBOBOXINFO { cbSize: std::mem::size_of::<COMBOBOXINFO>() as u32, ..Default::default() };
                    if GetComboBoxInfo(child, &mut info).is_ok() {
                        dark::apply_control(info.hwndList);
                    }
                }
            }
        }
        dark::apply(hwnd);
    }

    unsafe fn sync(&self, hwnd: HWND, previous: &Config, config: &Config) {
        let lang = favorites::lang();
        let language_changed = self.lang.replace(Some(lang)) != Some(lang);
        if language_changed {
            set_text(hwnd, &tr(lang, "Tana settings"));
            for (id, items) in [(THEME, ["Same as Windows", "Light", "Dark"]), (LANGUAGE, ["Same as Windows", "English", "日本語"])] {
                if let Some(combo) = control(hwnd, id) {
                    send(combo, CB_RESETCONTENT, 0, 0);
                    for item in items {
                        send(combo, CB_ADDSTRING, 0, text(lang, item).as_ptr() as isize);
                    }
                }
            }
            for (id, label) in [(AUTOSTART, "Start with Windows"), (ADD, "Add…"), (BROWSE_FOLDER, "Browse…"), (BROWSE_DATA, "Browse…"), (OPEN_CONFIG, "Open config file"), (CLOSE, "Close")] {
                if let Some(child) = control(hwnd, id) {
                    set_text(child, &tr(lang, label));
                }
            }
        }
        for (id, index) in [(THEME, THEMES.iter().position(|x| *x == config.theme)), (LANGUAGE, LANGUAGES.iter().position(|x| *x == config.language))] {
            if let (Some(combo), Some(index)) = (control(hwnd, id), index) {
                send(combo, CB_SETCURSEL, index, 0);
            }
        }
        let cues = favorites::box_cues();
        let mut stored = self.box_values.borrow_mut();
        let initialized = self.box_initialized.replace(true);
        let previous = [&previous.box_folder, &previous.box_data_folder];
        for (i, value) in [&config.box_folder, &config.box_data_folder].into_iter().enumerate() {
            if let Some(edit) = control(hwnd, EDIT_IDS[i]) {
                // 入力中の文字と, 直前に送った変更より新しい入力を読み直しの結果で上書きしない.
                if !initialized || (value != previous[i] && edit_text(edit).to_string_lossy() == *previous[i]) {
                    set_text(edit, value);
                    stored[i].clone_from(value);
                }
                send(edit, EM_SETCUEBANNER, 1, wide_os(cues[i].as_ref()).as_ptr() as isize);
            }
        }
        drop(stored);
        rows::sync(hwnd, self, config);
        let _ = InvalidateRect(Some(hwnd), None, false);
        if let Some(button) = control(hwnd, AUTOSTART) {
            let _ = InvalidateRect(Some(button), None, false);
        }
    }

    unsafe fn layout(&self, hwnd: HWND) {
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        let s = |px| self.s(px);
        let left = s(NAV_WIDTH + 24);
        let right = client.right - s(24);
        let foot = client.bottom - s(FOOT_HEIGHT);
        let place = |id, visible, x, y, w, h| {
            if let Some(child) = control(hwnd, id) {
                let flags = SWP_NOACTIVATE | SWP_NOZORDER | if visible { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
                let _ = SetWindowPos(child, None, x, y, w, h, flags);
            }
        };
        let section = self.section.get();
        let general = section == Section::General;
        place(THEME, general, right - s(160), s(54), s(160), s(140));
        place(LANGUAGE, general, right - s(160), s(94), s(160), s(140));
        place(AUTOSTART, general, right - s(36), s(137), s(36), s(26));
        let show_box = section == Section::Box;
        for (i, (edit, browse)) in [(BOX_FOLDER, BROWSE_FOLDER), (BOX_DATA, BROWSE_DATA)].into_iter().enumerate() {
            let y = s(56 + i as i32 * 46);
            let field = left + s(169);
            place(edit, show_box, field, y, right - field - s(88), s(26));
            place(browse, show_box, right - s(80), y - s(1), s(80), s(28));
        }
        let has_rows = matches!(section, Section::Favorites | Section::RightClick);
        let row_top = s(74);
        let stride = s(rows::STRIDE);
        let count = self.rows.borrow().len();
        let max_rows = ((foot - row_top - s(43)) / stride).max(1) as usize;
        let list_height = count.min(max_rows) as i32 * stride;
        place(ROWS, has_rows && count > 0, left, row_top, right - left, list_height);
        place(ADD, has_rows, left, row_top + list_height + s(if count == 0 { 0 } else { 4 }), s(82), s(28));
        place(OPEN_CONFIG, true, s(18), foot + s(11), s(144), s(30));
        place(CLOSE, true, client.right - s(98), foot + s(11), s(80), s(30));
        if section == Section::RightClick && std::env::var_os("TANA_E2E").is_some() {
            if let Some(button) = control(hwnd, ADD) {
                let mut r = RECT::default();
                if GetWindowRect(button, &mut r).is_ok() {
                    log_menu(format!("settings: buttons add={},{},{},{}", r.left, r.top, r.right, r.bottom));
                }
            }
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }

    unsafe fn focus_section(&self, hwnd: HWND) {
        let id = match self.section.get() {
            Section::General => THEME,
            Section::Box => BOX_FOLDER,
            _ if self.rows.borrow().is_empty() => ADD,
            _ => ROWS,
        };
        if let Some(child) = control(hwnd, id) {
            let _ = SetFocus(Some(child));
        }
    }

    unsafe fn select(&self, hwnd: HWND, section: Section) {
        if self.section.get() == section {
            return;
        }
        self.commit_boxes(hwnd);
        self.section.set(section);
        self.hot.set(None);
        if section == Section::Box {
            favorites::refresh_box_cues();
        }
        if section == Section::Favorites {
            favorites::reload();
        }
        rows::sync(hwnd, self, &favorites::config());
        self.layout(hwnd);
        self.focus_section(hwnd);
        draw_now(hwnd);
        log_menu(format!("settings: section {}", section.label()));
    }

    unsafe fn commit_boxes(&self, hwnd: HWND) {
        if self.section.get() == Section::Box {
            for id in EDIT_IDS {
                self.commit_box(hwnd, id);
            }
        }
    }

    unsafe fn commit_box(&self, hwnd: HWND, id: usize) {
        let Some(edit) = control(hwnd, id) else { return };
        let value = edit_text(edit).to_string_lossy().into_owned();
        let mut fields = self.box_values.borrow_mut();
        let index = id - BOX_FOLDER;
        if fields[index] == value {
            return;
        }
        fields[index].clone_from(&value);
        if id == BOX_FOLDER {
            favorites::set_box_folder(value);
        } else {
            favorites::set_box_data_folder(value);
        }
    }

    unsafe fn show_applied(&self, hwnd: HWND) {
        self.applied.set(true);
        SetTimer(Some(hwnd), APPLIED_TIMER, 2000, None);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }

    unsafe fn command(&self, hwnd: HWND, id: usize, code: u32, child: HWND) {
        match (id, code) {
            (THEME, CBN_SELCHANGE) => {
                if let Some(&value) = THEMES.get(send(child, CB_GETCURSEL, 0, 0) as usize) {
                    favorites::set_theme(value);
                }
            }
            (LANGUAGE, CBN_SELCHANGE) => {
                if let Some(&value) = LANGUAGES.get(send(child, CB_GETCURSEL, 0, 0) as usize) {
                    favorites::set_language(value);
                }
            }
            (AUTOSTART, BN_CLICKED) => favorites::toggle_autostart(),
            (BOX_FOLDER | BOX_DATA, code) if code == EN_KILLFOCUS => self.commit_box(hwnd, id),
            (ADD, BN_CLICKED) if self.section.get() == Section::RightClick => {
                log_open_result(sample::show(hwnd));
            }
            (ADD | BROWSE_FOLDER | BROWSE_DATA, BN_CLICKED) => {
                match sample::pick(hwnd, true) {
                    Ok(Some(path)) if id == ADD => { favorites::add(&path.to_string_lossy()); }
                    Ok(Some(path)) => {
                        let id = if id == BROWSE_FOLDER { BOX_FOLDER } else { BOX_DATA };
                        if let Some(edit) = control(hwnd, id) {
                            set_text(edit, &path.to_string_lossy());
                            self.commit_box(hwnd, id);
                        }
                    }
                    Ok(None) => {}
                    Err(error) => { log_open_result(Err(error)); }
                }
            }
            (OPEN_CONFIG, BN_CLICKED) => {
                self.commit_boxes(hwnd);
                favorites::open_config_file();
            }
            (CLOSE, BN_CLICKED) => { send(hwnd, WM_CLOSE, 0, 0); }
            _ => {}
        }
    }

    unsafe fn paint(&self, hwnd: HWND) {
        paint_window(hwnd, self.font.get(), |hdc, client| {
            let c = theme::pal();
            let lang = favorites::lang();
            let s = |px| self.s(px);
            let left = s(NAV_WIDTH + 24);
            let right = client.right - s(24);
            let foot = client.bottom - s(FOOT_HEIGHT);
            let section = self.section.get();
            fill(hdc, &client, c.bg);
            fill(hdc, &rect(0, 0, s(NAV_WIDTH), foot), c.bg_subtle);
            fill(hdc, &rect(0, foot, client.right, client.bottom), c.bg_subtle);
            fill(hdc, &rect(0, foot, client.right, foot + 1), c.border_faint);
            let heading = SelectObject(hdc, self.title_font.get().into());
            draw_text(hdc, &tr(lang, section.label()), c.text, rect(left, s(14), right, s(44)), DT_LEFT);
            SelectObject(hdc, heading);
            for (index, item) in SECTIONS.into_iter().enumerate() {
                let y = s(NAV_TOP + index as i32 * NAV_ROW);
                let bottom = y + s(NAV_ROW);
                if item == section {
                    fill(hdc, &rect(0, y, s(NAV_WIDTH), bottom), c.selected);
                    fill(hdc, &rect(s(4), y + s(8), s(7), bottom - s(8)), c.accent);
                }
                draw_text(hdc, &tr(lang, item.label()), if item == section { c.text } else { c.text_secondary },
                    rect(s(16), y, s(NAV_WIDTH - 4), bottom), DT_END_ELLIPSIS);
            }
            let label = |name, x, y, end, h, color| {
                draw_text(hdc, &tr(lang, name), color, rect(x, s(y), end, s(y + h)), DT_END_ELLIPSIS);
            };
            match section {
                Section::General => {
                    label("Theme", left, 48, right, 38, c.text);
                    label("Language", left, 89, right, 22, c.text);
                    label("Settings window and tray menu", left, 110, right, 17, c.text_tertiary);
                    label("Start with Windows", left, 128, right, 42, c.text);
                    for y in [86, 128, 170] {
                        fill(hdc, &rect(left, s(y), right, s(y) + 1), c.border_faint);
                    }
                }
                Section::Favorites => label("Alt+↑/↓ to reorder", left, 45, right, 22, c.text_tertiary),
                Section::RightClick => label("Windows items to show under Tana's own items.", left, 45, right, 22, c.text_tertiary),
                Section::Box => {
                    for (i, name) in ["Box folder", "Box Drive data folder"].into_iter().enumerate() {
                        let y = 49 + i as i32 * 46;
                        label(name, left, y, left + s(163), 22, c.text);
                        label("Empty = found automatically", left, y + 20, left + s(163), 18, c.text_tertiary);
                    }
                }
            }
            if self.applied.get() {
                let green = if theme::is_dark() { 0x8DD69A } else { 0x2E6B3A };
                draw_text(hdc, &tr(lang, "Applied"), green, rect(s(172), foot, client.right - s(110), client.bottom), DT_LEFT);
            }
        });
    }

    unsafe fn draw_button(&self, item: &DRAWITEMSTRUCT) {
        let c = theme::pal();
        let pressed = item.itemState.0 & ODS_SELECTED.0 != 0;
        let focused = item.itemState.0 & ODS_FOCUS.0 != 0;
        let id = item.CtlID as usize;
        let old = SelectObject(item.hDC, self.font.get().into());
        let _ = SetBkMode(item.hDC, TRANSPARENT);
        if id == AUTOSTART {
            self.draw_switch(item, focused);
        } else {
            let label = edit_text(item.hwndItem);
            draw_colored_button(item.hDC, item.rcItem, &label.to_string_lossy(),
                if pressed { c.selected } else { c.field }, c.text, None, focused, self.dpi.get());
        }
        SelectObject(item.hDC, old);
    }

    unsafe fn draw_switch(&self, item: &DRAWITEMSTRUCT, focused: bool) {
        let c = theme::pal();
        let s = |px| self.s(px);
        let bounds = item.rcItem;
        fill(item.hDC, &bounds, c.bg);
        let on = favorites::autostart();
        let bg = if on { c.accent } else { c.border };
        let pen = SelectObject(item.hDC, GetStockObject(DC_PEN));
        let brush = SelectObject(item.hDC, GetStockObject(DC_BRUSH));
        SetDCPenColor(item.hDC, rgb(bg));
        SetDCBrushColor(item.hDC, rgb(bg));
        let _ = RoundRect(item.hDC, s(1), s(4), s(35), s(22), s(18), s(18));
        SetDCPenColor(item.hDC, rgb(0xFFFFFF));
        SetDCBrushColor(item.hDC, rgb(0xFFFFFF));
        let x = s(if on { 19 } else { 3 });
        let _ = Ellipse(item.hDC, x, s(6), x + s(14), s(20));
        SelectObject(item.hDC, brush);
        SelectObject(item.hDC, pen);
        if focused {
            let _ = DrawFocusRect(item.hDC, &bounds);
        }
    }
}

pub unsafe fn handle_key(msg: &MSG) -> bool {
    if sample::handle_key(msg) {
        return true;
    }
    if !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
        return false;
    }
    let hwnd = WINDOW.get();
    if hwnd.is_invalid() || GetAncestor(msg.hwnd, GA_ROOT) != hwnd {
        return false;
    }
    let Some(state) = window_state::<Settings>(hwnd) else { return false };
    let id = GetDlgCtrlID(msg.hwnd) as usize;
    if EDIT_IDS.contains(&id) && state.box_composing.get() {
        return false;
    }
    let held = |key: VIRTUAL_KEY| GetKeyState(key.0.into()) < 0;
    match VIRTUAL_KEY(msg.wParam.0 as u16) {
        VK_ESCAPE => {
            if matches!(id, THEME | LANGUAGE) && send(msg.hwnd, CB_GETDROPPEDSTATE, 0, 0) != 0 {
                return false;
            }
            send(hwnd, WM_CLOSE, 0, 0);
        }
        VK_TAB if held(VK_CONTROL) => {
            let offset = if held(VK_SHIFT) { 3 } else { 1 };
            state.select(hwnd, SECTIONS[(state.section.get().index() + offset) % SECTIONS.len()]);
        }
        VK_TAB => {
            if let Ok(next) = GetNextDlgTabItem(hwnd, Some(msg.hwnd), held(VK_SHIFT)) {
                let _ = SetFocus(Some(next));
            }
        }
        VK_HOME if id == THEME && send(msg.hwnd, CB_GETDROPPEDSTATE, 0, 0) == 0 => {
            send(msg.hwnd, CB_SETCURSEL, 0, 0);
            favorites::set_theme(Theme::Auto);
        }
        VK_UP | VK_DOWN if id == ROWS && held(VK_MENU) => {
            rows::reorder(msg.hwnd, &state, msg.wParam.0 == VK_UP.0 as usize);
        }
        VK_RETURN if EDIT_IDS.contains(&id) => state.commit_box(hwnd, id),
        VK_RETURN if matches!(id, AUTOSTART | ADD | BROWSE_FOLDER | BROWSE_DATA | OPEN_CONFIG | CLOSE) => {
            send(msg.hwnd, BM_CLICK, 0, 0);
        }
        _ => return false,
    }
    true
}

unsafe extern "system" fn box_edit_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, _: usize) -> LRESULT {
    match msg {
        WM_IME_STARTCOMPOSITION | WM_IME_ENDCOMPOSITION | WM_KILLFOCUS => {
            if let Some(state) = window_state::<Settings>(GetAncestor(hwnd, GA_ROOT)) {
                state.box_composing.set(msg == WM_IME_STARTCOMPOSITION);
            }
        }
        WM_NCDESTROY => { let _ = RemoveWindowSubclass(hwnd, Some(box_edit_proc), id); }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| window_message(hwnd, msg, wp, lp)))
        .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wp, lp))
}

unsafe fn window_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(state) = message_state::<Settings>(hwnd, msg, lp) else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_CREATE => {
            let instance = (*(lp.0 as *const CREATESTRUCTW)).hInstance;
            if let Err(error) = state.create(hwnd, instance) {
                log_open_result(Err(error));
                return LRESULT(-1);
            }
        }
        WM_DPICHANGED => {
            state.update_dpi(hwnd, loword(wp.0).into());
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_NOZORDER);
            state.layout(hwnd);
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED => { theme::update_from_windows(); }
        theme::WM_APPLY_THEME => state.apply_theme(hwnd),
        WM_PAINT => state.paint(hwnd),
        WM_ERASEBKGND => return LRESULT(1),
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let hdc = HDC(wp.0 as *mut _);
            SetBkColor(hdc, rgb(theme::pal().field));
            SetTextColor(hdc, rgb(theme::pal().text));
            return LRESULT(state.brush.get().0 as isize);
        }
        WM_DRAWITEM if lp.0 != 0 => {
            let item = &*(lp.0 as *const DRAWITEMSTRUCT);
            if item.CtlID as usize == ROWS {
                rows::draw(&state, item);
            } else {
                state.draw_button(item);
            }
            return LRESULT(1);
        }
        WM_COMMAND if lp.0 != 0 => state.command(hwnd, loword(wp.0) as usize, (wp.0 >> 16) as u32, HWND(lp.0 as *mut _)),
        WM_LBUTTONDOWN => {
            let x = lp.0 as i16 as i32;
            let y = (lp.0 >> 16) as i16 as i32;
            if x < state.s(NAV_WIDTH) && y >= state.s(NAV_TOP) {
                if let Some(&section) = SECTIONS.get(((y - state.s(NAV_TOP)) / state.s(NAV_ROW)) as usize) {
                    state.select(hwnd, section);
                }
            }
        }
        WM_TIMER if wp.0 == APPLIED_TIMER => {
            let _ = KillTimer(Some(hwnd), APPLIED_TIMER);
            state.applied.set(false);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        WM_CLOSE => {
            state.commit_boxes(hwnd);
            let _ = DestroyWindow(hwnd);
        }
        WM_DESTROY => { if WINDOW.get() == hwnd { WINDOW.set(HWND::default()); } }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}
