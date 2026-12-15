//! プロセス全体のポケットと, 各窓のポケットの選択. パスの確認はトレイの窓へ結果を返す.

use super::{clipboard, diag, favorites, fileops, icons, netprobe, open_file, window_of, within, Window, WINDOWS};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;
use tana_core::fileops::{Operation, PathPair};
use tana_core::listing::{ScrollPosition, Selection, SelectionAction};
use tana_core::messages;
use tana_core::pocket::{AddResult, Pocket, PocketItem, RowsSnapshot};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_POCKET_READY: u32 = WM_APP + 16;

#[derive(Default)]
struct State {
    pocket: Pocket,
    jobs: Option<Sender<Job>>,
    replies: Option<Receiver<Reply>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

#[derive(Default)]
pub(super) struct View {
    pub selection: Selection,
    pub scroll: ScrollPosition,
    pub wheel_remainder: i32,
    pub refreshed: Option<(RowsSnapshot, i32, i32, u32)>,
    pub logged: Option<RowsSnapshot>,
}

struct Paste {
    hwnd: usize,
    pane: usize,
    visit: usize,
    destination: PathBuf,
    operation: Operation,
    selected: Option<HashSet<u64>>,
}

enum Job {
    Check(Vec<(u64, OsString)>, Option<Paste>),
    Import(Vec<PathBuf>),
}

enum Reply {
    Checked {
        answers: HashMap<u64, bool>,
        paste: Option<Paste>,
    },
    Imported(Vec<(OsString, bool)>),
}

pub fn start(tray: HWND) -> io::Result<()> {
    let (jobs, work) = mpsc::channel();
    let (send, replies) = mpsc::channel();
    let tray = tray.0 as usize;
    std::thread::Builder::new().name("tana-pocket".into()).spawn(move || {
        for job in work {
            let reply = match job {
                Job::Check(items, paste) => {
                    let mut answers = HashMap::new();
                    for (revision, path) in items {
                        match probe(PathBuf::from(&path)) {
                            Probe::Found(_) => {
                                answers.insert(revision, false);
                            }
                            Probe::Missing => { answers.insert(revision, true); }
                            Probe::Unknown => {}
                        }
                        diag::log(&format!("pocket: check complete {}", Path::new(&path).display()));
                    }
                    Reply::Checked { answers, paste }
                }
                Job::Import(paths) => Reply::Imported(paths.into_iter().filter_map(|path| {
                    let path = super::full_path(&path).unwrap_or(path);
                    match probe(path.clone()) {
                        Probe::Found(folder) => Some((path.into_os_string(), folder)),
                        _ => {
                            diag::log(&format!("pocket: skip {}", path.display()));
                            None
                        }
                    }
                }).collect()),
            };
            if send.send(reply).is_err() {
                break;
            }
            let _ = unsafe {
                PostMessageW(Some(HWND(tray as *mut _)), WM_POCKET_READY, WPARAM(0), LPARAM(0))
            };
        }
    })?;
    STATE.with_borrow_mut(|state| {
        state.jobs = Some(jobs);
        state.replies = Some(replies);
    });
    Ok(())
}

enum Probe {
    Found(bool),
    Missing,
    Unknown,
}

fn probe(path: PathBuf) -> Probe {
    let Ok(network) = netprobe::check(&path) else { return Probe::Unknown };
    let result = if network {
        within::within(Duration::from_secs(2), move || path.metadata())
    } else {
        Some(path.metadata())
    };
    match result {
        Some(Ok(metadata)) => Probe::Found(metadata.is_dir()),
        Some(Err(error)) if error.kind() == io::ErrorKind::NotFound => Probe::Missing,
        _ => Probe::Unknown,
    }
}

fn submit(job: Job) {
    STATE.with_borrow(|state| {
        if let Some(jobs) = &state.jobs {
            let _ = jobs.send(job);
        }
    });
}

pub(super) fn with_items<T>(read: impl FnOnce(&[PocketItem]) -> T) -> T {
    STATE.with_borrow(|state| read(state.pocket.items()))
}

pub(super) fn count() -> usize {
    with_items(|items| items.len())
}

fn check_items(paste: Option<Paste>) {
    let items = if paste.as_ref().and_then(|paste| paste.selected.as_ref()).is_some_and(HashSet::is_empty) {
        Vec::new()
    } else {
        with_items(|items| items.iter().map(|item| (item.revision, item.path.clone())).collect())
    };
    if !items.is_empty() || paste.is_some() {
        submit(Job::Check(items, paste));
    }
}

pub fn check() {
    check_items(None);
}

pub fn import(paths: Vec<PathBuf>) {
    submit(Job::Import(paths));
}

unsafe fn redraw(count_changed: bool) {
    let roots = WINDOWS.with_borrow(|windows| windows.clone());
    for root in roots {
        if let Some(left) = window_of(root) {
            let hwnd = left.right_handle();
            if let Some(right) = window_of(hwnd) {
                with_items(|items| {
                    let paths: HashSet<_> = items.iter().map(|item| item.path.as_os_str()).collect();
                    right.pocket_view.borrow_mut().selection.retain(|path| paths.contains(path));
                });
                if right.pocket.get() {
                    right.refresh_list(hwnd);
                } else if count_changed {
                    right.invalidate_split(hwnd);
                }
            }
        }
    }
}

unsafe fn add(items: Vec<(OsString, bool)>) -> (AddResult, usize, Vec<String>) {
    let (result, total, names) = STATE.with_borrow_mut(|state| {
        let result = state.pocket.add(items);
        let total = state.pocket.len();
        let names = state.pocket.items()[total - result.added..].iter().map(PocketItem::name).collect();
        (result, total, names)
    });
    if result.added != 0 || result.already != 0 {
        diag::log(&format!("pocket: add {} dup={} total={total}", result.added, result.already));
        if result.added > 0 {
            redraw(true);
        }
        check();
    }
    (result, total, names)
}

unsafe fn status(root: HWND, text: String) {
    let Some(left) = window_of(root) else { return };
    let right = left.right_handle();
    if let Some(window) = window_of(right).filter(|_| left.active_right.get()) {
        window.show_file_status(right, text);
    } else {
        left.show_file_status(root, text);
    }
}

pub unsafe fn receive() {
    let replies = STATE.with_borrow(|state| {
        state.replies.as_ref().map(|replies| replies.try_iter().collect::<Vec<_>>()).unwrap_or_default()
    });
    for reply in replies {
        match reply {
            Reply::Checked { answers, paste } => {
                let changed = STATE.with_borrow_mut(|state| state.pocket.record_checks(&answers));
                if !changed.is_empty() {
                    for (path, missing) in changed {
                        diag::log(&format!("pocket: missing {} {}", Path::new(&path).display(), u8::from(missing)));
                    }
                    redraw(false);
                }
                if let Some(paste) = paste {
                    paste.finish(&answers);
                }
            }
            Reply::Imported(items) => {
                let (result, total, names) = add(items);
                if let Some(root) = WINDOWS.with_borrow(|windows| windows.last().copied()) {
                    if let Some(text) = messages::pocket_added(&result, total) {
                        status(root, text);
                    }
                    diag::log("pocket: notice band");
                } else if !names.is_empty() {
                    favorites::pocket_notice(result, total, names);
                }
            }
        }
    }
}

pub(super) unsafe fn notice(lang: tana_core::i18n::Lang, result: AddResult, total: usize, names: &[String]) {
    if let Some(root) = WINDOWS.with_borrow(|windows| windows.last().copied()) {
        if let Some(text) = messages::pocket_added(&result, total) {
            status(root, text);
        }
        diag::log("pocket: notice band");
    } else {
        super::file_ui::show_pocket_notice(lang, names);
    }
}

pub unsafe fn moved(moved: &[PathPair], merged: &[PathPair]) {
    if moved.is_empty() && merged.is_empty() {
        return;
    }
    let (changed, count_changed) = STATE.with_borrow_mut(|state| {
        let before = state.pocket.len();
        let changed = state.pocket.apply_transfer_moves(moved, merged);
        (changed, before != state.pocket.len())
    });
    if !changed.is_empty() {
        for pair in changed {
            diag::log(&format!("pocket: moved {} -> {}", Path::new(&pair.source).display(), Path::new(&pair.destination).display()));
        }
        redraw(count_changed);
        check();
    }
}

impl Paste {
    unsafe fn finish(self, answers: &HashMap<u64, bool>) {
        let hwnd = HWND(self.hwnd as *mut _);
        let Some(window) = window_of(hwnd).filter(|window| {
            window.pane_id == self.pane && window.visit.get() == self.visit
        }) else { return };
        let sources: Vec<_> = STATE.with_borrow(|state| {
            state.pocket.checked_paste_targets(answers, self.selected.as_ref())
                .into_iter().map(PathBuf::from).collect()
        });
        if sources.is_empty() {
            status(window.root(hwnd), messages::nothing_to_paste());
            return;
        }
        let verb = if self.operation == Operation::Move { "move" } else { "copy" };
        diag::log(&format!("pocket: paste {} {verb} -> {}", sources.len(), self.destination.display()));
        window.queue_pocket_transfer(hwnd, fileops::Job { sources, destination: self.destination, operation: self.operation });
    }
}

impl Window {
    pub(super) fn pocket_icons_changed(&self, page: usize, loaded: &[icons::Kind]) -> bool {
        let top = self.pocket_view.borrow().scroll.top();
        with_items(|items| items.iter().skip(top).take(page + 1).any(|item| {
            let kind = if item.folder { icons::Kind::Folder } else { icons::Kind::file(&item.path) };
            loaded.contains(&kind)
        }))
    }

