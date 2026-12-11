//! クリップボードの結果と転送を, 一覧の窓を閉じたあともトレイの窓で受け取る.

mod actions;

use super::clipboard::{self, Reply, Request};
use super::drag_drop::PendingDrop;
use super::fileops::{self, ConflictFile, Event, Job, JobId, Outcome, RunningJob};
use super::operation_windows::{self, ConflictRow, POCKET_NOTICE_HEIGHT, POCKET_NOTICE_WIDTH, TOAST_HEIGHT, TOAST_WIDTH};
use super::{diag, pane_handles, read_folder, window_of, Window};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{atomic::Ordering, mpsc::Sender};
use std::time::{Duration, Instant};
use tana_core::fileops::{
    conflict_date, conflict_text, ClipboardCommand, ConflictAnswer, Operation, TransferChanges,
    TransferProgress, UndoStack,
};
use tana_core::placement::scale;
use tana_core::{i18n::Lang, messages};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const TIMER: usize = 1;
const SHOW_DELAY: Duration = Duration::from_millis(500);
const DISMISS_DELAY: Duration = Duration::from_secs(3);

thread_local! {
    static OPERATIONS: RefCell<Option<Operations>> = const { RefCell::new(None) };
}

pub fn initialize(sink: HWND) -> io::Result<()> {
    OPERATIONS.set(Some(Operations {
        sink,
        clipboard: clipboard::Worker::start(sink)?,
        origins: HashMap::new(),
        request: 0,
        drops: Vec::new(),
        transfers: Vec::new(),
        toasts: Vec::new(),
        undo: UndoStack::default(),
        actions: actions::Actions::default(),
    }));
    Ok(())
}

#[derive(Clone, Copy)]
struct Origin {
    hwnd: HWND,
    number: u32,
    pane: usize,
    visit: usize,
    owner: HWND,
    placement: ToastPlacement,
}

impl Origin {
    unsafe fn new(window: &Window, hwnd: HWND) -> Self {
        Self {
            hwnd,
            number: window.number,
            pane: window.pane_id,
            visit: window.visit.get(),
            owner: window.root(hwnd),
            placement: ToastPlacement {
                monitor: MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                dpi: window.dpi.get(),
            },
        }
    }

    unsafe fn window(self) -> Option<Rc<Window>> {
        window_of(self.hwnd).filter(|window| window.pane_id == self.pane)
    }

    unsafe fn current_view(self) -> Option<Rc<Window>> {
        self.window().filter(|window| window.visit.get() == self.visit)
    }

    unsafe fn status(self, text: String) {
        if let Some(window) = self.current_view() {
            window.show_file_status(self.hwnd, text);
        }
    }
}

impl Window {
    pub unsafe fn clipboard_command(&self, hwnd: HWND, action: ClipboardCommand) {
        let request = {
            let view = self.view.borrow();
            if action == ClipboardCommand::Paste {
                Request::GetFiles(view.folder().to_path_buf())
            } else {
                if view.selection.is_empty() {
                    return;
                }
                let paths = view.selected_paths();
                match action {
                    ClipboardCommand::Copy => Request::SetFiles(paths, Operation::Copy),
                    ClipboardCommand::Cut => Request::SetFiles(paths, Operation::Move),
                    ClipboardCommand::CopyPaths => Request::SetPaths(paths),
                    ClipboardCommand::Paste => unreachable!(),
                }
            }
        };
        self.request_clipboard(hwnd, request);
    }

    pub(super) unsafe fn request_clipboard(&self, hwnd: HWND, request: Request) {
        let origin = Origin::new(self, hwnd);
        OPERATIONS.with_borrow_mut(|operations| {
            if let Some(operations) = operations {
                operations.request(origin, request);
            }
        });
    }

    pub unsafe fn queue_drop(&self, hwnd: HWND, drop: PendingDrop) {
        let origin = Origin::new(self, hwnd);
        OPERATIONS.with_borrow_mut(|operations| {
            if let Some(operations) = operations {
                operations.drops.push((origin, drop));
                SetTimer(Some(operations.sink), TIMER, 50, None);
            }
        });
    }
}

pub unsafe fn clipboard_ready() {
    OPERATIONS.with_borrow_mut(|operations| {
        if let Some(operations) = operations {
            while let Ok((id, reply)) = operations.clipboard.replies.try_recv() {
                let Some(origin) = operations.origins.remove(&id) else { continue };
                match reply {
                    Reply::Status(text) => origin.status(text),
                    Reply::Paste(files, destination) => operations.queue_paste(origin, files, destination),
                }
            }
        }
    });
}

pub unsafe fn update() {
    OPERATIONS.with_borrow_mut(|operations| {
        if let Some(operations) = operations {
            operations.update();
        }
    });
}

