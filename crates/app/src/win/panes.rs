//! 右の欄の開閉, フォーカス, Favoritesから開く画面, 左右の転送.
use super::{diag, favorites, fileops, paint, pocket, window_of, FolderView, Window, WINDOWS, WINDOW_CLASS};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use tana_core::favorites::{display_name, Dropdown, DropdownKey};
use tana_core::fileops::Operation;
use tana_core::panes::{arrows, Arrows, RightContent};
use tana_core::placement::{expanded_window_rect, scale, Rect, SplitResize};
use windows::core::{w, PCWSTR, Result};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const HINT: &str = " · Ctrl+→ / ← copy · Shift move · Ctrl+P to Pocket · Ctrl+Tab tabs · Esc close";

#[derive(Clone, Copy)]
pub(super) struct Split {
    hwnd: HWND,
    resize: SplitResize,
    adjusting: bool,
}

#[derive(Default)]
pub(super) struct Chooser {
    list: Dropdown,
    top: usize,
    logged: Option<Vec<String>>,
}

struct SplitLayout {
    lane: RECT,
    right: RECT,
    folder_tab: RECT,
    pocket_tab: RECT,
    clear: RECT,
    close: RECT,
    send: RECT,
    take: RECT,
}

impl SplitLayout {
    fn new(client: RECT, left: i32, dpi: u32, pocket: bool) -> Self {
        let s = |px| scale(px, dpi);
        let bottom = (client.bottom - s(28)).max(0);
        let width = (client.right - left).max(0);
        let gap = s(64).min(width);
        let lane_left = left + (width - gap) / 2;
        let lane = RECT { left: lane_left, top: 0, right: lane_left + gap, bottom };
        let tabs_height = s(26).min(bottom);
        let right = RECT { left: lane.right, top: tabs_height, right: client.right, bottom };
        let close_left = right.left.max(right.right - s(30));
        let clear_left = if pocket { (close_left - s(48)).max(right.left) } else { close_left };
        let tab_left = (right.left + s(10)).min(clear_left);
        let tab_space = clear_left - tab_left;
        let folder_width = s(142).min(tab_space * 2 / 3);
        let pocket_left = (tab_left + folder_width + s(4)).min(clear_left);
        let tab = |left, right| RECT { left, top: s(4).min(tabs_height), right, bottom: tabs_height };
        let size = s(44);
        let spacing = s(22);
        let x = lane.left + (gap - size) / 2;
        let y = (bottom - 2 * size - spacing) / 2;
        let button = |top| RECT { left: x, top, right: x + size, bottom: top + size };
        Self {
            lane, right, folder_tab: tab(tab_left, tab_left + folder_width),
            pocket_tab: tab(pocket_left, (pocket_left + s(76)).min(clear_left)),
            clear: tab(clear_left, close_left),
            close: tab(close_left, right.right),
            send: button(y), take: button(y + size + spacing),
        }
    }
}

pub(super) unsafe fn pane_from_control(hwnd: HWND) -> Option<(HWND, Rc<Window>)> {
    if let Some(pane) = window_of(hwnd) {
        return Some((hwnd, pane));
    }
    let parent = GetAncestor(hwnd, GA_PARENT);
    window_of(parent).map(|pane| (parent, pane))
}

pub(super) unsafe fn pane_handles() -> Vec<HWND> {
    WINDOWS.with_borrow(|windows| windows.clone()).into_iter().flat_map(|hwnd| {
        [Some(hwnd), window_of(hwnd).map(|left| left.right_handle()).filter(|right| !right.is_invalid())]
            .into_iter().flatten()
    }).collect()
}

impl Window {
    pub(super) fn is_right(&self) -> bool {
        !self.parent.is_invalid()
    }

    pub(super) fn root(&self, hwnd: HWND) -> HWND {
        if self.is_right() { self.parent } else { hwnd }
    }

    pub(super) fn right_handle(&self) -> HWND {
        self.split.get().map_or(HWND::default(), |split| split.hwnd)
    }

    pub(super) fn has_folder(&self) -> bool {
        self.chooser.borrow().is_none()
    }

