//! パス欄の操作と, 画面の処理から切り離した存在確認・補完.

use super::{diag, full_path, netprobe, open_file, paint, read_folder, window_of, util, within::within, Window};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use tana_core::address::{completion_names, completion_parts, normalize, normalize_candidates};
use tana_core::listing::{Attributes, ReadGeneration, ReadTicket};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, EM_SCROLLCARET, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_ADDRESS_READY: u32 = WM_APP + 6;

#[derive(Default)]
pub struct Address {
    reading: ReadGeneration,
    pending: Option<Receiver<Reply>>,
    completing: bool,
    candidates: Vec<PathBuf>,
    selected: usize,
}

pub(super) enum Target {
    Folder(PathBuf),
    File(PathBuf),
    Unavailable(String),
}

enum Reply {
    Completed(Vec<PathBuf>),
    Checked { path: String, result: Option<Target> },
}

impl Window {
    pub unsafe fn focus_address(&self) {
        let edit = self.edit.get();
        let _ = SetFocus(Some(edit));
        SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
    }

    pub unsafe fn cancel_address(&self, hwnd: HWND) {
        self.restore_address(hwnd);
        let _ = SetFocus(Some(hwnd));
    }

    pub unsafe fn restore_address(&self, hwnd: HWND) {
        self.address_changed(hwnd, false);
        let path = self.view.borrow().folder().to_path_buf();
        self.write_address(&path);
    }

    unsafe fn write_address(&self, path: &Path) {
        let edit = self.edit.get();
        if util::edit_text(edit) == path.as_os_str() {
            return;
        }
        let text = util::wide_os(path.as_os_str());
        self.writing_address.set(true);
        let _ = SetWindowTextW(edit, PCWSTR(text.as_ptr()));
        self.writing_address.set(false);
    }

    pub unsafe fn address_changed(&self, hwnd: HWND, lost_focus: bool) {
        if self.writing_address.get() {
            return;
        }
        {
            let mut address = self.address.borrow_mut();
            if !lost_focus || address.completing {
                address.reading.cancel();
                address.pending = None;
                address.completing = false;
            }
            address.candidates.clear();
        }
        let _ = ShowWindow(self.completions.get(), SW_HIDE);
        if !lost_focus && self.view.borrow_mut().address_error.take().is_some() {
            let _ = InvalidateRect(Some(hwnd), None, false);
            self.invalidate_split(hwnd);
        }
    }

    pub unsafe fn complete_address(&self, hwnd: HWND) {
        {
            let mut address = self.address.borrow_mut();
            if !address.candidates.is_empty() {
                address.selected = (address.selected + 1) % address.candidates.len();
                drop(address);
                self.apply_candidate(hwnd);
                return;
            }
            if address.pending.is_some() {
                return;
            }
        }
        let input = util::edit_text(self.edit.get()).to_string_lossy().into_owned();
        let Some(path) = normalize(&input, |name| std::env::var(name).ok()) else { return };
        let folder = self.address_base();
        let include_hidden = self.show_hidden.get();
        self.start_address_work(hwnd, true, move |ticket| {
            Reply::Completed(complete_dirs(&folder, &path, include_hidden, ticket))
        });
    }

    pub unsafe fn submit_address(&self, hwnd: HWND) {
        let input = util::edit_text(self.edit.get()).to_string_lossy().into_owned();
        let candidate = {
            let address = self.address.borrow();
            if address.pending.is_some() && !address.completing {
                return;
            }
            address.candidates.get(address.selected).cloned()
        };
        self.address_changed(hwnd, false);
        let paths = normalize_candidates(&input, |name| std::env::var(name).ok());
        if candidate.is_none() && paths.is_empty() {
            self.show_not_found(hwnd, input.trim());
            return;
        }
        let folder = self.address_base();
        self.start_address_work(hwnd, false, move |ticket| {
            let candidates = candidate.into_iter().chain(paths.iter().map(|path| folder.join(path)));
            let result = candidates
                .take_while(|_| !ticket.cancelled())
                .filter_map(|path| full_path(&path).ok())
                .find_map(|path| check_target(&path));
            Reply::Checked { path: paths.first().cloned().unwrap_or(input), result }
        });
        let _ = SetFocus(Some(hwnd));
    }

