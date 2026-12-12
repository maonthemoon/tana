//! Favoritesの見せ方と操作. パスの欄の下の一覧(F38), `☆`と左の欄(F70), 足す(`Ctrl+D`. F65),
//! 並べ替え(F66), 外す(確かめる画面. F67, F105). 中身は`favorites.rs`が持ち, ここはつなぐだけにする.
//! 一覧を出すときにディスクやネットワークを読まない. 名前はパスの文字から作る.

use super::{dict, diag, fav_dialog, favorites, paint, util, window_of, Window};
use std::path::Path;
use tana_core::favorites::{display_name, path_key, Dropdown, DropdownAction, DropdownKey};
use tana_core::messages;
use tana_core::placement::scale;
use windows::core::{w, Error, PCWSTR, Result};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VIRTUAL_KEY, VK_CONTROL, VK_DELETE, VK_DOWN,
    VK_ESCAPE, VK_MENU, VK_RETURN, VK_SHIFT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const EMPTY_MESSAGE: &str = "No favorites yet. Press Ctrl+D to add this folder.";
const DROPDOWN_CLASS: PCWSTR = w!("TanaFavorites");

/// 窓ごとのFavoritesの見え方.
#[derive(Default)]
pub struct FavoritesView {
    /// パスの欄の下の一覧. 出していなければ`None`.
    dropdown: Option<Dropdown>,
    /// 一覧の先頭に出している行.
    dropdown_top: usize,
    /// 左の欄を出している.
    column: bool,
    /// 左の欄でカーソルのある行と, それが`×`の上か.
    hot: Option<(usize, bool)>,
    tracking: bool,
    /// 外すかを確かめる画面を出している. その間はパスの欄からフォーカスが外れても一覧を閉じない.
    confirming: bool,
    /// 最後にログに書いた`favs: show`の行(一覧, 左の欄). 同じ中身は繰り返さない.
    logged: [Option<String>; 2],
}

#[derive(Clone, Copy)]
enum Place {
    Dropdown,
    Column,
}

impl Place {
    fn name(self) -> &'static str {
        match self {
            Self::Dropdown => "dropdown",
            Self::Column => "column",
        }
    }
}

impl FavoritesView {
    pub fn with_column(column: bool) -> Self {
        Self { column, ..Self::default() }
    }
}

pub unsafe fn register(instance: HINSTANCE) -> Result<()> {
    if RegisterClassW(&WNDCLASSW {
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpfnWndProc: Some(dropdown_proc),
        lpszClassName: DROPDOWN_CLASS,
        ..Default::default()
    }) == 0
    {
        return Err(Error::from_thread());
    }
    Ok(())
}

/// パスの欄の下の一覧を出す子の窓. 押しても窓のフォーカスはパスの欄に残る.
pub unsafe fn create_dropdown(parent: HWND, instance: HINSTANCE) -> Result<HWND> {
    CreateWindowExW(
        WINDOW_EX_STYLE(0), DROPDOWN_CLASS, w!(""),
        WS_CHILD | WS_CLIPSIBLINGS,
        0, 0, 0, 0, Some(parent), None, Some(instance), None,
    )
}

fn log_line(place: Place, rows: &[String]) -> String {
    let names: Vec<String> = rows.iter().map(|path| display_name(path)).collect();
    format!("favs: show {} {}", place.name(), names.join("|"))
}

impl Window {
    /// ペイン(パスの欄から一覧まで)の左端.
    pub fn pane_left(&self) -> i32 {
        if self.favorites.borrow().column { paint::column_width(self.dpi.get()) } else { 0 }
    }

    pub fn paint_column(&self) -> paint::ColumnPaint {
        let rows = favorites::current().into_folders();
        let folder = self.view.borrow().folder().to_string_lossy().into_owned();
        let key = path_key(&folder);
        let current = rows.iter().position(|row| path_key(row) == key);
        paint::ColumnPaint { rows, current, hot: self.favorites.borrow().hot }
    }

    fn log_shown(&self, place: Place, line: Option<String>) {
        let mut state = self.favorites.borrow_mut();
        let slot = &mut state.logged[place as usize];
        if *slot == line {
            return;
        }
        if let Some(line) = &line {
            diag::log(line);
        }
        *slot = line;
    }

    pub fn dropdown_open(&self) -> bool {
        self.favorites.borrow().dropdown.is_some()
    }

