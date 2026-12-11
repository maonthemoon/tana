//! ファイル操作の順番と, 裏から戻った結果の反映.

use super::{clipboard, diag, fileops, Operations, Origin, Window, OPERATIONS};
use fileops::{Action, ActionResult, Job, JobId, NameError};
use std::collections::{HashSet, VecDeque};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use crate::win::{pane_handles, window_of};
use std::sync::mpsc::{Receiver, TryRecvError};
use tana_core::fileops::{recycle_selection, recycle_status, PathPair, UndoAction, UndoRecord, UndoUnavailable};
use windows::Win32::Foundation::HWND;

#[derive(Default)]
pub(super) struct Actions {
    pending: VecDeque<(Origin, Request)>,
    running: Option<Running>,
}

enum Request {
    File(Change),
    Paste(clipboard::Files, PathBuf),
    Drop(Job),
    Send { job: Job, pocket: bool },
    Undo,
}

enum Change {
    Rename(JobId, PathPair),
    NewFolder(PathBuf),
    Recycle { folder: PathBuf, paths: Vec<PathBuf>, rows: Vec<OsString> },
    Undo(UndoRecord),
}

struct Running {
    origin: Origin,
    change: Change,
    result: Receiver<ActionResult>,
}

impl Window {
    unsafe fn queue_file_action(&self, hwnd: HWND, request: Request) {
        OPERATIONS.with_borrow_mut(|operations| {
            if let Some(operations) = operations {
                operations.actions.pending.push_back((Origin::new(self, hwnd), request));
                operations.advance_actions();
            }
        });
    }

    pub unsafe fn queue_pane_transfer(&self, hwnd: HWND, job: Job) {
        self.queue_file_action(hwnd, Request::Send { job, pocket: false });
    }

    pub unsafe fn queue_pocket_transfer(&self, hwnd: HWND, job: Job) {
        self.queue_file_action(hwnd, Request::Send { job, pocket: true });
    }

    pub unsafe fn rename_item(&self, hwnd: HWND, id: JobId, pair: PathPair) {
        self.queue_file_action(hwnd, Request::File(Change::Rename(id, pair)));
    }

    pub unsafe fn create_folder(&self, hwnd: HWND) {
        let folder = self.view.borrow().folder().to_owned();
        self.queue_file_action(hwnd, Request::File(Change::NewFolder(folder)));
    }

    pub unsafe fn recycle_items(&self, hwnd: HWND) {
        let view = self.view.borrow();
        if view.selection.is_empty() {
            return;
        }
        let folder = view.folder().to_owned();
        let mut paths = Vec::new();
        let rows = view.rows.iter().map(|row| {
            let name = &row.entry().name;
            if view.selection.contains(name) {
                paths.push(folder.join(name));
            }
            name.clone()
        }).collect();
        drop(view);
        if !paths.is_empty() {
            self.queue_file_action(hwnd, Request::File(Change::Recycle { folder, paths, rows }));
        }
    }

    pub unsafe fn undo_operation(&self, hwnd: HWND) {
        self.queue_file_action(hwnd, Request::Undo);
    }
}

impl Change {
    fn worker_action(&self) -> Action {
        match self {
            Self::Rename(id, pair) => Action::Rename(*id, pair.clone()),
            Self::NewFolder(folder) => Action::NewFolder(folder.clone()),
            Self::Recycle { folder, paths, .. } => Action::Recycle { folder: folder.clone(), paths: paths.clone() },
            Self::Undo(record) => Action::Undo(record.action.clone()),
        }
    }

    unsafe fn failed(self, origin: Origin, reason: String) {
        match self {
            Self::Rename(id, _) => rename_failed(origin, id, reason, false),
            Self::NewFolder(_) => origin.status(format!("Can't create a folder: {reason}")),
            Self::Recycle { .. } => origin.status(recycle_status(0, false, Some(&reason))),
            Self::Undo(_) => origin.status(format!("Can't undo: {reason}")),
        }
    }
}

impl Operations {
    pub(super) fn queue_drop_job(&mut self, origin: Origin, job: Job) {
        self.actions.pending.push_back((origin, Request::Drop(job)));
    }

    pub(super) unsafe fn queue_paste(&mut self, origin: Origin, files: clipboard::Files, destination: PathBuf) {
        self.actions.pending.push_back((origin, Request::Paste(files, destination)));
        self.advance_actions();
    }

    pub(super) unsafe fn advance_actions(&mut self) {
        while self.actions.running.is_none() {
            // 転送が終わって記録に積まれてから, 元に戻す対象を決める.
            if matches!(self.actions.pending.front(), Some((_, Request::Undo))) && !self.transfers.is_empty() {
                return;
            }
            let Some((origin, request)) = self.actions.pending.pop_front() else { return };
            let change = match request {
                Request::File(change) => change,
                Request::Paste(files, destination) => {
                    self.paste(origin, files, destination);
                    continue;
                }
                Request::Drop(job) => {
                    self.drop_files(origin, job);
                    continue;
                }
                Request::Send { job, pocket } => {
                    let action = if job.operation == tana_core::fileops::Operation::Copy { "copy" } else { "move" };
                    self.start_transfer(origin, job, None, action, pocket);
                    continue;
                }
                Request::Undo => match self.undo.pop_for(origin.pane) {
                    Ok(record) => Change::Undo(record),
                    Err(reason) => {
                        diag::log(match reason {
                            UndoUnavailable::Replaced => "undo: unavailable replaced",
                            UndoUnavailable::Empty => "undo: empty",
                        });
                        origin.status(reason.message().into());
                        continue;
                    }
                },
            };
            match fileops::start_action(change.worker_action(), self.sink) {
                Ok(result) => self.actions.running = Some(Running { origin, change, result }),
                Err(error) => {
                    if let Change::Undo(record) = &change {
                        self.undo.push_for(Some(origin.pane), record.clone(), false);
                    }
                    change.failed(origin, error.to_string());
                }
            }
        }
    }