    pub(super) fn has_visible_folder(&self) -> bool {
        !self.pocket.get() && self.has_folder()
    }

    pub(super) unsafe fn pane_client(&self, hwnd: HWND) -> RECT {
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        if self.split.get().is_some() {
            client.right = SplitLayout::new(client, self.pane_left(), self.dpi.get(), false).lane.left;
        }
        client
    }

    pub(super) unsafe fn right_is_active(&self) -> bool {
        if self.is_right() {
            window_of(self.parent).is_some_and(|left| left.active_right.get())
        } else {
            self.active_right.get()
        }
    }

    pub(super) unsafe fn activate_pane(&self, hwnd: HWND) {
        let root = self.root(hwnd);
        let Some(left) = window_of(root) else { return };
        if left.active_right.replace(self.is_right()) == self.is_right() {
            return;
        }
        diag::log(if self.is_right() { "pane: focus right" } else { "pane: focus left" });
        self.update_title(hwnd);
        let _ = InvalidateRect(Some(root), None, false);
        let right = left.right_handle();
        if !right.is_invalid() {
            let _ = InvalidateRect(Some(right), None, false);
        }
    }

    pub(super) unsafe fn update_title(&self, hwnd: HWND) {
        let root = self.root(hwnd);
        let Some(left) = window_of(root) else { return };
        let right = window_of(left.right_handle());
        let pane = right.as_deref().filter(|right| left.active_right.get() && right.has_visible_folder()).unwrap_or(&left);
        let title = pane.view.borrow().title();
        let _ = SetWindowTextW(root, PCWSTR(title.as_ptr()));
    }

    pub(super) unsafe fn invalidate_split(&self, hwnd: HWND) {
        let root = self.root(hwnd);
        if self.is_right() || self.split.get().is_some() {
            let _ = InvalidateRect(Some(root), None, false);
        }
    }

    unsafe fn open_split(&self, hwnd: HWND) -> Result<()> {
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let right = Rc::new(Self::new(FolderView::new(Path::new(""), None), self.number, self.dpi.get(), false, hwnd));
        right.chooser.replace(Some(Chooser::default()));
        let child = CreateWindowExW(
            WINDOW_EX_STYLE(0), WINDOW_CLASS, w!(""),
            WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            0, 0, 0, 0, Some(hwnd), None, Some(instance), Some(std::ptr::from_ref(&right).cast()),
        )?;
        let mut bounds = RECT::default();
        let _ = GetWindowRect(hwnd, &mut bounds);
        self.split.set(Some(Split {
            hwnd: child, resize: SplitResize::new(rect(bounds)), adjusting: false,
        }));
        if let Err(error) = super::drag_drop::register(child, &right) {
            diag::log(&format!("error: registering right drop target: {error}"));
        } else {
            right.drop_registered.set(true);
        }

        diag::log("pane: open right");
        let _ = ShowWindow(child, SW_SHOWNA);
        self.expand_for_split(hwnd, bounds);
        self.layout(hwnd);
        self.refresh_list(hwnd);
        let _ = SetFocus(Some(child));
        favorites::reload();
        right.refresh_chooser(child);
        self.log_buttons(hwnd);
        Ok(())
    }