    /// パスの欄を押したときと`Ctrl+L`で出す. 出した直後は全部の行を出し, どれも選ばない.
    pub unsafe fn show_dropdown(&self, hwnd: HWND) {
        favorites::reload();
        {
            let mut state = self.favorites.borrow_mut();
            state.dropdown = Some(Dropdown::new(&favorites::current()));
            state.dropdown_top = 0;
        }
        self.update_dropdown(hwnd);
    }

    pub unsafe fn close_dropdown(&self) {
        if self.favorites.borrow_mut().dropdown.take().is_none() {
            return;
        }
        self.log_shown(Place::Dropdown, None);
        let _ = ShowWindow(self.dropdown.get(), SW_HIDE);
    }

    /// パスの欄で文字を打った. 打った文字で一覧を絞る.
    pub unsafe fn dropdown_query_changed(&self, hwnd: HWND) {
        if !self.dropdown_open() {
            return;
        }
        let text = util::edit_text(self.edit.get()).to_string_lossy().into_owned();
        {
            let mut state = self.favorites.borrow_mut();
            if let Some(dropdown) = state.dropdown.as_mut() {
                dropdown.set_query(&favorites::current(), &text, dict::get());
            }
            state.dropdown_top = 0;
        }
        self.update_dropdown(hwnd);
    }