    pub(super) unsafe fn receive_action(&mut self) {
        let Some(running) = &self.actions.running else { return };
        let result = match running.result.try_recv() {
            Err(TryRecvError::Empty) => return,
            result => result,
        };
        let Running { origin, change, .. } = self.actions.running.take().unwrap();
        match result {
            Ok(result) => self.finish_action(origin, change, result),
            Err(_) => change.failed(origin, "File operation stopped".into()),
        }
    }

    unsafe fn finish_action(&mut self, origin: Origin, change: Change, result: ActionResult) {
        match (change, result) {
            (Change::Rename(id, pair), ActionResult::Rename(Ok(()))) => {
                let path = Path::new(&pair.destination);
                let Some((folder, name)) = path.parent().zip(path.file_name()) else { return };
                diag::log(&format!("rename: {} -> {}", Path::new(&pair.source).display(), name.to_string_lossy()));
                if let Some(window) = origin.current_view() {
                    window.finish_rename(origin.hwnd, id, false);
                    if window.view.borrow().folder() == folder {
                        window.show_changed_name(origin.hwnd, path, false);
                    }
                }
                self.undo.push_for(Some(origin.pane), UndoRecord { operation_id: id as u64, action: UndoAction::Rename(pair) }, false);
            }
            (Change::Rename(id, pair), ActionResult::Rename(Err(NameError::Exists))) => {
                let name = Path::new(&pair.destination).file_name().unwrap_or(&pair.destination);
                rename_failed(origin, id, format!("{} already exists", name.to_string_lossy()), true);
            }
            (Change::Rename(id, _), ActionResult::Rename(Err(NameError::Failed(reason)))) => {
                rename_failed(origin, id, reason, false);
            }
            (Change::NewFolder(folder), ActionResult::NewFolder(Ok(path))) => {
                diag::log(&format!("newfolder: {}", path.display()));
                if let Some(window) = origin.current_view().filter(|window| window.view.borrow().folder() == folder) {
                    window.show_changed_name(origin.hwnd, &path, true);
                }
            }
            (Change::NewFolder(_), ActionResult::NewFolder(Err(reason))) => {
                origin.status(format!("Can't create a folder: {reason}"));
            }
            (Change::Recycle { folder, rows, .. }, ActionResult::Recycle(result)) => {
                origin.status(recycle_status(
                    result.moved.len(), result.no_recycle_bin, result.failures.first().map(|(_, reason)| reason.as_str()),
                ));
                if result.moved.is_empty() {
                    return;
                }
                if let Some(window) = origin.current_view().filter(|window| window.view.borrow().folder() == folder) {
                    let removed = result.moved.iter().filter_map(|pair| Path::new(&pair.source).file_name()).collect();
                    let select = recycle_selection(&rows, &removed).map(OsString::from);
                    window.view.borrow_mut().reread_select(origin.hwnd, origin.pane, select);
                    window.refresh_list(origin.hwnd);
                }
                self.undo.push_for(Some(origin.pane), UndoRecord { operation_id: result.id as u64, action: UndoAction::Recycle(result.moved) }, false);
            }
            (Change::Undo(record), ActionResult::Undo { skipped, moved }) => {
                let verb = match &record.action {
                    UndoAction::Copy { .. } => "copy",
                    UndoAction::Move { .. } => "move",
                    UndoAction::Rename(_) => "rename",
                    UndoAction::Recycle(_) => "recycle",
                };
                diag::log(&format!("undo: {verb} {}", record.operation_id));
                if matches!(&record.action, UndoAction::Move { .. }) {
                    super::super::pocket::moved(&moved, &[]);
                }
                origin.status(record.action.completion_text(skipped));
                refresh_undo_folders(&record.action);
            }
            _ => unreachable!(),
        }
    }
}

unsafe fn rename_failed(origin: Origin, id: JobId, reason: String, exists: bool) {
    diag::log(&format!("rename: fail {reason}"));
    if let Some(window) = origin.current_view() {
        window.finish_rename(origin.hwnd, id, exists);
        let status = if exists { reason } else { format!("Can't rename: {reason}") };
        window.show_file_status(origin.hwnd, status);
    }
}

unsafe fn refresh_undo_folders(action: &UndoAction) {
    let mut folders = HashSet::new();
    let mut add_parent = |path: &OsString| {
        if let Some(parent) = Path::new(path).parent() {
            folders.insert(tana_core::fileops::case_key(parent.as_os_str()));
        }
    };
    match action {
        UndoAction::Copy { created, .. } => created.iter().for_each(&mut add_parent),
        UndoAction::Move { entries, removed_folders } => {
            for entry in entries {
                add_parent(&entry.source);
                add_parent(&entry.destination);
            }
            removed_folders.iter().for_each(&mut add_parent);
        }
        UndoAction::Rename(pair) => add_parent(&pair.source),
        UndoAction::Recycle(entries) => entries.iter().for_each(|pair| add_parent(&pair.source)),
    }
    for hwnd in pane_handles() {
        let Some(window) = window_of(hwnd) else { continue };
        if folders.contains(&tana_core::fileops::case_key(window.view.borrow().folder().as_os_str())) {
            window.view.borrow_mut().reread(hwnd, window.pane_id, false);
            window.refresh_list(hwnd);
        }
    }
}
