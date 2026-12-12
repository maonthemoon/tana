//! 一覧に対するキー, マウス, スクロールバーの操作.

use super::{diag, drag_out, open_file, paint, pane_handles, pocket, window_of, Window, SHOW_HIDDEN};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use tana_core::fileops::ClipboardCommand;
use tana_core::listing::{ScrollPosition, SelectionAction};
use tana_core::pocket::RowsSnapshot;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Controls::SetScrollInfo;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub(super) struct DragPress {
    x: i32,
    y: i32,
    path: PathBuf,
    deferred_button: Option<WPARAM>,
}

enum Move {
    Up,
    Back,
    Forward,
    Backspace,
}

pub(super) fn mouse_selection(index: usize, button: WPARAM) -> SelectionAction {
    if button.0 & 4 != 0 { // MK_SHIFT
        SelectionAction::ExtendTo(index)
    } else if button.0 & 8 != 0 { // MK_CONTROL
        SelectionAction::Toggle(index)
    } else {
        SelectionAction::Select(index)
    }
}

pub(super) fn selection_key(key: VIRTUAL_KEY, ctrl: bool, shift: bool) -> Option<SelectionAction> {
    Some(match (key, ctrl, shift) {
        (VK_UP, false, _) => SelectionAction::Up { extend: shift },
        (VK_DOWN, false, _) => SelectionAction::Down { extend: shift },
        (VK_HOME, false, false) => SelectionAction::Home,
        (VK_END, false, false) => SelectionAction::End,
        (VK_A, true, false) => SelectionAction::All,
        _ => return None,
    })
}

impl Window {
    pub unsafe fn list_layout(&self, hwnd: HWND) -> paint::Layout {
        if self.pocket.get() {
            return paint::Layout::pocket(self.pane_client(hwnd), self.dpi.get(), pocket::count());
        }
        self.folder_layout(hwnd)
    }

    pub(super) unsafe fn folder_layout(&self, hwnd: HWND) -> paint::Layout {
        let client = self.pane_client(hwnd);
        let view = self.view.borrow();
        paint::Layout::new(client, self.dpi.get(), view.rows.len(), !view.navigation.filter().is_empty(),
            self.pane_left(), !self.is_right())
    }

