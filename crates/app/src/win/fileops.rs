//! ファイル操作のワーカー. 画面からはジョブを始め, メッセージで結果を受け取る.

mod actions;
mod fastcopy;
mod native;
pub(crate) mod recycle;

use std::io;
use std::path::PathBuf;
use std::time::SystemTime;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc, Arc,
};
use tana_core::fileops::{Conflict, ConflictAnswer, Operation, PathPair, TransferProgress, TransferResult};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub use actions::{start_action, Action, ActionResult};
pub use native::NameError;

pub const WM_FILE_OPERATION: u32 = WM_APP + 9;

pub type JobId = usize;

pub fn next_id() -> JobId {
    static NEXT_ID: AtomicUsize = AtomicUsize::new(1);
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

pub struct Job {
    pub operation: Operation,
    pub sources: Vec<PathBuf>,
    pub destination: PathBuf,
}

pub struct RunningJob {
    pub id: JobId,
    pub cancel: Arc<AtomicBool>,
    pub events: mpsc::Receiver<Event>,
}

pub enum Event {
    Conflict {
        conflicts: Vec<ConflictFile>,
        total: usize,
        answer: mpsc::Sender<ConflictAnswer>,
    },
    Progress(TransferProgress),
    Finished(Outcome),
}

pub struct ConflictFile {
    pub conflict: Conflict,
    pub source_modified: Option<SystemTime>,
    pub destination_modified: Option<SystemTime>,
}

#[derive(Default)]
pub struct Outcome {
    pub summary: TransferResult,
    pub failures: Vec<(PathBuf, String)>,
    /// 処理を終えた最上位の行き先. フォルダーを合わせた場合も画面で選べる.
    pub written: Vec<PathBuf>,
    /// 新しく作った項目. 新規フォルダーの中身はフォルダーのパスで代表する.
    pub created: Vec<PathBuf>,
    pub moved: Vec<PathPair>,
    /// フォルダーを合わせた移動を元に戻す場合, 先に元の親フォルダーを作れるようにする.
    pub merged_folders: Vec<PathPair>,
}

/// WM_FILE_OPERATIONのWPARAMはジョブ番号. UIは対応するeventsをtry_recvで読む.
/// Conflictのanswerを送らずに破棄すると, そのジョブは取り消される.
pub fn start(job: Job, sink: HWND) -> io::Result<RunningJob> {
    let id = next_id();
    let window = sink.0 as usize;
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let (send, events) = mpsc::channel();
    std::thread::Builder::new().name("tana-transfer".into()).spawn(move || {
        let send_event = |event| {
            send.send(event).is_ok()
                && unsafe {
                    PostMessageW(Some(HWND(window as *mut _)), WM_FILE_OPERATION, WPARAM(id), LPARAM(0)).is_ok()
                }
        };
        let outcome = fastcopy::run(id, &job, &worker_cancel, &send_event);
        send_event(Event::Finished(outcome));
    })?;
    Ok(RunningJob { id, cancel, events })
}