pub unsafe fn show_pocket_notice(lang: Lang, names: &[String]) {
    let mut cursor = POINT::default();
    let _ = GetCursorPos(&mut cursor);
    let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
    let (mut dpi, mut dpi_y) = (96, 96);
    let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
    let placement = ToastPlacement { monitor, dpi };
    OPERATIONS.with_borrow_mut(|operations| {
        let Some(operations) = operations else { return };
        let offset = operations.toasts.iter().filter(|toast| toast.placement.monitor == monitor)
            .map(Toast::height).sum();
        let bounds = placement.bounds(offset, true);
        let (title, line) = messages::pocket_toast(lang, names);
        match operation_windows::show_pocket_notice(title, line, bounds, dpi) {
            Ok(hwnd) => {
                operations.toasts.push(Toast {
                    id: None, hwnd, placement, offset, expires: Some(Instant::now() + Duration::from_secs(4)),
                });
                SetTimer(Some(operations.sink), TIMER, 50, None);
                diag::log(&format!("toast: pocket {} {}", lang.code(), names.len()));
            }
            Err(error) => diag::log(&format!("error: pocket notification: {error}")),
        }
    });
}

struct Transfer {
    running: RunningJob,
    origin: Origin,
    operation: Operation,
    destination: PathBuf,
    pane_send: bool,
    pocket: bool,
    cut_sequence: Option<u32>,
    started: Instant,
    progress: TransferProgress,
    conflict: Option<PendingConflict>,
    dialog: Option<HWND>,
}

struct PendingConflict {
    files: Vec<ConflictFile>,
    total: usize,
    answer: Sender<ConflictAnswer>,
}

struct Toast {
    id: Option<JobId>,
    hwnd: HWND,
    placement: ToastPlacement,
    offset: i32,
    expires: Option<Instant>,
}

impl Toast {
    fn height(&self) -> i32 {
        scale(if self.id.is_none() { POCKET_NOTICE_HEIGHT } else { TOAST_HEIGHT }, self.placement.dpi)
            + scale(8, self.placement.dpi)
    }
}

#[derive(Clone, Copy)]
struct ToastPlacement {
    monitor: HMONITOR,
    dpi: u32,
}

struct Operations {
    sink: HWND,
    clipboard: clipboard::Worker,
    origins: HashMap<usize, Origin>,
    request: usize,
    drops: Vec<(Origin, PendingDrop)>,
    transfers: Vec<Transfer>,
    toasts: Vec<Toast>,
    undo: UndoStack,
    actions: actions::Actions,
}

impl Operations {
    unsafe fn request(&mut self, origin: Origin, request: Request) {
        self.request = self.request.wrapping_add(1);
        if self.clipboard.send.send((self.request, request)).is_ok() {
            self.origins.insert(self.request, origin);
        } else {
            origin.status("Can't use clipboard".into());
        }
    }

    unsafe fn paste(&mut self, origin: Origin, files: clipboard::Files, destination: PathBuf) {
        let operation = files.operation;
        let cut_sequence = (operation == Operation::Move).then_some(files.sequence);
        let verb = if operation == Operation::Copy { "copy" } else { "move" };
        diag::log(&format!("clip: paste {} {verb} -> {}", files.paths.len(), destination.display()));
        self.start_transfer(origin, Job { operation, sources: files.paths, destination }, cut_sequence, "paste", false);
    }

    unsafe fn drop_files(&mut self, origin: Origin, job: Job) {
        let verb = if job.operation == Operation::Copy { "copy" } else { "move" };
        diag::log(&format!("drop: {} {verb} -> {}", job.sources.len(), job.destination.display()));
        self.start_transfer(origin, job, None, "drop files", false);
    }

    unsafe fn start_transfer(&mut self, origin: Origin, job: Job, cut_sequence: Option<u32>, action: &str, pocket: bool) {
        let started = Instant::now();
        let operation = job.operation;
        let destination = job.destination.clone();
        match fileops::start(job, self.sink) {
            Ok(running) => {
                if self.transfers.is_empty() && self.toasts.is_empty() {
                    SetTimer(Some(self.sink), TIMER, 50, None);
                }
                self.transfers.push(Transfer {
                    running,
                    origin,
                    operation,
                    destination,
                    pane_send: matches!(action, "copy" | "move"),
                    pocket,
                    cut_sequence,
                    started,
                    progress: TransferProgress::default(),
                    conflict: None,
                    dialog: None,
                });
            }
            Err(error) => origin.status(format!("Can't {action}: {error}")),
        }
    }