    /// 出す行の数と先頭を決めて, 置き直す. 合う行がなければ隠す.
    pub unsafe fn update_dropdown(&self, hwnd: HWND) {
        let dropdown = self.dropdown.get();
        let dpi = self.dpi.get();
        let client = self.pane_client(hwnd);
        let bounds = paint::path_rect(self.pane_left(), client.right, dpi, !self.is_right());
        let top = bounds.bottom + scale(4, dpi);
        let status_top = self.list_layout(hwnd).status_top;
        let shown = {
            let mut state = self.favorites.borrow_mut();
            let rows = match state.dropdown.as_ref() {
                Some(list) if !list.is_hidden() => Some((list.rows().len(), list.selected(), log_line(Place::Dropdown, list.rows()))),
                _ => None,
            };
            rows.map(|(count, selected, line)| {
                let visible = count.clamp(1, paint::dropdown_fit(status_top - top, dpi));
                let mut first = state.dropdown_top.min(count.saturating_sub(visible));
                if let Some(selected) = selected {
                    if selected < first {
                        first = selected;
                    } else if selected >= first + visible {
                        first = selected + 1 - visible;
                    }
                }
                state.dropdown_top = first;
                (paint::dropdown_height(visible, dpi), line)
            })
        };
        match &shown {
            Some((height, _)) => {
                let _ = SetWindowPos(dropdown, Some(HWND_TOP), bounds.left, top,
                    bounds.right - bounds.left, *height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                let _ = InvalidateRect(Some(dropdown), None, false);
            }
            None => {
                let _ = ShowWindow(dropdown, SW_HIDE);
            }
        }
        self.log_shown(Place::Dropdown, shown.map(|(_, line)| line));
    }

    fn dropdown_visible_rows(&self, height: i32) -> usize {
        paint::dropdown_fit(height, self.dpi.get())
    }

    /// パスの欄でのキー. 一覧で受けたら`true`. 受けなければ今までどおりパスの欄で扱う.
    pub unsafe fn dropdown_key(&self, hwnd: HWND, msg: &MSG) -> bool {
        if msg.hwnd != self.edit.get() || !self.dropdown_open() {
            return false;
        }
        let held = |key: VIRTUAL_KEY| GetKeyState(key.0 as i32) < 0;
        let (ctrl, shift, alt) = (held(VK_CONTROL), held(VK_SHIFT), held(VK_MENU));
        if ctrl || shift {
            return false;
        }
        let key = match (VIRTUAL_KEY(msg.wParam.0 as u16), alt) {
            (VK_DOWN, false) => DropdownKey::Down,
            (VK_UP, false) => DropdownKey::Up,
            (VK_RETURN, false) => DropdownKey::Enter,
            (VK_UP, true) => DropdownKey::AltUp,
            (VK_DOWN, true) => DropdownKey::AltDown,
            (VK_DELETE, false) => DropdownKey::Delete,
            (VK_ESCAPE, false) => DropdownKey::Escape,
            (VK_TAB, false) => DropdownKey::Tab,
            _ => return false,
        };
        let repeat = msg.lParam.0 & (1 << 30) != 0;
        let mut list = favorites::current();
        let action = {
            let mut state = self.favorites.borrow_mut();
            let Some(dropdown) = state.dropdown.as_mut() else { return false };
            if repeat && matches!(key, DropdownKey::Delete | DropdownKey::Enter) {
                return true;
            }
            dropdown.key(&mut list, key, dict::get())
        };
        match action {
            DropdownAction::PassThrough => return false,
            DropdownAction::Handled => self.update_dropdown(hwnd),
            DropdownAction::Submit => {
                self.close_dropdown();
                self.submit_address(hwnd);
            }
            DropdownAction::Open(path) => self.open_favorite(hwnd, &path, false),
            DropdownAction::Moved { path, from, to } => {
                let _ = (from, to);
                favorites::move_favorite(&path, to < from);
            }
            DropdownAction::ConfirmRemove(path) => self.confirm_remove(hwnd, &path),
            DropdownAction::Cancel => {
                self.close_dropdown();
                self.cancel_address(hwnd);
            }
            DropdownAction::Complete => {
                self.close_dropdown();
                self.complete_address(hwnd);
            }
        }
        true
    }

    /// パスの欄からフォーカスが外れた. 確かめる画面を出している間は閉じない.
    pub unsafe fn address_lost_focus(&self) {
        if !self.favorites.borrow().confirming {
            self.close_dropdown();
        }
    }

    /// 選んだFavoriteへ移る. 一覧は閉じる. 左の欄で選んだときは左の欄も閉じる(F70).
    unsafe fn open_favorite(&self, hwnd: HWND, path: &str, from_column: bool) {
        diag::log(&format!("fav: open {path}"));
        self.close_dropdown();
        if from_column {
            self.set_column(hwnd, false);
        }
        let _ = SetFocus(Some(hwnd));
        self.visit_address(hwnd, Path::new(path), None);
    }

    /// `Ctrl+D`: 今のフォルダーを最後に足す.
    pub unsafe fn add_favorite(&self, hwnd: HWND) {
        let path = self.view.borrow().folder().to_string_lossy().into_owned();
        if favorites::add(&path) {
            self.show_file_status(hwnd, messages::favorite_added(&display_name(&path)));
        } else {
            self.show_file_status(hwnd, messages::favorite_already());
        }
    }

    unsafe fn confirm_remove(&self, hwnd: HWND, path: &str) {
        self.favorites.borrow_mut().confirming = true;
        if let Err(error) = fav_dialog::show(self.root(hwnd), hwnd, path.to_owned()) {
            self.favorites.borrow_mut().confirming = false;
            diag::log(&format!("error: confirm: {error}"));
        }
    }

    /// 確かめる画面を閉じた. `remove`なら外す.
    pub unsafe fn remove_answered(&self, hwnd: HWND, path: &str, remove: bool) {
        self.favorites.borrow_mut().confirming = false;
        if !remove {
            return;
        }
        if favorites::remove(path).is_some() {
            self.show_file_status(hwnd, messages::favorite_removed(&display_name(path)));
        }
    }

    /// Favoritesが変わった(どの窓で変えても, 人が設定ファイルを直しても来る).
    pub unsafe fn favorites_changed(&self, hwnd: HWND) {
        let (open, column) = {
            let mut state = self.favorites.borrow_mut();
            if let Some(dropdown) = state.dropdown.as_mut() {
                dropdown.refresh(&favorites::current(), dict::get());
            }
            state.hot = None;
            (state.dropdown.is_some(), state.column)
        };
        if open {
            self.update_dropdown(hwnd);
        }
        self.log_column();
        self.refresh_chooser(hwnd);
        if column {
            self.invalidate_column(hwnd);
        }
    }

    pub(super) unsafe fn invalidate_column(&self, hwnd: HWND) {
        let area = RECT { left: 0, top: 0, right: self.pane_left(), bottom: self.list_layout(hwnd).status_top };
        let _ = InvalidateRect(Some(hwnd), Some(&area), false);
    }

    fn log_column(&self) {
        let line = self.favorites.borrow().column.then(|| log_line(Place::Column, favorites::current().folders()));
        self.log_shown(Place::Column, line);
    }

    /// 窓を開いたとき. 左の欄を出して始めるなら, そのことをログに書く.
    pub unsafe fn start_favorites(&self) {
        if self.favorites.borrow().column {
            favorites::reload();
            self.log_column();
        }
    }

    pub unsafe fn set_column(&self, hwnd: HWND, open: bool) {
        {
            let mut state = self.favorites.borrow_mut();
            if state.column == open {
                return;
            }
            state.column = open;
            state.hot = None;
        }
        if open {
            favorites::reload();
        }
        self.log_column();
        self.layout(hwnd);
        self.refresh_list(hwnd);
    }

    /// `☆`と左の欄を押した. 受けたら`true`.
    pub unsafe fn favorites_click(&self, hwnd: HWND, x: i32, y: i32) -> bool {
        if self.is_right() {
            return false;
        }
        let dpi = self.dpi.get();
        let star = paint::star_rect(self.pane_left(), dpi);
        if x >= star.left && x < star.right && y >= star.top && y < star.bottom {
            let open = !self.favorites.borrow().column;
            self.set_column(hwnd, open);
            return true;
        }
        if !self.favorites.borrow().column || x >= paint::column_width(dpi) {
            return false;
        }
        let rows = favorites::current().into_folders();
        let status_top = self.list_layout(hwnd).status_top;
        match paint::column_hit(x, y, dpi, rows.len(), status_top) {
            Some((index, true)) => self.confirm_remove(hwnd, &rows[index]),
            Some((index, false)) => self.open_favorite(hwnd, &rows[index], true),
            None => {}
        }
        true
    }

    /// 左の欄の上でカーソルが動いた. 行に色を付け, `×`を出す.
    pub unsafe fn column_hover(&self, hwnd: HWND, x: i32, y: i32) {
        let hot = if self.favorites.borrow().column {
            let count = favorites::current().len();
            paint::column_hit(x, y, self.dpi.get(), count, self.list_layout(hwnd).status_top)
        } else {
            None
        };
        let track = {
            let mut state = self.favorites.borrow_mut();
            if state.hot == hot {
                return;
            }
            state.hot = hot;
            let track = hot.is_some() && !state.tracking;
            state.tracking |= track;
            track
        };
        if track {
            let mut event = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            if TrackMouseEvent(&mut event).is_err() {
                self.favorites.borrow_mut().tracking = false;
            }
        }
        self.invalidate_column(hwnd);
    }

    pub unsafe fn column_leave(&self, hwnd: HWND) {
        let changed = {
            let mut state = self.favorites.borrow_mut();
            state.tracking = false;
            state.hot.take().is_some()
        };
        if changed {
            self.invalidate_column(hwnd);
        }
    }

    unsafe fn dropdown_click(&self, hwnd: HWND, y: i32) {
        let mut client = RECT::default();
        let _ = GetClientRect(self.dropdown.get(), &mut client);
        let visible = self.dropdown_visible_rows(client.bottom);
        let path = {
            let state = self.favorites.borrow();
            let Some(list) = state.dropdown.as_ref() else { return };
            paint::dropdown_hit(y, self.dpi.get(), state.dropdown_top, visible, list.rows().len())
                .map(|index| list.rows()[index].clone())
        };
        if let Some(path) = path {
            self.open_favorite(hwnd, &path, false);
        }
    }

    unsafe fn paint_dropdown(&self, list: HWND) {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(list, &mut ps);
        let mut client = RECT::default();
        let _ = GetClientRect(list, &mut client);
        let visible = self.dropdown_visible_rows(client.bottom);
        {
            let state = self.favorites.borrow();
            if let Some(dropdown) = state.dropdown.as_ref() {
                paint::dropdown(hdc, client, self.font.get(), self.dpi.get(), &paint::DropdownPaint {
                    rows: dropdown.rows(),
                    top: state.dropdown_top,
                    visible,
                    selected: dropdown.selected(),
                });
            }
        }
        let _ = EndPaint(list, &ps);
    }
}

unsafe extern "system" fn dropdown_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let parent = GetParent(hwnd).unwrap_or_default();
        let window = window_of(parent);
        match (msg, window) {
            (WM_MOUSEACTIVATE, _) => LRESULT(MA_NOACTIVATE as isize),
            (WM_ERASEBKGND, _) => LRESULT(1),
            (WM_PAINT, Some(window)) => {
                window.paint_dropdown(hwnd);
                LRESULT(0)
            }
            (WM_LBUTTONDOWN, Some(window)) => {
                window.dropdown_click(parent, (lp.0 >> 16) as i16 as i32);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wp, lp))
}
