//! 一覧の右クリックとキーボードから開くWindows標準のメニュー.

mod extpin;
mod loader;
mod shell;
mod sta;

use super::{dark, log_open_result, open_window, util::wide_os, Window};
use loader::{Items, Reply};
pub(super) use loader::{log as log_menu, sample as sample_items};
use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use tana_core::context_menu::{own_items, Action, Target};
use tana_core::fileops::ClipboardCommand;
use tana_core::listing::SelectionAction;
use tana_core::placement::scale;
use windows::core::{Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_READY: u32 = WM_APP + 12;
pub const WM_INVOKE_FAILED: u32 = WM_APP + 13;
pub const TIMER: usize = 5;
const WAIT_LIMIT: Duration = Duration::from_millis(1500);
const OWN_BASE: u32 = 0x8000;

struct Popup(HMENU);

impl Popup {
    fn new() -> Result<Self> {
        unsafe { CreatePopupMenu().map(Self) }
    }

    fn append(&self, flags: MENU_ITEM_FLAGS, id: usize, label: &str) -> Result<()> {
        let label = wide_os(OsStr::new(label));
        unsafe { AppendMenuW(self.0, flags, id, PCWSTR(label.as_ptr())) }
    }

    fn append_windows(&self, items: &[shell::Item]) -> Result<()> {
        for item in items {
            match item {
                shell::Item::Separator => self.append(MF_SEPARATOR, 0, "")?,
                shell::Item::Command { label, id, state } => {
                    self.append(MF_STRING | shell_state(*state), *id as usize, label)?;
                }
                shell::Item::Submenu { label, items, state } => {
                    let submenu = Self::new()?;
                    submenu.append_windows(items)?;
                    self.append(MF_POPUP | MF_STRING | shell_state(*state), submenu.0.0 as usize, label)?;
                    // 子のメニューは親のDestroyMenuで解放される.
                    std::mem::forget(submenu);
                }
            }
        }
        Ok(())
    }
}

fn shell_state(state: MENU_ITEM_STATE) -> MENU_ITEM_FLAGS {
    MENU_ITEM_FLAGS((state & (MFS_DISABLED | MFS_CHECKED)).0)
}

impl Drop for Popup {
    fn drop(&mut self) {
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

pub(super) struct Pending {
    folder: PathBuf,
    paths: Vec<PathBuf>,
    target: Target,
    reply: mpsc::Receiver<Reply>,
    cancelled: Arc<AtomicBool>,
    released: Option<(POINT, Instant)>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancelled.store(true, Relaxed);
    }
}

impl Window {
    pub unsafe fn context_press(&self, hwnd: HWND, position: LPARAM) {
        self.cancel_context_menu(hwnd);
        let point = client_point(position);
        let layout = self.list_layout(hwnd);
        let mut view = self.view.borrow_mut();
        let Some(index) = layout.hit_row(point.x, point.y, view.scroll.top()) else { return };
        match view.row(index) {
            Some(row) if !view.selection.contains(&row.name) => {
                view.select_from_mouse(SelectionAction::Select(index));
            }
            Some(_) => {}
            None => view.clear_selection(),
        }
        drop(view);
        self.last_click.take();
        let _ = SetFocus(Some(hwnd));
        self.refresh_list(hwnd);
        self.prepare_context_menu(hwnd);
    }

    pub unsafe fn context_release(&self, hwnd: HWND, position: LPARAM) {
        let point = client_point(position);
        let layout = self.list_layout(hwnd);
        if layout.hit_row(point.x, point.y, 0).is_some() {
            self.open_context_menu(hwnd, point);
        } else {
            self.cancel_context_menu(hwnd);
        }
    }

    pub unsafe fn context_key(&self, hwnd: HWND) {
        self.cancel_context_menu(hwnd);
        let layout = self.list_layout(hwnd);
        if layout.rows_top >= layout.status_top || layout.list_right <= 0 {
            return;
        }
        let view = self.view.borrow();
        let first = view.rows.iter().position(|row| view.selection.contains(&row.entry().name));
        let offset = first.unwrap_or(view.scroll.top()).saturating_sub(view.scroll.top()).min(layout.page - 1);
        drop(view);
        self.prepare_context_menu(hwnd);
        self.open_context_menu(hwnd, POINT {
            x: (layout.left + scale(42, self.dpi.get())).min(layout.list_right - 1),
            y: (layout.rows_top + offset as i32 * layout.row_height + layout.row_height / 2)
                .min(layout.status_top - 1),
        });
    }

    fn prepare_context_menu(&self, hwnd: HWND) {
        let view = self.view.borrow();
        let folder = view.folder().to_path_buf();
        let paths = view.selected_paths();
        let target = match paths.len() {
            0 => Target::Background,
            1 if view.focused().is_some_and(|row| row.attributes.directory) => Target::Folder,
            1 => Target::File,
            _ => Target::Multiple,
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let reply = loader::load(hwnd, self.pane_id, folder.clone(), paths.clone(), cancelled.clone());
        self.context_menu.replace(Some(Pending { folder, paths, target, reply, cancelled, released: None }));
    }

    unsafe fn open_context_menu(&self, hwnd: HWND, mut point: POINT) {
        if !ClientToScreen(hwnd, &mut point).as_bool() {
            self.cancel_context_menu(hwnd);
            return;
        }
        if let Some(menu) = self.context_menu.borrow_mut().as_mut() {
            menu.released = Some((point, Instant::now()));
        }
        self.context_ready(hwnd);
    }

    pub unsafe fn cancel_context_menu(&self, hwnd: HWND) -> bool {
        let had_menu = self.context_menu.take().is_some();
        if had_menu {
            let _ = KillTimer(Some(hwnd), TIMER);
        }
        had_menu
    }

    pub unsafe fn context_ready(&self, hwnd: HWND) {
        let (point, reply, timeout, wait) = {
            let pending = self.context_menu.borrow();
            let Some(menu) = pending.as_ref() else { return };
            let Some((point, released)) = menu.released else { return };
            let now = Instant::now();
            let elapsed = now.duration_since(released);
            match menu.reply.try_recv() {
                Ok(reply) => {
                    let wait = reply.ready.saturating_duration_since(released);
                    (point, reply.items, wait >= WAIT_LIMIT, wait.min(WAIT_LIMIT))
                }
                Err(mpsc::TryRecvError::Disconnected) => (point, Items::Own, false, elapsed.min(WAIT_LIMIT)),
                Err(mpsc::TryRecvError::Empty) => {
                    if let Some(remaining) = WAIT_LIMIT.checked_sub(elapsed).filter(|time| !time.is_zero()) {
                        if SetTimer(Some(hwnd), TIMER, remaining.as_millis() as u32 + 1, None) != 0 {
                            return;
                        }
                    }
                    (point, Items::Own, true, elapsed.min(WAIT_LIMIT))
                }
            }
        };
        let Some(menu) = self.context_menu.take() else { return };
        let _ = KillTimer(Some(hwnd), TIMER);
        if GetFocus() != hwnd || !self.context_is_current(&menu) {
            return;
        }
        if timeout && !matches!(menu.target, Target::Background) {
            loader::log("menu: windows timeout".into());
            self.show_file_status(hwnd, "Windows items took too long".into());
        }
        let items = if timeout { Items::Own } else { reply };
        if let Err(error) = self.track_context_menu(hwnd, point, &menu, items, wait) {
            loader::log(format!("error: showing context menu: {error}"));
        }
    }

    fn context_is_current(&self, menu: &Pending) -> bool {
        let view = self.view.borrow();
        view.folder() == menu.folder && view.selected_paths() == menu.paths
    }

    unsafe fn track_context_menu(&self, hwnd: HWND, point: POINT, menu: &Pending, items: Items, wait: Duration) -> Result<()> {
        let popup = Popup::new()?;
        let actions = own_items(menu.target);
        let can_paste = matches!(&items, Items::Background { paste: true });
        for (index, &action) in actions.iter().enumerate() {
            let (name, hint) = action.text();
            let text = if hint.is_empty() { name.to_owned() } else { format!("{name}\t{hint}") };
            let flags = if matches!(action, Action::Paste) && !can_paste { MF_GRAYED } else { MF_ENABLED };
            popup.append(MF_STRING | flags, OWN_BASE as usize + index, &text)?;
        }
        let windows = if let Items::Windows(windows) = items {
            popup.append(MF_SEPARATOR, 0, "")?;
            popup.append_windows(&windows.items)?;
            Some(windows)
        } else {
            None
        };
        let own_names = actions.iter().map(|action| action.label()).collect::<Vec<_>>().join("|");
        let windows_names = windows.as_ref().map_or_else(String::new, |menu| {
            menu.items.iter().map(shell::Item::label).collect::<Vec<_>>().join("|")
        });
        dark::apply_menu();
        loader::log(format!("menu: own={own_names} windows={windows_names} wait={}ms", wait.as_millis()));
        let id = TrackPopupMenu(popup.0, TPM_RETURNCMD | TPM_RIGHTBUTTON, point.x, point.y, None, hwnd, None).0 as u32;
        if id == 0 || GetWindowLongPtrW(hwnd, GWLP_USERDATA) != self as *const Self as isize || !self.context_is_current(menu) {
            return Ok(());
        }
        if let Some(action) = id.checked_sub(OWN_BASE).and_then(|index| actions.get(index as usize)) {
            loader::log(format!("menu: pick {}", action.label()));
            self.pick_own(hwnd, *action, &menu.paths);
        } else if let Some(windows) = windows {
            if let Some(label) = windows.items.iter().find_map(|item| item.command_label(id)) {
                loader::log(format!("menu: pick {label}"));
                windows.invoke(id, point.x, point.y, hwnd.0 as usize, self.pane_id, self.visit.get());
            }
        }
        Ok(())
    }

    unsafe fn pick_own(&self, hwnd: HWND, action: Action, paths: &[PathBuf]) {
        match action {
            Action::Open => self.open_focused(hwnd),
            Action::OpenNewWindow => { log_open_result(open_window(paths[0].clone())); }
            Action::Copy => self.clipboard_command(hwnd, ClipboardCommand::Copy),
            Action::Cut => self.clipboard_command(hwnd, ClipboardCommand::Cut),
            Action::CopyPath => self.clipboard_command(hwnd, ClipboardCommand::CopyPaths),
            Action::Rename => self.rename_selected(hwnd),
            Action::Delete => self.recycle_items(hwnd),
            Action::Paste => self.clipboard_command(hwnd, ClipboardCommand::Paste),
            Action::NewFolder => self.create_folder(hwnd),
        }
    }
}

fn client_point(position: LPARAM) -> POINT {
    POINT { x: position.0 as i16 as i32, y: (position.0 >> 16) as i16 as i32 }
}