    unsafe fn address_base(&self) -> PathBuf {
        if !self.has_folder() {
            if let Some(left) = window_of(self.parent) {
                return left.view.borrow().folder().to_path_buf();
            }
        }
        self.view.borrow().folder().to_path_buf()
    }

    fn start_address_work(
        &self,
        hwnd: HWND,
        completing: bool,
        work: impl FnOnce(&ReadTicket) -> Reply + Send + 'static,
    ) {
        let mut address = self.address.borrow_mut();
        let ticket = address.reading.begin();
        let (send, receive) = mpsc::channel();
        let window = hwnd.0 as usize;
        let pane = self.pane_id;
        address.completing = completing;
        match std::thread::Builder::new().name("tana-address".into()).spawn(move || {
            let reply = work(&ticket);
            if !ticket.cancelled() && send.send(reply).is_ok() {
                let _ = unsafe {
                    PostMessageW(Some(HWND(window as *mut _)), WM_ADDRESS_READY,
                        WPARAM(ticket.number()), LPARAM(pane as isize))
                };
            }
        }) {
            Ok(_) => address.pending = Some(receive),
            Err(error) => {
                address.pending = None;
                diag::log(&format!("error: address: {error}"));
            }
        }
    }

    pub unsafe fn address_ready(&self, hwnd: HWND, generation: usize) {
        let reply = {
            let mut address = self.address.borrow_mut();
            if !address.reading.accepts(generation) {
                return;
            }
            let Some(reply) = address.pending.as_ref().and_then(|jobs| jobs.try_recv().ok()) else {
                return;
            };
            address.pending = None;
            address.completing = false;
            reply
        };
        match reply {
            Reply::Completed(candidates) if !candidates.is_empty() && GetFocus() == self.edit.get() => {
                {
                    let mut address = self.address.borrow_mut();
                    address.candidates = candidates;
                    address.selected = 0;
                }
                self.apply_candidate(hwnd);
            }
            Reply::Completed(_) => {}
            Reply::Checked { path, result: None } => {
                self.show_not_found(hwnd, &path);
                self.restore_failed_address_focus(hwnd);
            }
            Reply::Checked { result: Some(target), .. } => {
                match target {
                    Target::Folder(path) => self.visit_address(hwnd, &path, None),
                    Target::Unavailable(message) => {
                        self.view.borrow_mut().address_error = Some(message);
                        self.refresh_list(hwnd);
                        self.restore_failed_address_focus(hwnd);
                    }
                    Target::File(path) => {
                        if let (Some(folder), Some(name)) = (path.parent(), path.file_name()) {
                            self.visit_address(hwnd, folder, Some(name.to_os_string()));
                            open_file::open(path);
                        }
                    }
                }
            }
        }
    }

    unsafe fn restore_failed_address_focus(&self, hwnd: HWND) {
        if GetFocus() == hwnd {
            let edit = self.edit.get();
            let _ = SetFocus(Some(edit));
            let end = GetWindowTextLengthW(edit);
            SendMessageW(edit, EM_SETSEL, Some(WPARAM(end as usize)), Some(LPARAM(end as isize)));
            SendMessageW(edit, EM_SCROLLCARET, None, None);
        }
    }

    unsafe fn show_not_found(&self, hwnd: HWND, path: &str) {
        self.view.borrow_mut().address_error = Some(format!("Not found: {path}"));
        self.refresh_list(hwnd);
    }