    pub(super) unsafe fn add_selection_to_pocket(&self, hwnd: HWND) {
        let items: Vec<_> = if self.pocket.get() {
            let view = self.pocket_view.borrow();
            with_items(|items| items.iter().filter(|item| view.selection.contains(&item.path))
                .map(|item| (item.path.clone(), item.folder)).collect())
        } else {
            let view = self.view.borrow();
            view.rows.iter().map(|row| row.entry())
                .filter(|entry| view.selection.contains(&entry.name))
                .map(|entry| (view.selected_path(entry).into_os_string(), entry.attributes.directory))
                .collect()
        };
        if items.is_empty() {
            return;
        }
        let (result, total, _) = add(items);
        if let Some(text) = messages::pocket_added(&result, total) {
            status(self.root(hwnd), text);
        }
    }

    pub(super) fn paste_from_pocket(&self, hwnd: HWND, selected: Option<&Selection>, operation: Operation) {
        self.paste_from_pocket_for(self, hwnd, selected, operation);
    }

    /// ポケットの中身を`self`のフォルダーへ貼る. 元に戻す記録と結果の知らせは`owner`(押したときにフォーカスのあった欄)のものにする(F108).
    pub(super) fn paste_from_pocket_for(&self, owner: &Self, owner_hwnd: HWND, selected: Option<&Selection>, operation: Operation) {
        let selected = selected.map(|selection| with_items(|items| items.iter()
            .filter(|item| selection.contains(&item.path)).map(|item| item.revision).collect()));
        check_items(Some(Paste {
            hwnd: owner_hwnd.0 as usize, pane: owner.pane_id, visit: owner.visit.get(),
            destination: self.view.borrow().folder().to_path_buf(), operation, selected,
        }));
    }