    pub unsafe fn refresh_list(&self, hwnd: HWND) {
        let layout = self.list_layout(hwnd);
        let (count, pos) = if self.pocket.get() {
            let count = pocket::count();
            let mut view = self.pocket_view.borrow_mut();
            let pos = view.scroll.top();
            view.scroll.set(pos, count, layout.page);
            let client = self.pane_client(hwnd);
            let rows = pocket::with_items(|items| RowsSnapshot::new(items, &view.selection, view.scroll.top()));
            let refreshed = (rows, client.right, client.bottom, self.dpi.get());
            if view.refreshed.as_ref() == Some(&refreshed) {
                return;
            }
            view.refreshed = Some(refreshed);
            (count, view.scroll.top())
        } else {
            let mut view = self.view.borrow_mut();
            let count = view.rows.len();
            let pos = view.scroll.top();
            view.scroll.set(pos, count, layout.page);
            if let Some(index) = self.rename_row(&view) {
                view.scroll.reveal(index, count, layout.page);
            }
            if self.e2e && self.has_folder() {
                let side = if self.is_right() { "right" } else { "left" };
                view.log_view(self.number, side);
                view.log_filter(self.number, self.show_hidden.get());
            }
            (count, view.scroll.top())
        };
        let bar = self.scrollbar.get();
        if !bar.is_invalid() {
            if layout.scrollbar {
                let client = self.pane_client(hwnd);
                let _ = SetWindowPos(bar, None, layout.list_right, layout.rows_top,
                    client.right - layout.list_right, layout.status_top - layout.rows_top,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW);
                SetScrollInfo(bar, SB_CTL, &SCROLLINFO {
                    cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
                    fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                    nMax: count.saturating_sub(1).min(i32::MAX as usize) as i32,
                    nPage: layout.page as u32,
                    nPos: pos.min(i32::MAX as usize) as i32,
                    ..Default::default()
                }, true);
            } else {
                let _ = ShowWindow(bar, SW_HIDE);
            }
        }
        if self.has_visible_folder() {
            self.sync_rename(hwnd, &layout);
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
        self.invalidate_split(hwnd);
    }

    pub(super) unsafe fn select_row(&self, hwnd: HWND, action: SelectionAction) {
        let page = self.list_layout(hwnd).page;
        self.view.borrow_mut().select(action, page);
        self.refresh_list(hwnd);
    }

    unsafe fn scroll(&self, hwnd: HWND, action: impl FnOnce(&mut ScrollPosition, usize, usize)) {
        let page = self.list_layout(hwnd).page;
        let changed = if self.pocket.get() {
            let mut view = self.pocket_view.borrow_mut();
            let old = view.scroll.top();
            action(&mut view.scroll, pocket::count(), page);
            old != view.scroll.top()
        } else {
            let mut view = self.view.borrow_mut();
            let count = view.rows.len();
            let old = view.scroll.top();
            action(&mut view.scroll, count, page);
            old != view.scroll.top()
        };
        if changed {
            self.refresh_list(hwnd);
        }
    }

    pub unsafe fn on_scroll(&self, hwnd: HWND, command: SCROLLBAR_COMMAND) {
        let mut info = SCROLLINFO {
            cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
            fMask: SIF_TRACKPOS,
            ..Default::default()
        };
        if matches!(command, SB_THUMBTRACK | SB_THUMBPOSITION)
            && GetScrollInfo(self.scrollbar.get(), SB_CTL, &mut info).is_err()
        {
            return;
        }
        self.scroll(hwnd, |scroll, rows, page| match command {
            SB_LINEUP => scroll.by(-1, rows, page),
            SB_LINEDOWN => scroll.by(1, rows, page),
            SB_PAGEUP => scroll.by(-(page as isize), rows, page),
            SB_PAGEDOWN => scroll.by(page as isize, rows, page),
            SB_TOP => scroll.set(0, rows, page),
            SB_BOTTOM => scroll.set(rows, rows, page),
            SB_THUMBTRACK | SB_THUMBPOSITION => scroll.set(info.nTrackPos.max(0) as usize, rows, page),
            _ => {}
        });
    }

    pub unsafe fn on_wheel(&self, hwnd: HWND, delta: i16) {
        let mut lines = 3u32;
        let _ = SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES, 0, Some(std::ptr::from_mut(&mut lines).cast()), Default::default(),
        );
        let steps = {
            let mut folder;
            let mut pocket;
            let remainder = if self.pocket.get() {
                pocket = self.pocket_view.borrow_mut();
                &mut pocket.wheel_remainder
            } else {
                folder = self.view.borrow_mut();
                &mut folder.wheel_remainder
            };
            let delta = *remainder + i32::from(delta);
            *remainder = delta % WHEEL_DELTA as i32;
            delta / WHEEL_DELTA as i32
        };
        self.scroll(hwnd, |scroll, rows, page| {
            let lines = if lines == u32::MAX { page as isize } else { lines as isize };
            scroll.by(lines.saturating_mul(-(steps as isize)), rows, page);
        });
    }

    unsafe fn restart_view(&self, hwnd: HWND, select: Option<OsString>) {
        self.close_rename(hwnd);
        self.pending_folder_edit.borrow_mut().take();
        self.visit.set(self.visit.get() + 1);
        self.cancel_context_menu(hwnd);
        self.view.borrow_mut().restart(hwnd, self.pane_id, select);
        if self.is_right() {
            diag::log(&format!("pane: right {}", self.view.borrow().folder().display()));
        }
        self.update_path(hwnd);
        self.sync_filter_edit(hwnd);
        self.refresh_list(hwnd);
    }

    pub unsafe fn visit_address(&self, hwnd: HWND, folder: &Path, select: Option<OsString>) {
        let first = self.chooser.borrow_mut().take().is_some();
        let changed = if first {
            self.view.borrow_mut().navigation = tana_core::navigation::Navigation::with_path(folder.as_os_str());
            true
        } else {
            self.view.borrow_mut().navigation.open_path(folder.as_os_str())
        };
        if changed || select.is_some() {
            self.view.borrow_mut().navigation.set_filter("");
            self.restart_view(hwnd, select);
        } else {
            self.restore_address(hwnd);
        }
    }

    unsafe fn navigate(&self, hwnd: HWND, movement: Move) {
        let (changed, selection, filter_changed) = {
            let mut view = self.view.borrow_mut();
            let navigation = &mut view.navigation;
            match movement {
                Move::Back => (navigation.back(), None, false),
                Move::Forward => (navigation.forward(), None, false),
                Move::Backspace if navigation.erase_filter_char() => (false, None, true),
                Move::Up | Move::Backspace => {
                    let select = navigation.up_path();
                    (select.is_some(), select, false)
                }
            }
        };
        if changed {
            self.restart_view(hwnd, selection);
        } else if filter_changed {
            self.sync_filter_edit(hwnd);
            self.update_rows(hwnd);
        }
    }