    unsafe fn apply_candidate(&self, hwnd: HWND) {
        let path = {
            let address = self.address.borrow();
            address.candidates[address.selected].clone()
        };
        self.write_address(&path);
        let edit = self.edit.get();
        let end = GetWindowTextLengthW(edit);
        SendMessageW(edit, EM_SETSEL, Some(WPARAM(end as usize)), Some(LPARAM(end as isize)));
        SendMessageW(edit, EM_SCROLLCARET, None, None);
        self.layout_completions(hwnd);
        let _ = InvalidateRect(Some(self.completions.get()), None, false);
    }

    pub unsafe fn layout_completions(&self, hwnd: HWND) {
        let count = self.address.borrow().candidates.len();
        if count == 0 {
            return;
        }
        let dpi = self.dpi.get();
        let client = self.pane_client(hwnd);
        let bounds = paint::path_rect(self.pane_left(), client.right, dpi, !self.is_right());
        let height = paint::completion_row_height(dpi) * count as i32 + 2;
        let _ = SetWindowPos(self.completions.get(), Some(HWND_TOP), bounds.left, bounds.bottom,
            bounds.right - bounds.left, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }

    pub unsafe fn draw_address_cue(&self, edit: HWND) {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::Graphics::Gdi::*;
        if GetWindowTextLengthW(edit) != 0 {
            return;
        }
        let mut bounds = RECT::default();
        if GetClientRect(edit, &mut bounds).is_err() {
            return;
        }
        let hdc = GetDC(Some(edit));
        if !hdc.is_invalid() {
            let previous = SelectObject(hdc, self.font.get().into());
            SetBkMode(hdc, TRANSPARENT);
            paint::draw_text(hdc, "Type a path or pick a favorite", super::theme::pal().text_tertiary,
                bounds, DT_LEFT | DT_END_ELLIPSIS);
            SelectObject(hdc, previous);
            ReleaseDC(Some(edit), hdc);
        }
    }

    pub unsafe fn draw_completions(&self, item: &DRAWITEMSTRUCT) {
        let address = self.address.borrow();
        paint::completions(item.hDC, item.rcItem, self.font.get(), self.dpi.get(),
            &address.candidates, address.selected);
    }
}

pub(super) fn check_target(path: &Path) -> Option<Target> {
    if let Err(server) = netprobe::check(path) {
        return Some(Target::Unavailable(format!("Can't reach {server}")));
    }
    if let Err(error) = read_folder::ready_box(path) {
        return Some(Target::Unavailable(error.text()));
    }
    let probe = path.to_path_buf();
    match within(read_folder::IO_TIMEOUT, move || probe.metadata().ok()) {
        Some(Some(meta)) if meta.is_dir() => Some(Target::Folder(path.to_path_buf())),
        Some(Some(meta)) if meta.is_file() => Some(Target::File(path.to_path_buf())),
        Some(_) => None,
        None => Some(Target::Folder(path.to_path_buf())),
    }
}

// rustyfilesの rf-win/src/complete.rs より. 列挙は別スレッドで行い, 名前と属性だけを見る.
fn complete_dirs(folder: &Path, input: &str, include_hidden: bool, ticket: &ReadTicket) -> Vec<PathBuf> {
    let (dir, prefix) = completion_parts(input);
    let Ok(dir) = full_path(&folder.join(dir)) else { return Vec::new() };
    if netprobe::check(&dir).is_err() || read_folder::ready_box(&dir).is_err() {
        return Vec::new();
    }
    let ticket = ticket.clone();
    let prefix = prefix.to_owned();
    within(read_folder::IO_TIMEOUT, move || {
        let Ok(entries) = std::fs::read_dir(&dir) else { return Vec::new() };
        let entries = entries.take_while(|_| !ticket.cancelled()).flatten().filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            Some((entry.file_name(), Attributes::from_windows_bits(meta.file_attributes())))
        });
        completion_names(&prefix, include_hidden, entries).into_iter().map(|name| dir.join(name)).collect()
    }).unwrap_or_default()
}
