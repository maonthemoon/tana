//! 一覧の名前に重ねるWindows標準のEDIT.

use super::{diag, fileops, folder_view::FolderView, ime_inline, paint, util, Window, WINDOWS};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use tana_core::fileops::{rename_selection, PathPair, RenameInput, RenameTrigger};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Controls::{EM_SETREADONLY, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetActiveWindow, GetAsyncKeyState, GetFocus, GetKeyState, SetFocus, VK_CONTROL,
    VK_LBUTTON, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_RENAME_CLICK: u32 = WM_APP + 11;

pub struct RenameEdit {
    handle: HWND,
    source: PathBuf,
    pending: Option<fileops::JobId>,
}

pub unsafe fn handle_outside_click(msg: &MSG) -> bool {
    if !matches!(msg.message,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
        | WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK | WM_XBUTTONDBLCLK
        | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN | WM_NCMBUTTONDOWN | WM_NCXBUTTONDOWN
    ) {
        return false;
    }
    let focus = GetFocus();
    if focus == msg.hwnd || focus.is_invalid() {
        return false;
    }
    let hwnd = GetAncestor(focus, GA_ROOT);
    if !WINDOWS.with_borrow(|windows| windows.contains(&hwnd)) {
        return false;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window;
    if ptr.is_null() {
        return false;
    }
    Rc::increment_strong_count(ptr);
    let window = Rc::from_raw(ptr);
    focus == window.rename_handle()
        && !window.rename_composing.get()
        && window.commit_outside_rename(hwnd)
}

impl Window {
    pub unsafe fn rename_selected(&self, hwnd: HWND) {
        let view = self.view.borrow();
        let Some(entry) = view.rows.iter().map(|row| row.entry())
            .find(|entry| view.selection.contains(&entry.name)) else { return };
        let path = view.selected_path(entry);
        let directory = entry.attributes.directory;
        drop(view);
        self.open_rename(hwnd, path, directory);
    }

    unsafe fn open_rename(&self, hwnd: HWND, source: PathBuf, directory: bool) {
        if self.rename_edit.borrow().is_some() {
            return;
        }
        let Some(name) = source.file_name() else { return };
        let range = rename_selection(&name.to_string_lossy(), directory);
        let text = util::wide_os(name);
        let instance = HINSTANCE(GetWindowLongPtrW(hwnd, GWLP_HINSTANCE) as *mut _);
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("EDIT"), PCWSTR(text.as_ptr()),
            WS_CHILD | WS_BORDER | WS_CLIPSIBLINGS | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0, 0, 0, 0, Some(hwnd), None, Some(instance), None,
        );
        let edit = match edit {
            Ok(edit) => edit,
            Err(error) => {
                self.rename_warning(hwnd, format!("Can't rename: {error}"));
                return;
            }
        };
        self.rename_composing.set(false);
        if !SetWindowSubclass(edit, Some(rename_ime), 0, std::ptr::from_ref(&self.rename_composing) as usize).as_bool() {
            let _ = DestroyWindow(edit);
            self.rename_warning(hwnd, "Can't rename: Cannot initialize the name field".into());
            return;
        }
        *self.rename_edit.borrow_mut() = Some(RenameEdit { handle: edit, source, pending: None });
        SendMessageW(edit, WM_SETFONT, Some(WPARAM(self.font.get().0 as usize)), None);
        self.refresh_list(hwnd);
        if GetActiveWindow() == hwnd {
            let _ = SetFocus(Some(edit));
        }
        SendMessageW(edit, EM_SETSEL, Some(WPARAM(range.start)), Some(LPARAM(range.end as isize)));
    }

    pub unsafe fn show_changed_name(&self, hwnd: HWND, path: &Path, edit: bool) {
        let Some(name) = path.file_name() else { return };
        let cleared = {
            let mut view = self.view.borrow_mut();
            let cleared = view.clear_filter_if_excluding(name);
            view.reread_select(hwnd, Some(name.to_os_string()));
            cleared
        };
        if cleared {
            self.sync_filter_edit(hwnd);
        }
        if edit {
            *self.pending_folder_edit.borrow_mut() = Some(path.to_owned());
        }
        self.refresh_list(hwnd);
    }

    pub fn rename_handle(&self) -> HWND {
        self.rename_edit.borrow().as_ref().map_or(HWND::default(), |edit| edit.handle)
    }

    pub fn rename_row(&self, view: &FolderView) -> Option<usize> {
        let edit = self.rename_edit.borrow();
        let source = &edit.as_ref()?.source;
        let name = source.file_name()?;
        view.rows.iter().position(|row| row.entry().name == name)
    }

    pub unsafe fn sync_rename(&self, hwnd: HWND, layout: &paint::Layout) {
        let edit = self.rename_handle();
        let view = self.view.borrow();
        if !edit.is_invalid() {
            if let Some(row) = self.rename_row(&view) {
                let rect = layout.rename_rect(row.saturating_sub(view.scroll.top()), self.dpi.get());
                drop(view);
                let _ = SetWindowPos(edit, Some(HWND_TOP), rect.left, rect.top,
                    rect.right - rect.left, (rect.bottom - rect.top).max(1),
                    SWP_NOACTIVATE | SWP_SHOWWINDOW);
            } else {
                drop(view);
                self.close_rename(hwnd);
            }
            return;
        }
        if view.is_reading() {
            return;
        }
        let path = self.pending_folder_edit.borrow_mut().take();
        let Some(path) = path else { return };
        if path.file_name().is_some_and(|name| view.rows.iter().any(|row| row.entry().name == name)) {
            drop(view);
            self.open_rename(hwnd, path, true);
        }
    }

    pub unsafe fn close_rename(&self, hwnd: HWND) {
        let edit = self.rename_edit.borrow_mut().take();
        if let Some(edit) = edit {
            if GetFocus() == edit.handle {
                let _ = SetFocus(Some(hwnd));
            }
            let _ = DestroyWindow(edit.handle);
        }
    }

    pub unsafe fn finish_rename(&self, hwnd: HWND, id: fileops::JobId, keep_edit: bool) {
        let handle = {
            let mut edit = self.rename_edit.borrow_mut();
            let Some(edit) = edit.as_mut().filter(|edit| edit.pending == Some(id)) else { return };
            edit.pending = None;
            edit.handle
        };
        if keep_edit {
            SendMessageW(handle, EM_SETREADONLY, Some(WPARAM(0)), None);
            if GetActiveWindow() == hwnd {
                let _ = SetFocus(Some(handle));
            }
        } else {
            self.close_rename(hwnd);
        }
    }

    pub unsafe fn rename_key(&self, hwnd: HWND, msg: &MSG) -> bool {
        let trigger = RenameTrigger::Key {
            key: msg.wParam.0 as u16,
            modified: [VK_CONTROL, VK_SHIFT, VK_MENU].iter().any(|key| GetKeyState(key.0 as i32) < 0),
            composing: self.rename_composing.get(),
        };
        if let Some(input) = RenameInput::from_trigger(trigger) {
            self.apply_rename(hwnd, input);
            return true;
        }
        false
    }

    pub unsafe fn commit_outside_rename(&self, hwnd: HWND) -> bool {
        RenameInput::from_trigger(RenameTrigger::OutsideClick)
            .is_some_and(|input| self.apply_rename(hwnd, input))
    }

    // 入力に誤りがあれば, 修正できるようにクリックを欄の外へ渡さない.
    unsafe fn apply_rename(&self, hwnd: HWND, input: RenameInput) -> bool {
        let (handle, source) = {
            let edit = self.rename_edit.borrow();
            let Some(edit) = edit.as_ref().filter(|edit| edit.pending.is_none()) else { return false };
            (edit.handle, edit.source.clone())
        };
        let Some(original) = source.file_name() else { return false };
        match input.new_name(original, &util::edit_text(handle)) {
            Ok(Some(name)) => {
                let id = fileops::next_id();
                let destination = source.with_file_name(name).into_os_string();
                self.rename_edit.borrow_mut().as_mut().unwrap().pending = Some(id);
                SendMessageW(handle, EM_SETREADONLY, Some(WPARAM(1)), None);
                self.rename_item(hwnd, id, PathPair { source: source.into_os_string(), destination });
            }
            Ok(None) => {
                self.close_rename(hwnd);
                self.refresh_list(hwnd);
            }
            Err(reason) => {
                self.rename_warning(hwnd, reason);
                return true;
            }
        }
        false
    }

    unsafe fn rename_warning(&self, hwnd: HWND, reason: String) {
        diag::log(&format!("rename: fail {reason}"));
        self.show_file_status(hwnd, reason);
    }
}

unsafe extern "system" fn rename_ime(
    hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, composing: usize,
) -> LRESULT {
    let composing = &*(composing as *const Cell<bool>);
    // 別アプリへクリックしたときは, 棚のメッセージループにマウス入力が届かない.
    let mouse_focus_loss = msg == WM_KILLFOCUS
        && [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
            .iter().any(|key| GetKeyState(key.0 as i32) < 0 || GetAsyncKeyState(key.0 as i32) < 0);
    match msg {
        WM_IME_STARTCOMPOSITION => composing.set(true),
        WM_IME_ENDCOMPOSITION => composing.set(false),
        WM_NCDESTROY => { let _ = RemoveWindowSubclass(hwnd, Some(rename_ime), id); }
        _ => {}
    }
    // 変換中の文字は欄の中に描く(F106).
    if let Some(result) = ime_inline::subclass_message(hwnd, msg, wp, lp) {
        return result;
    }
    let result = DefSubclassProc(hwnd, msg, wp, lp);
    if mouse_focus_loss {
        // IMEとEDITのフォーカス終了処理が済んでから入力欄を読む.
        if let Ok(parent) = GetParent(hwnd) {
            let _ = PostMessageW(Some(parent), WM_RENAME_CLICK, WPARAM(hwnd.0 as usize), LPARAM(0));
        }
    }
    result
}