    pub unsafe fn open_focused(&self, hwnd: HWND) {
        let (path, folder) = {
            let view = self.view.borrow();
            let Some(entry) = view.focused() else { return };
            (view.selected_path(entry), entry.attributes.directory)
        };
        if folder {
            if self.view.borrow_mut().navigation.open_path(path.as_os_str()) {
                self.restart_view(hwnd, None);
            }
        } else {
            open_file::open(path);
        }
    }

    pub unsafe fn update_rows(&self, hwnd: HWND) {
        let page = self.folder_layout(hwnd).page;
        self.view.borrow_mut().update_rows(self.show_hidden.get(), page);
        if self.has_visible_folder() {
            self.refresh_list(hwnd);
        }
    }

    pub unsafe fn on_list_click(&self, hwnd: HWND, button: WPARAM, point: LPARAM, double: bool) {
        if self.view.borrow_mut().address_error.take().is_some() {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        let _ = SetFocus(Some(hwnd));
        let layout = self.list_layout(hwnd);
        let x = point.0 as i16 as i32;
        let y = (point.0 >> 16) as i16 as i32;
        if let Some(column) = layout.header_column(x, y) {
            let mut view = self.view.borrow_mut();
            view.sort = view.sort.select_column(column);
            drop(view);
            self.update_rows(hwnd);
            self.last_click.take();
            return;
        }
        let (index, path, selected) = {
            let view = self.view.borrow();
            let Some(index) = layout.hit_row(x, y, view.scroll.top()) else {
                self.last_click.take();
                return;
            };
            let Some(entry) = view.row(index) else {
                self.last_click.take();
                return;
            };
            (index, view.selected_path(entry), view.selection.contains(&entry.name))
        };
        let name = path.file_name().unwrap_or_default().to_os_string();
        let action = mouse_selection(index, button);
        let single = action == SelectionAction::Select(index);
        if double && single && self.last_click.take().as_ref() == Some(&name) {
            self.view.borrow_mut().select_from_mouse(action);
            self.refresh_list(hwnd);
            self.open_focused(hwnd);
            return;
        }
        self.last_click.set(single.then_some(name));
        // 選択済みの行は, ボタンを離すまで複数選択を保ってドラッグできるようにする.
        let defer = selected && button.0 & 4 == 0;
        if !defer {
            self.view.borrow_mut().select_from_mouse(action);
            self.refresh_list(hwnd);
        }
        if self.view.borrow().selection.contains(path.file_name().unwrap_or_default()) {
            self.drag_press.replace(Some(DragPress { x, y, path, deferred_button: defer.then_some(button) }));
            SetCapture(hwnd);
        }
    }

    pub unsafe fn on_list_drag(&self, hwnd: HWND, point: LPARAM) {
        let x = point.0 as i16 as i32;
        let y = (point.0 >> 16) as i16 as i32;
        {
            let press = self.drag_press.borrow();
            let Some(press) = press.as_ref() else { return; };
            let dpi = self.dpi.get();
            if (x - press.x).abs() < GetSystemMetricsForDpi(SM_CXDRAG, dpi).max(1)
                && (y - press.y).abs() < GetSystemMetricsForDpi(SM_CYDRAG, dpi).max(1)
            {
                return;
            }
        }
        let Some(press) = self.drag_press.take() else { return; };
        self.last_click.take();
        let _ = ReleaseCapture();
        let paths = {
            let view = self.view.borrow();
            let Some(name) = press.path.file_name() else { return; };
            if press.path.parent() == Some(view.folder()) && view.selection.contains(name) {
                view.selected_paths()
            } else {
                Vec::new()
            }
        };
        drag_out::start(hwnd, paths);
    }

    pub unsafe fn finish_list_press(&self, hwnd: HWND, click: bool) {
        let Some(press) = self.drag_press.take() else { return; };
        if GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
        let Some(button) = press.deferred_button.filter(|_| click) else { return; };
        let mut view = self.view.borrow_mut();
        if press.path.parent() != Some(view.folder()) { return; }
        if let Some(index) = view.rows.iter().position(|row| Some(row.entry().name.as_os_str()) == press.path.file_name()) {
            let action = if button.0 & 8 != 0 { SelectionAction::Toggle(index) } else { SelectionAction::Select(index) };
            view.select_from_mouse(action);
            drop(view);
            self.refresh_list(hwnd);
        }
    }

    pub unsafe fn on_mouse_history(&self, hwnd: HWND, forward: bool) {
        self.navigate(hwnd, if forward { Move::Forward } else { Move::Back });
    }

    pub unsafe fn on_list_key(&self, hwnd: HWND, msg: &MSG) -> bool {
        let key = VIRTUAL_KEY(msg.wParam.0 as u16);
        let held = |key: VIRTUAL_KEY| GetKeyState(key.0 as i32) < 0;
        let ctrl = held(VK_CONTROL);
        let shift = held(VK_SHIFT);
        let alt = held(VK_MENU);
        if self.has_folder() && alt && !ctrl && !shift {
            let movement = match key {
                VK_UP => Move::Up,
                VK_LEFT => Move::Back,
                VK_RIGHT => Move::Forward,
                _ => return false,
            };
            self.navigate(hwnd, movement);
            return true;
        }
        if self.has_folder() && ctrl && !shift && !alt {
            match key {
                VK_S => {
                    let mut view = self.view.borrow_mut();
                    view.sort = view.sort.switch_column();
                    drop(view);
                    self.update_rows(hwnd);
                    return true;
                }
                VK_H => {
                    // キーを押したままにしても隠しファイルの表示を繰り返し切り替えない.
                    if msg.lParam.0 & (1 << 30) == 0 {
                        let show = !SHOW_HIDDEN.get();
                        SHOW_HIDDEN.set(show);
                        for pane_hwnd in pane_handles() {
                            if let Some(pane) = window_of(pane_hwnd) {
                                pane.show_hidden.set(show);
                                pane.view.borrow_mut().clear_revealed();
                                pane.update_rows(pane_hwnd);
                            }
                        }
                    }
                    return true;
                }
                _ => {}
            }
        }
        if alt {
            return false;
        }
        if self.has_folder() && key == VK_F5 && !ctrl && !shift {
            if msg.lParam.0 & (1 << 30) == 0 {
                self.view.borrow_mut().reread(hwnd, self.pane_id, false);
                self.refresh_list(hwnd);
            }
            return true;
        }
        if self.has_folder() && key == VK_N && ctrl && shift {
            if msg.lParam.0 & (1 << 30) == 0 {
                self.create_folder(hwnd);
            }
            return true;
        }
        if msg.hwnd == self.edit.get() {
            return match (key, ctrl, shift) {
                (VK_RETURN, false, false) => {
                    self.submit_address(hwnd);
                    true
                }
                (VK_TAB, false, false) => {
                    self.complete_address(hwnd);
                    true
                }
                (VK_ESCAPE, false, false) => {
                    self.cancel_address(hwnd);
                    true
                }
                _ => false,
            };
        }
        if msg.hwnd == self.filter_edit.get() {
            return match (key, ctrl, shift) {
                (VK_DOWN, false, false) => {
                    let _ = SetFocus(Some(hwnd));
                    if self.view.borrow().selection.is_empty() {
                        self.select_row(hwnd, SelectionAction::Home);
                    }
                    true
                }
                (VK_RETURN, false, false) => true,
                (VK_ESCAPE, false, false) => {
                    self.set_filter(hwnd, String::new());
                    true
                }
                _ => false,
            };
        }
        if let Some(action) = ClipboardCommand::from_key(
            msg.hwnd == hwnd && GetFocus() == hwnd, key.0, ctrl, shift, alt,
        ) {
            if msg.lParam.0 & (1 << 30) == 0 {
                self.clipboard_command(hwnd, action);
            }
            return true;
        }
        if key == VK_Z && ctrl && !shift {
            if msg.lParam.0 & (1 << 30) == 0 {
                self.undo_operation(hwnd);
            }
            return true;
        }
        if msg.hwnd == hwnd && GetFocus() == hwnd {
            let action: unsafe fn(&Self, HWND) = match (key, ctrl, shift) {
                (VK_APPS, false, false) | (VK_F10, false, true) => Self::context_key,
                (VK_F2, false, false) => Self::rename_selected,
                (VK_DELETE, false, false) => Self::recycle_items,
                (VK_DELETE, false, true) => return true,
                _ => return self.on_navigation_key(hwnd, key, ctrl, shift),
            };
            if msg.lParam.0 & (1 << 30) == 0 {
                action(self, hwnd);
            }
            return true;
        }
        self.on_navigation_key(hwnd, key, ctrl, shift)
    }

    unsafe fn on_navigation_key(&self, hwnd: HWND, key: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        if let Some(action) = selection_key(key, ctrl, shift) {
            self.select_row(hwnd, action);
            return true;
        }
        match (key, ctrl, shift) {
            (VK_BACK, false, false) => self.navigate(hwnd, Move::Backspace),
            (VK_ESCAPE, false, false) => self.set_filter(hwnd, String::new()),
            (VK_SPACE, false, _) => {}
            (VK_RETURN, false, false) => self.open_focused(hwnd),
            (VK_PRIOR, false, false) => self.on_scroll(hwnd, SB_PAGEUP),
            (VK_NEXT, false, false) => self.on_scroll(hwnd, SB_PAGEDOWN),
            _ => return false,
        }
        true
    }
}