    pub(super) unsafe fn clear_pocket(&self, hwnd: HWND) {
        let count_changed = STATE.with_borrow_mut(|state| {
            let had_items = !state.pocket.is_empty();
            state.pocket.clear();
            had_items
        });
        diag::log("pocket: clear");
        if count_changed {
            redraw(true);
        }
        status(self.root(hwnd), messages::pocket_cleared());
    }

    unsafe fn remove_pocket_selection(&self, hwnd: HWND) {
        let removed = STATE.with_borrow_mut(|state| {
            let view = self.pocket_view.borrow();
            let indices: Vec<_> = state.pocket.items().iter().enumerate()
                .filter_map(|(i, item)| view.selection.contains(&item.path).then_some(i))
                .collect();
            state.pocket.remove(&indices)
        });
        if removed > 0 {
            diag::log(&format!("pocket: remove {removed} total={}", count()));
            redraw(true);
            status(self.root(hwnd), messages::pocket_removed(removed));
        }
    }

    pub(super) unsafe fn select_pocket_row(&self, hwnd: HWND, action: SelectionAction) {
        let page = self.list_layout(hwnd).page;
        with_items(|items| {
            let mut view = self.pocket_view.borrow_mut();
            view.selection.apply_by(items, |item| &item.path, action);
            if let Some(index) = view.selection.focused()
                .and_then(|path| items.iter().position(|item| item.path == path))
            {
                view.scroll.reveal(index, items.len(), page);
            }
        });
        self.refresh_list(hwnd);
    }

