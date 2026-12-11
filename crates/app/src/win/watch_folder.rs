//! notifyで開いているフォルダーを監視する. 監視ハンドルと属性の読み込みは別スレッドに置く.

use super::{diag, read_folder, within::within};
use notify::{Event, EventKind, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Instant;
use tana_core::listing::{Change, ChangeBatcher, PendingChanges, ReadTicket};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_FOLDER_WATCH: u32 = WM_APP + 8;

enum Notice {
    Event(notify::Result<Event>),
    Stop,
}

pub struct Watch {
    stop: Sender<Notice>,
    changes: Receiver<PendingChanges>,
    pub generation: usize,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.stop.send(Notice::Stop);
    }
}

impl Watch {
    pub fn take(&self) -> Option<PendingChanges> {
        self.changes.try_recv().ok()
    }
}

// 先に監視を登録し, 初回の列挙中の知らせも拾う.
pub fn start(window: usize, pane: usize, folder: PathBuf, ticket: ReadTicket) -> Option<Watch> {
    let (stop, events) = mpsc::channel();
    let (send, changes) = mpsc::sync_channel(8);
    let (ready, registered) = mpsc::channel();
    let callback = stop.clone();
    let generation = ticket.number();
    std::thread::Builder::new()
        .name("tana-watch".into())
        .spawn(move || {
            let target = read_folder::long_path(&folder);
            let watcher = notify::recommended_watcher(move |event| {
                let _ = callback.send(Notice::Event(event));
            })
            .and_then(|mut watcher| {
                watcher.watch(&target, RecursiveMode::NonRecursive)?;
                Ok(watcher)
            });
            let _watcher = match watcher {
                Ok(watcher) if ready.send(()).is_ok() => watcher,
                Ok(_) => return,
                Err(error) => {
                    diag::log(&format!("error: watch {}: {error}", folder.display()));
                    return;
                }
            };
            collect(&events, &target, |batch| {
                if ticket.cancelled() {
                    return false;
                }
                let folder = folder.clone();
                let batch = within(read_folder::IO_TIMEOUT, move || stat_changes(&folder, batch))
                    .unwrap_or(PendingChanges::Reread);
                send.send(batch).is_ok()
                    && unsafe {
                        PostMessageW(
                            Some(HWND(window as *mut _)), WM_FOLDER_WATCH,
                            WPARAM(generation), LPARAM(pane as isize),
                        )
                        .is_ok()
                    }
            });
        })
        .ok()?;
    let watch = Watch { stop, changes, generation };
    registered.recv_timeout(read_folder::IO_TIMEOUT).ok()?;
    Some(watch)
}

// rustyfilesのwatch.rsと同じく, 属性を取り直す前に同じ名前の知らせをまとめる.
fn collect(
    events: &Receiver<Notice>,
    folder: &Path,
    mut report: impl FnMut(PendingChanges<OsString>) -> bool,
) {
    let mut batch = ChangeBatcher::default();
    let mut names = HashSet::new();
    loop {
        let notice = match batch.deadline() {
            Some(deadline) => events.recv_timeout(deadline.saturating_duration_since(Instant::now())),
            None => events.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let now = Instant::now();
        if let Some(ready) = batch.take_ready(now) {
            names.clear();
            if !report(ready) {
                return;
            }
        }
        match notice {
            Ok(Notice::Event(Ok(event))) if event.need_rescan() => batch.reread(now),
            Ok(Notice::Event(Ok(event))) if matches!(event.kind, EventKind::Access(_)) => {}
            Ok(Notice::Event(Ok(event))) if !event.paths.is_empty() => {
                for path in event.paths {
                    if let Some(name) = path.file_name().filter(|_| path.parent() == Some(folder)) {
                        let name = name.to_os_string();
                        if names.insert(name.clone()) {
                            if let Some(ready) = batch.push(now, name.clone()) {
                                names.clear();
                                names.insert(name);
                                if !report(ready) {
                                    return;
                                }
                            }
                        }
                    } else {
                        batch.reread(now);
                    }
                }
            }
            Ok(Notice::Event(_)) => batch.reread(now),
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Notice::Stop) | Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn stat_changes(folder: &Path, batch: PendingChanges<OsString>) -> PendingChanges {
    let PendingChanges::Apply(names) = batch else { return PendingChanges::Reread };
    let mut changes = Vec::with_capacity(names.len());
    for name in names {
        match read_folder::stat_entry(folder, &name) {
            Ok(Some(entry)) if entry.name != name => changes.push(Change::Renamed { from: name, to: entry }),
            Ok(Some(entry)) => changes.push(Change::Modified(entry)),
            Ok(None) => changes.push(Change::Removed(name)),
            Err(_) => return PendingChanges::Reread,
        }
    }
    PendingChanges::Apply(changes)
}