    unsafe fn update(&mut self) {
        // 完了を先に受け取ると, UIが遅れても短い操作では通知を出さない.
        let mut index = 0;
        while index < self.transfers.len() {
            if let Some(outcome) = self.transfers[index].receive() {
                let transfer = self.transfers.remove(index);
                self.finish(transfer, outcome);
            } else {
                index += 1;
            }
        }
        let mut index = 0;
        while index < self.drops.len() {
            if self.drops[index].1.ready() {
                let (origin, drop) = self.drops.remove(index);
                if let Some(job) = drop.job() {
                    self.queue_drop_job(origin, job);
                }
            } else {
                index += 1;
            }
        }
        self.receive_action();
        self.advance_actions();
        self.update_dialogs();

        let now = Instant::now();
        self.toasts.retain(|toast| {
            if toast.expires.is_some_and(|time| now >= time) || !IsWindow(Some(toast.hwnd)).as_bool() {
                if IsWindow(Some(toast.hwnd)).as_bool() {
                    let _ = DestroyWindow(toast.hwnd);
                }
                if let Some(id) = toast.id {
                    diag::log(&format!("toast: hide {id}"));
                }
                false
            } else {
                true
            }
        });
        let mut positions = HashMap::new();
        for toast in self.toasts.iter_mut().filter(|toast| toast.id.is_some()) {
            position_toast(toast, &mut positions);
        }
        for transfer in &self.transfers {
            let id = transfer.running.id;
            if let Some(toast) = self.toasts.iter().find(|toast| toast.id == Some(id)) {
                transfer.draw_progress(toast.hwnd);
            } else if now.duration_since(transfer.started) >= SHOW_DELAY {
                let placement = transfer.origin.placement;
                let offset = positions.entry(placement.monitor.0).or_insert(0);
                let bounds = placement.bounds(*offset, false);
                match operation_windows::show_toast(transfer.running.cancel.clone(), bounds, placement.dpi) {
                    Ok(hwnd) => {
                        transfer.draw_progress(hwnd);
                        let RECT { left, top, right, bottom } = operation_windows::cancel_rect(hwnd);
                        diag::log(&format!("toast: show {id} cancel={left},{top},{right},{bottom}"));
                        let toast = Toast { id: Some(id), hwnd, placement, offset: *offset, expires: None };
                        *offset += toast.height();
                        self.toasts.push(toast);
                    }
                    Err(error) => diag::log(&format!("error: progress notification: {error}")),
                }
            }
        }
        for toast in self.toasts.iter_mut().filter(|toast| toast.id.is_none()) {
            position_toast(toast, &mut positions);
        }
        if self.transfers.is_empty() && self.toasts.is_empty() && self.drops.is_empty() {
            let _ = KillTimer(Some(self.sink), TIMER);
        }
    }

    unsafe fn update_dialogs(&mut self) {
        let mut modal_owners = HashSet::new();
        for transfer in &mut self.transfers {
            transfer.dialog = transfer.dialog.filter(|&hwnd| IsWindow(Some(hwnd)).as_bool());
            if transfer.dialog.is_some() {
                modal_owners.insert(transfer.origin.number);
            }
        }
        for transfer in &mut self.transfers {
            let owner = transfer.origin;
            if transfer.conflict.is_none() || modal_owners.contains(&owner.number) {
                continue;
            }
            let conflict = transfer.conflict.take().unwrap();
            if window_of(owner.owner).is_some_and(|window| window.number == owner.number)
                && !transfer.running.cancel.load(Ordering::Relaxed) {
                transfer.dialog = show_conflict(transfer.running.id, owner.owner, &transfer.destination, conflict);
                if transfer.dialog.is_some() {
                    modal_owners.insert(owner.number);
                }
            }
        }
    }