    unsafe fn expand_for_split(&self, hwnd: HWND, bounds: RECT) {
        if IsZoomed(hwnd).as_bool() {
            return;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut client = RECT::default();
        if !GetMonitorInfoW(monitor, &mut info).as_bool() || GetClientRect(hwnd, &mut client).is_err() {
            return;
        }
        let Some(expanded) = expanded_window_rect(rect(bounds), client.right, rect(info.rcWork), self.dpi.get()) else { return };
        self.begin_split_adjustment();
        let result = SetWindowPos(hwnd, None, expanded.left, expanded.top,
            expanded.right - expanded.left, expanded.bottom - expanded.top, SWP_NOZORDER | SWP_NOACTIVATE);
        self.end_split_adjustment(hwnd);
        if result.is_ok() {
            if let Some(mut split) = self.split.get() {
                split.resize.remember_expansion(rect(bounds));
                self.split.set(Some(split));
            }
        }
    }

    pub(super) fn begin_split_adjustment(&self) {
        if let Some(mut split) = self.split.get() {
            split.adjusting = true;
            self.split.set(Some(split));
        }
    }

    pub(super) unsafe fn end_split_adjustment(&self, hwnd: HWND) {
        self.note_split_size(hwnd);
        if let Some(mut split) = self.split.get() {
            split.adjusting = false;
            self.split.set(Some(split));
        }
    }

    pub(super) unsafe fn note_split_size(&self, hwnd: HWND) {
        if let Some(mut split) = self.split.get() {
            let mut bounds = RECT::default();
            if GetWindowRect(hwnd, &mut bounds).is_ok() {
                split.resize.resized(rect(bounds), split.adjusting);
                self.split.set(Some(split));
            }
        }
    }

    unsafe fn close_split(&self, hwnd: HWND) {
        let Some(split) = self.split.take() else { return };
        diag::log("pane: close right");
        let _ = SetFocus(Some(hwnd));
        let _ = DestroyWindow(split.hwnd);
        if let Some((width, height)) = split.resize.restore_size() {
            let _ = SetWindowPos(hwnd, None, 0, 0, width, height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        self.layout(hwnd);
        self.refresh_list(hwnd);
    }

    pub(super) unsafe fn layout_split(&self, hwnd: HWND) {
        let child = self.right_handle();
        let Some(right) = window_of(child) else { return };
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        let dpi = self.dpi.get();
        if right.dpi.replace(dpi) != dpi {
            right.update_font();
        }
        let area = SplitLayout::new(client, self.pane_left(), dpi, right.pocket.get()).right;
        let _ = MoveWindow(child, area.left, area.top, (area.right - area.left).max(0), area.bottom - area.top, true);
        right.layout(child);
        right.refresh_list(child);
    }

    unsafe fn set_pocket(&self, hwnd: HWND, pocket: bool) {
        if self.pocket.replace(pocket) == pocket {
            let _ = SetFocus(Some(hwnd));
            return;
        }
        let _ = SetFocus(Some(hwnd));
        self.cancel_context_menu(hwnd);
        if pocket {
            self.finish_list_press(hwnd, false);
            self.close_rename(hwnd);
            self.close_dropdown();
            self.address_changed(hwnd, false);
            for field in [self.edit.get(), self.filter_edit.get(), self.scrollbar.get()] {
                let _ = ShowWindow(field, SW_HIDE);
            }
            pocket::check();
            if let Some(left) = window_of(self.parent) {
                left.log_buttons(self.parent);
            }
        } else {
            self.pocket_view.borrow_mut().refreshed = None;
            self.layout(hwnd);
            let _ = ShowWindow(self.edit.get(), SW_SHOWNA);
            if !self.view.borrow().navigation.filter().is_empty() {
                let _ = ShowWindow(self.filter_edit.get(), SW_SHOWNA);
            }
        }
        self.refresh_list(hwnd);
        self.update_title(hwnd);
    }

    pub(super) unsafe fn pane_shortcut(&self, hwnd: HWND, msg: &MSG) -> bool {
        let key = VIRTUAL_KEY(msg.wParam.0 as u16);
        let held = |key: VIRTUAL_KEY| GetKeyState(key.0 as i32) < 0;
        if held(VK_MENU) {
            return false;
        }
        let (ctrl, shift) = (held(VK_CONTROL), held(VK_SHIFT));
        let repeat = msg.lParam.0 & (1 << 30) != 0;
        let list = msg.hwnd == hwnd;
        let root = self.root(hwnd);
        let Some(left) = window_of(root) else { return false };
        let right_hwnd = left.right_handle();
        match (key, ctrl, shift) {
            (VK_P, true, false) if list && (self.has_visible_folder() || self.pocket.get()) => {
                if !repeat {
                    self.add_selection_to_pocket(hwnd);
                }
                true
            }
            (VK_V, true, true) if list && (self.has_visible_folder() || self.pocket.get()) => {
                if !repeat {
                    if self.pocket.get() {
                        left.paste_from_pocket_for(self, hwnd, None, Operation::Copy);
                    } else {
                        self.paste_from_pocket(hwnd, None, Operation::Copy);
                    }
                }
                true
            }
            (VK_TAB, false, false) if list => {
                if !repeat {
                    if right_hwnd.is_invalid() {
                        if let Err(error) = left.open_split(root) {
                            diag::log(&format!("error: opening right pane: {error}"));
                        }
                    } else {
                        let _ = SetFocus(Some(if self.is_right() { root } else { right_hwnd }));
                    }
                }
                true
            }
            (VK_TAB, true, false) if !right_hwnd.is_invalid() => {
                if !repeat {
                    if let Some(right) = window_of(right_hwnd) {
                        right.set_pocket(right_hwnd, !right.pocket.get());
                    }
                }
                true
            }
            (VK_ESCAPE, false, false) if list && !right_hwnd.is_invalid()
                && (self.pocket.get() || self.view.borrow().navigation.filter().is_empty()) => {
                if !repeat {
                    left.close_split(root);
                }
                true
            }
            (VK_LEFT | VK_RIGHT, true, _) if !right_hwnd.is_invalid() && list => {
                if !repeat {
                    left.transfer(root, key == VK_RIGHT, shift);
                }
                true
            }
            (VK_UP | VK_DOWN | VK_RETURN, false, false) if list && !self.pocket.get() && !self.has_folder() => {
                self.chooser_key(hwnd, key);
                true
            }
            _ => false,
        }
    }

    fn transfer_arrows(&self, right: &Self) -> Arrows {
        let left_view = self.view.borrow();
        let right_view = right.view.borrow();
        let right_path = right_view.folder().to_string_lossy();
        let (content, selected) = if right.pocket.get() {
            (RightContent::Pocket, right.pocket_view.borrow().selection.len())
        } else if right.has_visible_folder() {
            (RightContent::Folder(&right_path), right_view.selection.len())
        } else {
            (RightContent::ChooseFolder, 0)
        };
        arrows(&left_view.folder().to_string_lossy(), content, left_view.selection.len(), selected, pocket::count())
    }

    unsafe fn transfer(&self, hwnd: HWND, send_right: bool, moving: bool) {
        let right_hwnd = self.right_handle();
        let Some(right) = window_of(right_hwnd) else { return };
        let operation = if moving { Operation::Move } else { Operation::Copy };
        // 元に戻す記録は, 押したときにフォーカスのあった欄のものにする(F108). 帯のボタンを押してもフォーカスは動かない.
        let (owner, owner_hwnd) = if GetFocus() == right_hwnd { (right.as_ref(), right_hwnd) } else { (self, hwnd) };
        if right.pocket.get() {
            if send_right {
                self.add_selection_to_pocket(hwnd);
            } else {
                self.paste_from_pocket_for(owner, owner_hwnd, Some(&right.pocket_view.borrow().selection), operation);
            }
            return;
        }
        let arrows = self.transfer_arrows(&right);
        let enabled = if send_right { arrows.send } else { arrows.take };
        if !enabled {
            return;
        }
        let (source, destination) = if send_right { (self, right.as_ref()) } else { (right.as_ref(), self) };
        let sources = source.view.borrow().selected_paths();
        let destination = destination.view.borrow().folder().to_path_buf();
        let direction = if send_right { "right" } else { "left" };
        let verb = if moving { "move" } else { "copy" };
        diag::log(&format!("pane: send {direction} {} {verb}", sources.len()));
        owner.queue_pane_transfer(owner_hwnd, fileops::Job { sources, destination, operation });
    }

    pub(super) unsafe fn split_click(&self, hwnd: HWND, x: i32, y: i32) -> bool {
        if self.is_right() && !self.has_folder() {
            let _ = SetFocus(Some(hwnd));
            let area = self.chooser_bounds(hwnd);
            let path = self.chooser.borrow().as_ref().and_then(|chooser| {
                if !contains(area, x, y) {
                    return None;
                }
                let visible = paint::dropdown_fit(area.bottom - area.top, self.dpi.get());
                let rows = chooser.list.rows();
                let index = paint::dropdown_hit(y - area.top, self.dpi.get(), chooser.top, visible, rows.len())?;
                Some(rows[index].clone())
            });
            if let Some(path) = path {
                self.visit_address(hwnd, Path::new(&path), None);
            }
            return true;
        }
        let child = self.right_handle();
        let Some(right) = window_of(child) else { return false };
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        let area = SplitLayout::new(client, self.pane_left(), self.dpi.get(), right.pocket.get());
        if contains(area.close, x, y) {
            self.close_split(hwnd);
        } else if contains(area.folder_tab, x, y) {
            right.set_pocket(child, false);
        } else if contains(area.pocket_tab, x, y) {
            right.set_pocket(child, true);
        } else if contains(area.clear, x, y) {
            right.clear_pocket(child);
        } else if contains(area.lane, x, y) {
            let moving = GetKeyState(VK_SHIFT.0 as i32) < 0;
            if contains(area.send, x, y) {
                self.transfer(hwnd, true, moving);
            } else if contains(area.take, x, y) {
                self.transfer(hwnd, false, moving);
            }
        } else {
            return x >= area.lane.left;
        }
        true
    }

    pub(super) unsafe fn wheel_at(&self, hwnd: HWND, position: LPARAM, delta: i16) {
        let mut point = POINT { x: position.0 as i16 as i32, y: (position.0 >> 16) as i16 as i32 };
        let root = self.root(hwnd);
        let Some(left) = window_of(root) else { return };
        if ScreenToClient(root, &mut point).as_bool() {
            let child = left.right_handle();
            if let Some(right) = window_of(child) {
                let mut client = RECT::default();
                let _ = GetClientRect(root, &mut client);
                let layout = SplitLayout::new(client, left.pane_left(), left.dpi.get(), right.pocket.get());
                if contains(layout.right, point.x, point.y) {
                    if right.has_visible_folder() || right.pocket.get() {
                        right.on_wheel(child, delta);
                    }
                    return;
                }
                if point.x >= layout.lane.left {
                    return;
                }
            }
        }
        left.on_wheel(root, delta);
    }

    pub(super) unsafe fn refresh_chooser(&self, hwnd: HWND) {
        let mut favorites = favorites::current();
        let changed = {
            let mut state = self.chooser.borrow_mut();
            let Some(chooser) = state.as_mut() else { return };
            let selected = chooser.list.selected();
            chooser.list.refresh(&favorites, None);
            if chooser.list.selected().is_none() {
                chooser.list.key(&mut favorites, DropdownKey::Down, None);
            }
            let rows = chooser.list.rows();
            let rows_changed = chooser.logged.as_deref() != Some(rows);
            if rows_changed {
                let names: Vec<_> = rows.iter().map(|path| display_name(path)).collect();
                diag::log(&format!("favs: show right {}", names.join("|")));
                chooser.logged = Some(rows.to_vec());
            }
            rows_changed || selected != chooser.list.selected()
        };
        self.reveal_chooser_row(hwnd, changed);
    }

    unsafe fn chooser_key(&self, hwnd: HWND, key: VIRTUAL_KEY) {
        let mut favorites = favorites::current();
        let (path, changed) = {
            let mut state = self.chooser.borrow_mut();
            let Some(chooser) = state.as_mut() else { return };
            let selected = chooser.list.selected();
            match key {
                VK_UP if chooser.list.selected().is_some_and(|index| index > 0) => {
                    chooser.list.key(&mut favorites, DropdownKey::Up, None);
                }
                VK_DOWN => { chooser.list.key(&mut favorites, DropdownKey::Down, None); }
                VK_RETURN => {}
                _ => return,
            }
            (chooser.list.selected_path().filter(|_| key == VK_RETURN).map(PathBuf::from),
                selected != chooser.list.selected())
        };
        if let Some(path) = path {
            self.visit_address(hwnd, &path, None);
        } else {
            self.reveal_chooser_row(hwnd, changed);
        }
    }

    unsafe fn reveal_chooser_row(&self, hwnd: HWND, changed: bool) {
        let area = self.chooser_bounds(hwnd);
        let visible = paint::dropdown_fit(area.bottom - area.top, self.dpi.get());
        if let Some(chooser) = self.chooser.borrow_mut().as_mut() {
            let old_top = chooser.top;
            if let Some(index) = chooser.list.selected() {
                chooser.top = chooser.top.clamp((index + 1).saturating_sub(visible), index);
            } else {
                chooser.top = 0;
            }
            if (changed || chooser.top != old_top) && !self.pocket.get() {
                let _ = InvalidateRect(Some(hwnd), Some(&area), false);
            }
        }
    }

    pub(super) unsafe fn chooser_bounds(&self, hwnd: HWND) -> RECT {
        let mut client = self.pane_client(hwnd);
        client.top = scale(38, self.dpi.get()).min(client.bottom);
        client
    }

    pub(super) unsafe fn draw_right_content(&self, hwnd: HWND, hdc: HDC) {
        let dpi = self.dpi.get();
        if let Some(chooser) = self.chooser.borrow().as_ref() {
            let area = self.chooser_bounds(hwnd);
            paint::favorite_rows(hdc, area, self.font.get(), dpi, &paint::DropdownPaint {
                rows: chooser.list.rows(), top: chooser.top,
                visible: paint::dropdown_fit(area.bottom - area.top, dpi),
                selected: chooser.list.selected(),
            }, true);
        }
    }

    pub(super) unsafe fn draw_split(&self, hdc: HDC, client: RECT) {
        let Some(right) = window_of(self.right_handle()) else { return };
        let dpi = self.dpi.get();
        let layout = SplitLayout::new(client, self.pane_left(), dpi, right.pocket.get());
        let enabled = self.transfer_arrows(&right);
        paint::draw_lane(hdc, layout.lane, layout.send, layout.take, enabled, dpi);
        let name = if right.has_folder() {
            let view = right.view.borrow();
            display_name(&view.folder().to_string_lossy())
        } else {
            "Choose a folder".into()
        };
        paint::draw_tabs(hdc, [layout.folder_tab, layout.pocket_tab, layout.clear, layout.close],
            &name, right.pocket.get(), pocket::count(), dpi);
    }

    pub(super) unsafe fn status_line(&self) -> String {
        if let Some(right) = window_of(self.right_handle()) {
            let pane = if self.active_right.get() { right.as_ref() } else { self };
            let view = pane.view.borrow();
            let status = if pane.pocket.get() {
                view.file_status.as_ref().map(|(text, _)| text.clone()).unwrap_or_else(|| {
                    let count = pocket::count();
                    let selected = pane.pocket_view.borrow().selection.len();
                    if selected == 0 { format!("{count} items") } else { format!("{count} items · {selected} selected") }
                })
            } else {
                view.status()
            };
            format!("{status}{HINT}")
        } else {
            self.view.borrow().status()
        }
    }

    unsafe fn log_buttons(&self, hwnd: HWND) {
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        let in_pocket = window_of(self.right_handle()).is_some_and(|right| right.pocket.get());
        let layout = SplitLayout::new(client, self.pane_left(), self.dpi.get(), in_pocket);
        let mut offset = POINT::default();
        if ClientToScreen(hwnd, &mut offset).as_bool() {
            let bounds = |r: RECT| format!("{},{},{},{}", r.left + offset.x, r.top + offset.y, r.right + offset.x, r.bottom + offset.y);
            let clear = if in_pocket { format!(" clear={}", bounds(layout.clear)) } else { String::new() };
            diag::log(&format!("pane: buttons send={} take={}{clear}", bounds(layout.send), bounds(layout.take)));
        }
    }
}

fn contains(rect: RECT, x: i32, y: i32) -> bool {
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

fn rect(bounds: RECT) -> Rect {
    Rect { left: bounds.left, top: bounds.top, right: bounds.right, bottom: bounds.bottom }
}
