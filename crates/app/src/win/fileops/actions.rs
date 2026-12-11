//! 名前の変更, フォルダー作成, ごみ箱と元に戻す処理を裏で行う.

use super::{fastcopy, native, next_id, recycle, JobId, WM_FILE_OPERATION};
use crate::win::read_folder;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use tana_core::fileops::{new_folder_name, PathPair, UndoAction};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub enum Action {
    Rename(JobId, PathPair),
    NewFolder(PathBuf),
    Recycle { paths: Vec<PathBuf>, folder: PathBuf },
    Undo(UndoAction),
}

pub enum ActionResult {
    Rename(Result<(), native::NameError>),
    NewFolder(Result<PathBuf, String>),
    Recycle(recycle::RecycleResult),
    Undo { skipped: usize, moved: Vec<tana_core::fileops::PathPair> },
}

pub fn start_action(action: Action, sink: HWND) -> io::Result<Receiver<ActionResult>> {
    let (send, result) = mpsc::channel();
    let window = sink.0 as usize;
    let finish = move |id, result| {
        if send.send(result).is_ok() {
            let _ = unsafe {
                PostMessageW(Some(HWND(window as *mut _)), WM_FILE_OPERATION, WPARAM(id), LPARAM(0))
            };
        }
    };
    match action {
        Action::Recycle { paths, folder } => {
            recycle::start(paths, folder, move |result| finish(result.id, ActionResult::Recycle(result)))?;
        }
        action => {
            let id = match &action {
                Action::Rename(id, _) => *id,
                _ => next_id(),
            };
            std::thread::Builder::new().name("tana-file-action".into()).spawn(move || {
                let result = match action {
                    Action::Rename(_, pair) => ActionResult::Rename(native::rename(
                        Path::new(&pair.source), Path::new(&pair.destination),
                    )),
                    Action::NewFolder(folder) => ActionResult::NewFolder(create_folder(&folder)),
                    Action::Undo(action) => {
                        let (skipped, moved) = undo(id, &action);
                        ActionResult::Undo { skipped, moved }
                    }
                    Action::Recycle { .. } => unreachable!(),
                };
                finish(id, result);
            })?;
        }
    }
    Ok(result)
}

fn create_folder(folder: &Path) -> Result<PathBuf, String> {
    let read_error = |error| native::error_text(folder, native::io_code(error));
    let mut names = std::fs::read_dir(read_folder::long_path(folder)).map_err(read_error)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<Result<Vec<_>, _>>().map_err(read_error)?;
    loop {
        let name = new_folder_name(&names);
        let path = folder.join(&name);
        match native::new_folder(&path) {
            Ok(()) => return Ok(path),
            // 一覧を読んだ後で, 同じ名前を他のソフトが作っていた.
            Err(native::NameError::Exists) => names.push(name),
            Err(native::NameError::Failed(reason)) => return Err(reason),
        }
    }
}

fn undo(id: JobId, action: &UndoAction) -> (usize, Vec<tana_core::fileops::PathPair>) {
    match action {
        UndoAction::Copy { destination, created } => {
            let paths: Vec<_> = created.iter().map(PathBuf::from).collect();
            (paths.len() - recycle::recycle(id, &paths, Path::new(destination)).moved.len(), Vec::new())
        }
        UndoAction::Move { entries, removed_folders } => {
            // 合わせたフォルダーは親から作り, その下に移動した項目を戻す.
            let folders_skipped = removed_folders.iter()
                .filter(|folder| std::fs::create_dir_all(read_folder::long_path(Path::new(folder))).is_err())
                .count();
            let moved: Vec<_> = entries.iter().filter(|pair| fastcopy::undo_move(id, pair))
                .map(|pair| tana_core::fileops::PathPair { source: pair.destination.clone(), destination: pair.source.clone() }).collect();
            let entries_skipped = entries.len() - moved.len();
            (folders_skipped + entries_skipped, moved)
        }
        UndoAction::Rename(pair) => (usize::from(native::rename(
            Path::new(&pair.destination), Path::new(&pair.source),
        ).is_err()), Vec::new()),
        UndoAction::Recycle(entries) => (recycle::restore_moved(entries).skipped, Vec::new()),
    }
}