    unsafe fn finish(&mut self, transfer: Transfer, outcome: Outcome) {
        if let Some(hwnd) = transfer.dialog.filter(|&hwnd| IsWindow(Some(hwnd)).as_bool()) {
            SendMessageW(hwnd, WM_CLOSE, None, None);
        }
        let summary = &outcome.summary;
        let destination = transfer.destination.as_os_str();
        let operation = transfer.operation;
        if transfer.pocket && operation == Operation::Move {
            super::pocket::moved(&outcome.moved, &outcome.merged_folders);
        }
        let status = summary.status_text(operation, destination);
        if transfer.pane_send && window_of(transfer.origin.owner).is_some_and(|owner| owner.number == transfer.origin.number) {
            for hwnd in pane_handles() {
                if let Some(window) = window_of(hwnd).filter(|window| window.root(hwnd) == transfer.origin.owner) {
                    window.show_file_status(hwnd, status.clone());
                }
            }
        } else {
            transfer.origin.status(status);
        }
        if let Some(toast) = self.toasts.iter_mut().find(|toast| toast.id == Some(transfer.running.id)) {
            let (title, line) = summary.notification_text(operation, destination);
            operation_windows::set_toast(toast.hwnd, &title, &line, 1.0, true);
            toast.expires = Some(Instant::now() + DISMISS_DELAY);
        }
        // 切り取りの貼り付けは, 完了時に残りの項目を追跡せずクリップボードを空にする.
        // clear_cut側で世代を照合し, 貼り付け中に置かれた別の内容は消さない.
        if let Some(sequence) = transfer.cut_sequence.filter(|_| !summary.canceled) {
            let _ = self.clipboard.send.send((0, Request::ClearCut(sequence)));
        }
        let mut changed_folders = HashSet::from([transfer.destination.clone()]);
        changed_folders.extend(outcome.moved.iter().filter_map(|pair| Path::new(&pair.source).parent().map(Path::to_path_buf)));
        changed_folders.extend(outcome.created.iter().filter_map(|path| Path::new(path).parent().map(Path::to_path_buf)));
        for hwnd in pane_handles() {
            if let Some(window) = window_of(hwnd) {
                let view = window.view.borrow();
                if changed_folders.contains(view.folder()) && !view.is_watching() {
                    drop(view);
                    window.view.borrow_mut().reread(hwnd, window.pane_id, false);
                    window.refresh_list(hwnd);
                }
            }
        }
        self.undo.record_transfer_for(
            Some(transfer.origin.pane),
            transfer.running.id as u64,
            operation,
            transfer.destination.into_os_string(),
            TransferChanges {
                created: outcome.created.into_iter().map(PathBuf::into_os_string).collect(),
                moved: outcome.moved,
                removed_folders: outcome.merged_folders.into_iter().map(|pair| pair.source).collect(),
            },
            summary.replaced != 0,
        );
    }
}

impl Transfer {
    fn receive(&mut self) -> Option<Outcome> {
        for event in self.running.events.try_iter() {
            match event {
                Event::Conflict { conflicts, total, answer } => {
                    self.conflict = Some(PendingConflict { files: conflicts, total, answer });
                }
                Event::Progress(progress) => self.progress = progress,
                Event::Finished(outcome) => return Some(outcome),
            }
        }
        None
    }

    unsafe fn draw_progress(&self, hwnd: HWND) {
        let (title, line) = self.progress.text(self.operation, self.destination.as_os_str());
        let fraction = if self.progress.bytes_total > 0 {
            self.progress.bytes_done as f64 / self.progress.bytes_total as f64
        } else if self.progress.files_total > 0 {
            self.progress.files_done as f64 / self.progress.files_total as f64
        } else {
            0.0
        };
        operation_windows::set_toast(hwnd, &title, &line, fraction.clamp(0.0, 1.0), false);
    }
}

unsafe fn show_conflict(id: JobId, owner: HWND, destination: &Path, pending: PendingConflict) -> Option<HWND> {
    let first = pending.files.first()?;
    let (title, body, hint) = conflict_text(
        pending.files.len(), pending.total, destination.as_os_str(), &first.conflict.keep_both_name,
    );
    let year = i32::from(GetLocalTime().wYear);
    let rows = pending.files.into_iter().map(|file| {
        let path = file.conflict.paths.source;
        let name = Path::new(&path).file_name().unwrap_or(&path).to_os_string();
        let new = conflict_date(file.source_modified.and_then(read_folder::local_date), year);
        let old = conflict_date(file.destination_modified.and_then(read_folder::local_date), year);
        ConflictRow { name, dates: format!("new {new} · old {old}") }
    }).collect();
    match operation_windows::show_conflict(owner, id, title, body, hint, rows, pending.answer) {
        Ok(hwnd) => Some(hwnd),
        Err(error) => {
            diag::log(&format!("error: conflict dialog: {error}"));
            None
        }
    }
}

unsafe fn position_toast(toast: &mut Toast, positions: &mut HashMap<*mut std::ffi::c_void, i32>) {
    let offset = positions.entry(toast.placement.monitor.0).or_insert(0);
    if toast.offset != *offset {
        toast.offset = *offset;
        let bounds = toast.placement.bounds(*offset, toast.id.is_none());
        let _ = SetWindowPos(toast.hwnd, None, bounds.left, bounds.top, 0, 0,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE);
    }
    *offset += toast.height();
}

impl ToastPlacement {
    unsafe fn bounds(self, offset: i32, pocket: bool) -> RECT {
        let s = |px| scale(px, self.dpi);
        let mut monitor = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(self.monitor, &mut monitor).as_bool() {
            let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(std::ptr::from_mut(&mut monitor.rcWork).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        }
        let (width, height) = if pocket { (POCKET_NOTICE_WIDTH, POCKET_NOTICE_HEIGHT) } else { (TOAST_WIDTH, TOAST_HEIGHT) };
        let right = monitor.rcWork.right - 16;
        let bottom = monitor.rcWork.bottom - 16 - offset;
        RECT { left: right - s(width), top: bottom - s(height), right, bottom }
    }
}