    pub(super) unsafe fn pocket_click(&self, hwnd: HWND, button: WPARAM, x: i32, y: i32) {
        let _ = SetFocus(Some(hwnd));
        let top = self.pocket_view.borrow().scroll.top();
        if let Some(index) = self.list_layout(hwnd).hit_row(x, y, top) {
            self.select_pocket_row(hwnd, super::list_input::mouse_selection(index, button));
        }
    }

    pub(super) unsafe fn pocket_key(&self, hwnd: HWND, msg: &MSG) -> bool {
        if msg.hwnd != hwnd || GetKeyState(VK_MENU.0 as i32) < 0 {
            return false;
        }
        let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
        let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
        let key = VIRTUAL_KEY(msg.wParam.0 as u16);
        if let Some(action) = super::list_input::selection_key(key, ctrl, shift) {
            self.select_pocket_row(hwnd, action);
            return true;
        }
        match (key, ctrl, shift) {
            (VK_PRIOR, false, false) => self.on_scroll(hwnd, SB_PAGEUP),
            (VK_NEXT, false, false) => self.on_scroll(hwnd, SB_PAGEDOWN),
            (VK_DELETE, false, false) => {
                if msg.lParam.0 & (1 << 30) == 0 {
                    self.remove_pocket_selection(hwnd);
                }
            }
            (VK_RETURN, false, false) => {
                if msg.lParam.0 & (1 << 30) == 0 {
                    self.open_pocket_selection(hwnd);
                }
            }
            (VK_C, true, false) => {
                let view = self.pocket_view.borrow();
                let paths: Vec<_> = with_items(|items| items.iter().filter(|item| view.selection.contains(&item.path))
                    .map(|item| PathBuf::from(&item.path)).collect());
                drop(view);
                if !paths.is_empty() && msg.lParam.0 & (1 << 30) == 0 {
                    self.request_clipboard(hwnd, clipboard::Request::SetFiles(paths, Operation::Copy));
                }
            }
            // ポケットで行った操作(←, Ctrl+Shift+V)だけを戻す. 左の欄の操作は左で戻す(F108).
            (VK_Z, true, false) => self.undo_operation(hwnd),
            _ => return false,
        }
        true
    }

    unsafe fn open_pocket_selection(&self, hwnd: HWND) {
        let view = self.pocket_view.borrow();
        let selected = with_items(|items| items.iter()
            .filter(|item| !item.missing && view.selection.contains(&item.path))
            .map(|item| (PathBuf::from(&item.path), item.folder)).collect::<Vec<_>>());
        let folder = selected.iter().filter(|(_, folder)| *folder)
            .find(|(path, _)| view.selection.focused() == Some(path.as_os_str()))
            .or_else(|| selected.iter().find(|(_, folder)| *folder));
        let folder = folder.map(|(path, _)| path.clone());
        drop(view);
        for (path, folder) in selected {
            if !folder {
                open_file::open(path);
            }
        }
        let root = self.root(hwnd);
        if let Some((path, left)) = folder.zip(window_of(root)) {
            left.visit_address(root, &path, None);
            let _ = SetFocus(Some(root));
        }
    }
}
