//! rustyfilesのfastcopy.rsを基に, 棚の事前確認と1回の回答で実行する.

use super::{native, ConflictFile, Event, Job, JobId, Outcome};
use crate::win::diag;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::{self, Metadata};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed},
    mpsc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant};
use tana_core::fileops::{
    case_key, ConflictAnswer, Operation, PathPair, PlannedItem, Source, TransferAction, TransferPlan,
    TransferProgress, TreeEntry, TreeKind,
};
use windows::core::{Error, PCWSTR, HRESULT};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{CompareStringOrdinal, CSTR_EQUAL};
use windows::Win32::Storage::FileSystem::*;

const REPORT_INTERVAL: Duration = Duration::from_millis(200);

pub fn run(
    id: JobId,
    job: &Job,
    cancel: &AtomicBool,
    send: &(impl Fn(Event) -> bool + Sync),
) -> Outcome {
    let total = job.sources.len();
    let verb = match job.operation {
        Operation::Copy => "copy",
        Operation::Move => "move",
    };
    diag::log(&format!("op: start {id} {verb} {total} items -> {}", job.destination.display()));
    let mut outcome = Outcome::default();
    outcome.summary.total = total;
    transfer(id, job, cancel, send, &mut outcome);
    outcome.summary.canceled = canceled(cancel);
    outcome.summary.first_failure = outcome.failures.first().map(|(_, reason)| reason.clone());
    for (path, reason) in &outcome.failures {
        diag::log(&format!("op: fail {id} {} {reason}", path.display()));
    }
    let result = &outcome.summary;
    diag::log(&format!(
        "op: done {id} {verb} ok={} replaced={} skipped={} failed={} canceled={}",
        result.done, result.replaced, result.skipped, result.failed, u8::from(result.canceled),
    ));
    outcome
}

/// 元の名前で書き戻す. 通常の転送と同じ実行処理を使い, 同名時は書き込まない.
pub fn undo_move(id: JobId, pair: &PathPair) -> bool {
    let source = PathBuf::from(&pair.destination);
    let target = Path::new(&pair.source);
    if !target.symlink_metadata().is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
        return false;
    }
    let Some(parent) = target.parent() else { return false };
    let Ok(destination) = fs::canonicalize(parent) else { return false };
    let job = Job {
        operation: Operation::Move,
        sources: vec![source.clone()],
        destination: parent.to_owned(),
    };
    let cancel = AtomicBool::new(false);
    let mut scanned = HashMap::new();
    let Ok((source, count)) = scan_source(&source, &job, &destination, &cancel, &mut scanned) else {
        return false;
    };
    let item = PlannedItem {
        paths: PathPair { source: source.path, destination: pair.source.clone() },
        action: TransferAction::Write,
    };
    let mut outcome = Outcome::default();
    let progress = Progress::new(count);
    let mut execution = Execution::new(id, job.operation, &cancel, &progress, &scanned, &mut outcome, 1);
    execution.prepare(0, &item.paths, &item.action, false);
    execution.finish(parent, &[item]);
    outcome.summary.done == 1
}

fn transfer(
    id: JobId,
    job: &Job,
    cancel: &AtomicBool,
    send: &(impl Fn(Event) -> bool + Sync),
    outcome: &mut Outcome,
) {
    let started = Instant::now();
    let mut scanned = HashMap::new();
    let mut sources = Vec::new();
    let mut counts = Count::default();
    if job.sources.is_empty() {
        return;
    }
    if !job.destination.is_absolute() {
        fail_all(outcome, &job.destination, native::error_text(&job.destination, ERROR_INVALID_NAME.to_hresult()));
        return;
    }
    let destination = match fs::canonicalize(&job.destination) {
        Ok(path) => path,
        Err(error) => {
            fail_all(outcome, &job.destination, native::error_text(&job.destination, native::io_code(error)));
            return;
        }
    };
    for source in &job.sources {
        if canceled(cancel) {
            return;
        }
        match scan_source(source, job, &destination, cancel, &mut scanned) {
            Ok((source, count)) => {
                counts.add(count);
                sources.push(source);
            }
            Err(reason) if !canceled(cancel) => {
                outcome.summary.failed += 1;
                outcome.failures.push((source.clone(), reason));
            }
            Err(_) => return,
        }
    }
    if sources.is_empty() {
        return;
    }
    let existing = match read_existing(&job.destination, sources.iter().filter_map(source_folder).collect(), cancel) {
        Ok(tree) => tree,
        Err(code) => {
            if !canceled(cancel) {
                fail_all(outcome, &job.destination, native::error_text(&job.destination, code));
            }
            return;
        }
    };
    let plan = match TransferPlan::prepare(job.operation, sources, job.destination.as_os_str(), existing) {
        Ok(plan) => plan,
        Err(error) => {
            fail_all(outcome, &job.destination, error.message().into());
            return;
        }
    };
    let progress = Progress::new(counts);
    let (stop, stopped) = mpsc::channel::<()>();
    thread::scope(|scope| {
        let progress_ref = &progress;
        scope.spawn(move || {
            while stopped.recv_timeout(REPORT_INTERVAL) == Err(mpsc::RecvTimeoutError::Timeout) {
                if !send(Event::Progress(progress_ref.snapshot(started))) {
                    break;
                }
            }
        });
        if let Some(items) = resolve(id, plan, job.sources.len(), counts.files, &scanned, cancel, send) {
            let execution_count = planned_count(&items, &scanned);
            progress.set_total(execution_count);
            let mut execution = Execution::new(id, job.operation, cancel, &progress, &scanned, outcome, items.len());
            for (top, item) in items.iter().enumerate() {
                execution.prepare(top, &item.paths, &item.action, false);
            }
            execution.finish(&job.destination, &items);
        }
        let _ = stop.send(());
    });
}

fn fail_all(outcome: &mut Outcome, path: &Path, reason: String) {
    outcome.summary.failed = outcome.summary.total;
    outcome.failures.push((path.to_owned(), reason));
}

fn resolve(
    id: JobId,
    plan: TransferPlan,
    total: usize,
    files: usize,
    scanned: &HashMap<PathBuf, Scanned>,
    cancel: &AtomicBool,
    send: &impl Fn(Event) -> bool,
) -> Option<Vec<PlannedItem>> {
    if canceled(cancel) {
        return None;
    }
    if plan.conflicts().is_empty() {
        return plan.resolve(ConflictAnswer::KeepBoth);
    }
    let conflicts = plan.conflicts().iter().take_while(|_| !canceled(cancel)).map(|item| ConflictFile {
        conflict: tana_core::fileops::Conflict {
            paths: item.paths.clone(),
            keep_both_name: item.keep_both_name.clone(),
        },
        source_modified: scanned[Path::new(&item.paths.source)].metadata.modified().ok(),
        destination_modified: fs::symlink_metadata(&item.paths.destination)
            .and_then(|metadata| metadata.modified()).ok(),
    }).collect();
    if canceled(cancel) {
        return None;
    }
    let (answer, receiver) = mpsc::channel();
    diag::log(&format!("op: conflict {id} {} of {total}", plan.conflicts().len()));
    let choice = if send(Event::Conflict { conflicts, total: total.max(files), answer }) {
        loop {
            if canceled(cancel) {
                break ConflictAnswer::Cancel;
            }
            match receiver.recv_timeout(REPORT_INTERVAL) {
                Ok(choice) => break choice,
                Err(mpsc::RecvTimeoutError::Disconnected) => break ConflictAnswer::Cancel,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    } else {
        ConflictAnswer::Cancel
    };
    let verb = match choice {
        ConflictAnswer::ReplaceAll => "replace",
        ConflictAnswer::KeepBoth => "keep",
        ConflictAnswer::SkipThese => "skip",
        ConflictAnswer::Cancel => {
            cancel.store(true, Relaxed);
            "cancel"
        }
    };
    diag::log(&format!("op: resolve {id} {verb}"));
    plan.resolve(choice)
}

fn canceled(cancel: &AtomicBool) -> bool {
    cancel.load(Relaxed)
}

#[derive(Clone, Copy, Default)]
struct Count {
    files: usize,
    bytes: u64,
}

impl Count {
    fn add(&mut self, other: Self) {
        self.files += other.files;
        self.bytes += other.bytes;
    }
}

struct Scanned {
    metadata: Metadata,
    children: Vec<OsString>,
    count: Count,
}

fn scan_source(
    path: &Path,
    job: &Job,
    destination: &Path,
    cancel: &AtomicBool,
    scanned: &mut HashMap<PathBuf, Scanned>,
) -> Result<(Source, Count), String> {
    if !path.is_absolute() {
        return Err(native::error_text(path, ERROR_INVALID_NAME.to_hresult()));
    }
    let metadata = fs::symlink_metadata(path).map_err(|error| native::error_text(path, native::io_code(error)))?;
    if native::is_link(path, &metadata).map_err(|error| native::error_text(path, error.code()))? {
        return Err(native::error_text(path, ERROR_NOT_SUPPORTED.to_hresult()));
    }
    let canonical = fs::canonicalize(path).map_err(|error| native::error_text(path, native::io_code(error)))?;
    if destination.ancestors().any(|ancestor| eq_name(ancestor.as_os_str(), canonical.as_os_str())) {
        let error = tana_core::fileops::TransferError::IntoItself(job.operation);
        return Err(error.message().into());
    }
    let name = path.file_name().ok_or("The source has no file or folder name")?;
    // 同じ場所を別の表記で開いている場合も, T1の同じフォルダーの規則に従う.
    let path = if canonical.parent().is_some_and(|parent| eq_name(parent.as_os_str(), destination.as_os_str())) {
        job.destination.join(name)
    } else {
        path.to_owned()
    };
    let (kind, count) = scan(&path, metadata, cancel, scanned)
        .map_err(|code| native::error_text(&path, code))?;
    Ok((Source { path: path.into_os_string(), kind }, count))
}

fn scan(
    path: &Path,
    metadata: Metadata,
    cancel: &AtomicBool,
    scanned: &mut HashMap<PathBuf, Scanned>,
) -> Result<(TreeKind, Count), HRESULT> {
    if canceled(cancel) {
        return Err(ERROR_CANCELLED.to_hresult());
    }
    if native::is_link(path, &metadata).map_err(|error| error.code())? {
        return Err(ERROR_NOT_SUPPORTED.to_hresult());
    }
    let mut children = Vec::new();
    let mut count = Count::default();
    let kind = if metadata.is_dir() {
        let mut entries = Vec::new();
        for entry in fs::read_dir(path).map_err(native::io_code)? {
            let entry = entry.map_err(native::io_code)?;
            let name = entry.file_name();
            let (kind, child_count) = scan(&entry.path(), entry.metadata().map_err(native::io_code)?, cancel, scanned)?;
            count.add(child_count);
            children.push(name.clone());
            entries.push(TreeEntry { name, kind });
        }
        TreeKind::Folder(entries)
    } else {
        count = Count { files: 1, bytes: metadata.len() };
        TreeKind::File
    };
    scanned.insert(path.to_owned(), Scanned { metadata, children, count });
    Ok((kind, count))
}

fn eq_name(a: &OsStr, b: &OsStr) -> bool {
    let a: Vec<_> = a.encode_wide().collect();
    let b: Vec<_> = b.encode_wide().collect();
    unsafe { CompareStringOrdinal(&a, &b, true) == CSTR_EQUAL }
}

fn source_folder(source: &Source) -> Option<(&OsStr, &[TreeEntry])> {
    match &source.kind {
        TreeKind::Folder(entries) => Some((Path::new(&source.path).file_name()?, entries)),
        TreeKind::File => None,
    }
}

fn planned_count(items: &[PlannedItem], scanned: &HashMap<PathBuf, Scanned>) -> Count {
    fn add_item(item: &PlannedItem, scanned: &HashMap<PathBuf, Scanned>, count: &mut Count) {
        match &item.action {
            TransferAction::Write | TransferAction::Replace => {
                count.add(scanned[Path::new(&item.paths.source)].count);
            }
            TransferAction::Merge(children) => {
                for child in children {
                    add_item(child, scanned, count);
                }
            }
            TransferAction::Unchanged | TransferAction::Skip => (),
        }
    }
    let mut count = Count::default();
    for item in items {
        add_item(item, scanned, &mut count);
    }
    count
}

fn read_existing<'a>(
    dir: &Path,
    folders: Vec<(&'a OsStr, &'a [TreeEntry])>,
    cancel: &AtomicBool,
) -> Result<Vec<TreeEntry>, HRESULT> {
    let mut matching: HashMap<OsString, Vec<&[TreeEntry]>> = HashMap::new();
    for (name, entries) in folders {
        matching.entry(case_key(name)).or_default().push(entries);
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(dir).map_err(native::io_code)? {
        if canceled(cancel) {
            return Err(ERROR_CANCELLED.to_hresult());
        }
        let entry = entry.map_err(native::io_code)?;
        let name = entry.file_name();
        let kind = if entry.file_type().map_err(native::io_code)?.is_dir() {
            match matching.remove(&case_key(&name)) {
                Some(sources) => {
                    let path = entry.path();
                    let metadata = entry.metadata().map_err(native::io_code)?;
                    if native::is_link(&path, &metadata).map_err(|error| error.code())? {
                        TreeKind::File
                    } else {
                        let children = sources.into_iter().flatten().filter_map(|entry| match &entry.kind {
                            TreeKind::Folder(children) => Some((entry.name.as_os_str(), children.as_slice())),
                            TreeKind::File => None,
                        });
                        TreeKind::Folder(read_existing(&path, children.collect(), cancel)?)
                    }
                }
                None => TreeKind::Folder(Vec::new()),
            }
        } else {
            TreeKind::File
        };
        names.push(TreeEntry { name, kind });
    }
    Ok(names)
}

struct Progress {
    files: AtomicUsize,
    bytes: AtomicU64,
    total_files: AtomicUsize,
    total_bytes: AtomicU64,
}

impl Progress {
    fn new(total: Count) -> Self {
        Self { files: AtomicUsize::new(0), bytes: AtomicU64::new(0), total_files: AtomicUsize::new(total.files), total_bytes: AtomicU64::new(total.bytes) }
    }

    fn set_total(&self, total: Count) {
        self.total_files.store(total.files, Relaxed);
        self.total_bytes.store(total.bytes, Relaxed);
    }

    fn complete(&self, count: Count) {
        self.files.fetch_add(count.files, Relaxed);
        self.bytes.fetch_add(count.bytes, Relaxed);
    }

    fn snapshot(&self, started: Instant) -> TransferProgress {
        let total = Count { files: self.total_files.load(Relaxed), bytes: self.total_bytes.load(Relaxed) };
        TransferProgress {
            files_done: self.files.load(Relaxed).min(total.files),
            files_total: total.files,
            bytes_done: self.bytes.load(Relaxed).min(total.bytes),
            bytes_total: total.bytes,
            elapsed: started.elapsed(),
        }
    }
}

#[derive(Default)]
struct Top {
    wrote: bool,
    failed: bool,
    canceled: bool,
}

struct FileJob {
    top: usize,
    paths: PathPair,
    size: u64,
    replace: bool,
    covered: bool,
}

struct Directory {
    top: usize,
    paths: PathPair,
    created: bool,
}

struct Execution<'a> {
    id: JobId,
    operation: Operation,
    cancel: &'a AtomicBool,
    progress: &'a Progress,
    scanned: &'a HashMap<PathBuf, Scanned>,
    outcome: &'a mut Outcome,
    tops: Vec<Top>,
    files: Vec<FileJob>,
    dirs: Vec<Directory>,
    moved_dirs: HashSet<PathBuf>,
    moved_dir_targets: HashSet<PathBuf>,
}

impl<'a> Execution<'a> {
    fn new(
        id: JobId,
        operation: Operation,
        cancel: &'a AtomicBool,
        progress: &'a Progress,
        scanned: &'a HashMap<PathBuf, Scanned>,
        outcome: &'a mut Outcome,
        total: usize,
    ) -> Self {
        Self {
            id, operation, cancel, progress, scanned, outcome,
            tops: (0..total).map(|_| Top::default()).collect(),
            files: Vec::new(),
            dirs: Vec::new(),
            moved_dirs: HashSet::new(),
            moved_dir_targets: HashSet::new(),
        }
    }

    fn prepare(&mut self, top: usize, paths: &PathPair, action: &TransferAction, covered: bool) {
        if canceled(self.cancel) {
            self.tops[top].canceled = true;
            return;
        }
        let source = Path::new(&paths.source);
        let target = Path::new(&paths.destination);
        let scanned = &self.scanned[source];
        match action {
            TransferAction::Unchanged => (),
            TransferAction::Skip => self.outcome.summary.skipped += 1,
            TransferAction::Merge(children) => {
                if let Err(error) = check_folder(target) {
                    self.fail(top, target, error.code());
                    return;
                }
                self.dirs.push(Directory { top, paths: paths.clone(), created: false });
                for PlannedItem { paths, action } in children {
                    self.prepare(top, paths, action, covered);
                }
            }
            TransferAction::Write if scanned.metadata.is_dir() => {
                if self.operation == Operation::Move {
                    match try_rename(source, target, false) {
                        Ok(true) => {
                            self.tops[top].wrote = true;
                            self.outcome.moved.push(paths.clone());
                            self.progress.complete(scanned.count);
                            return;
                        }
                        Ok(false) => (),
                        Err(error) => {
                            self.fail(top, source, error.code());
                            return;
                        }
                    }
                }
                if let Err(error) = native::create_directory(target) {
                    self.fail(top, target, error.code());
                    return;
                }
                self.tops[top].wrote = true;
                if !covered {
                    self.outcome.created.push(target.to_owned());
                }
                self.dirs.push(Directory { top, paths: paths.clone(), created: true });
                for name in &scanned.children {
                    let child = PathPair {
                        source: source.join(name).into_os_string(),
                        destination: target.join(name).into_os_string(),
                    };
                    self.prepare(top, &child, &TransferAction::Write, true);
                }
            }
            TransferAction::Write | TransferAction::Replace => self.files.push(FileJob {
                top, paths: paths.clone(), size: scanned.count.bytes,
                replace: *action == TransferAction::Replace, covered,
            }),
        }
    }

    fn finish(mut self, destination: &Path, items: &[PlannedItem]) {
        // 大きいファイルを先に割り当て, 同じストレージの種類は一度だけ問い合わせる.
        const BIG: u64 = 64 * 1024 * 1024;
        self.files.sort_by_key(|file| std::cmp::Reverse(if file.size >= BIG { file.size } else { 0 }));
        let lanes = worker_count(&self.files, destination);
        let next = AtomicUsize::new(0);
        let results = Mutex::new(Vec::new());
        thread::scope(|scope| {
            for _ in 0..lanes.min(self.files.len()) {
                scope.spawn(|| {
                    let mut completed = Vec::new();
                    while !canceled(self.cancel) {
                        let index = next.fetch_add(1, Relaxed);
                        let Some(file) = self.files.get(index) else { break };
                        let result = transfer_file(self.id, self.operation, file, self.cancel, self.progress);
                        completed.push((index, result));
                    }
                    results.lock().unwrap().extend(completed);
                });
            }
        });
        let mut results: Vec<_> = results.into_inner().unwrap();
        // 集計順をそろえ, ログの最初の失敗がスレッドの実行順に依存しないようにする.
        results.sort_unstable_by_key(|(index, _)| *index);
        let mut results = results.into_iter().peekable();
        for (index, file) in std::mem::take(&mut self.files).into_iter().enumerate() {
            if results.peek().is_some_and(|&(done, _)| done == index) {
                let (_, result) = results.next().unwrap();
                self.record(&file, result);
            } else {
                self.tops[file.top].canceled = true;
            }
        }
        for dir in std::mem::take(&mut self.dirs).into_iter().rev() {
            self.finish_dir(dir);
        }
        // 新規フォルダーごと戻せる場合は, 中の項目を個別の移動として数えない.
        self.outcome.moved.retain(|pair| Path::new(&pair.source).ancestors().skip(1)
            .all(|parent| !self.moved_dirs.contains(parent)));
        self.outcome.created.retain(|path| !self.moved_dir_targets.contains(path));
        self.outcome.removed_folders.reverse();
        for (top, item) in self.tops.into_iter().zip(items) {
            if top.failed {
                self.outcome.summary.failed += 1;
            } else if top.wrote && !top.canceled {
                self.outcome.summary.done += 1;
                self.outcome.written.push(PathBuf::from(&item.paths.destination));
            }
        }
    }

    fn record(&mut self, file: &FileJob, result: FileResult) {
        if result.written {
            self.tops[file.top].wrote = true;
            self.outcome.summary.replaced += usize::from(file.replace);
            if result.moved {
                self.outcome.moved.push(file.paths.clone());
            } else if !file.replace && !file.covered {
                self.outcome.created.push(file.paths.destination.clone().into());
            }
        }
        if let Some((path, code)) = result.error {
            if code == ERROR_CANCELLED.to_hresult() && canceled(self.cancel) {
                self.tops[file.top].canceled = true;
            } else {
                self.fail(file.top, &path, code);
            }
        }
    }

    fn finish_dir(&mut self, dir: Directory) {
        let source = Path::new(&dir.paths.source);
        let target = Path::new(&dir.paths.destination);
        if dir.created {
            let _ = native::set_directory_time(target, &self.scanned[source].metadata);
        }
        if self.operation != Operation::Move {
            return;
        }
        if canceled(self.cancel) {
            self.tops[dir.top].canceled = true;
            return;
        }
        // remove_dirは空のフォルダーだけを消す. 後から増えたファイルや飛ばしたファイルは残る.
        match fs::remove_dir(source) {
            Ok(()) => {
                self.tops[dir.top].wrote = true;
                if dir.created {
                    // 中身をすべて運べた新規フォルダーは, フォルダーごと元に戻す.
                    self.moved_dirs.insert(source.to_owned());
                    self.moved_dir_targets.insert(target.to_owned());
                    self.outcome.moved.push(dir.paths);
                } else {
                    self.outcome.removed_folders.push(source.to_owned());
                }
            }
            Err(error) if error.raw_os_error() == Some(ERROR_DIR_NOT_EMPTY.0 as i32) => (),
            Err(error) => self.fail(dir.top, source, native::io_code(error)),
        }
    }

    fn fail(&mut self, top: usize, path: &Path, code: HRESULT) {
        self.tops[top].failed = true;
        self.outcome.failures.push((path.to_owned(), native::error_text(path, code)));
    }
}

fn check_folder(path: &Path) -> windows::core::Result<()> {
    let metadata = fs::symlink_metadata(path).map_err(|error| Error::from_hresult(native::io_code(error)))?;
    if !metadata.is_dir() || native::is_link(path, &metadata)? {
        return Err(Error::from_hresult(ERROR_DIRECTORY.to_hresult()));
    }
    Ok(())
}

fn worker_count(files: &[FileJob], destination: &Path) -> usize {
    let cores = thread::available_parallelism().map_or(4, |count| count.get());
    let mut visited = HashSet::new();
    let mut lanes = cores.clamp(4, 16);
    let paths = std::iter::once(destination).chain(files.iter().map(|file| Path::new(&file.paths.source)));
    for path in paths {
        let Some(prefix) = path.components().next() else { continue };
        let key = prefix.as_os_str().to_string_lossy().to_uppercase();
        if visited.insert(key) {
            let count = native::drive_root(path).map_or(2, |root| native::lanes(&root, cores));
            lanes = lanes.min(count);
        }
    }
    lanes
}

#[derive(Default)]
struct FileResult {
    written: bool,
    moved: bool,
    error: Option<(PathBuf, HRESULT)>,
}

impl FileResult {
    fn failed(path: &Path, code: HRESULT) -> Self {
        Self { error: Some((path.to_owned(), code)), ..Self::default() }
    }
}

fn transfer_file(
    id: JobId,
    operation: Operation,
    job: &FileJob,
    cancel: &AtomicBool,
    progress: &Progress,
) -> FileResult {
    let source = Path::new(&job.paths.source);
    let target = Path::new(&job.paths.destination);
    if job.replace && native::same_file(source, target) {
        return FileResult::default();
    }
    if operation == Operation::Move {
        match try_rename(source, target, job.replace) {
            Ok(true) => {
                progress.complete(Count { files: 1, bytes: job.size });
                return FileResult { written: true, moved: true, error: None };
            }
            Ok(false) => (),
            Err(error) => {
                let path = if job.replace && native::is_in_use(error.code()) && native::locker_name(target).is_some() {
                    target
                } else {
                    source
                };
                return FileResult::failed(path, error.code());
            }
        }
    }
    let held = if operation == Operation::Move {
        match native::hold_source(source) {
            Ok(file) => Some(file),
            Err(error) => return FileResult::failed(source, native::io_code(error)),
        }
    } else {
        None
    };
    let staged = match Staged::create(target, id) {
        Ok(staged) => staged,
        Err(error) => return FileResult::failed(target, error.code()),
    };
    let bytes = CopyBytes { progress, transferred: std::cell::Cell::new(0), size: job.size };
    if let Err(error) = copy_file(source, &staged.path, cancel, &bytes) {
        let code = error.code();
        if canceled(cancel) && [ERROR_REQUEST_ABORTED, ERROR_CANCELLED, ERROR_OPERATION_ABORTED]
            .iter().any(|error| code == error.to_hresult()) {
            return FileResult::failed(source, ERROR_CANCELLED.to_hresult());
        }
        let path = if code == ERROR_SHARING_VIOLATION.to_hresult() { source } else { target };
        return FileResult::failed(path, code);
    }
    if canceled(cancel) {
        return FileResult::failed(source, ERROR_CANCELLED.to_hresult());
    }
    let removal = match held.as_ref().map(|held| verified_source(source, &staged.path, held)).transpose() {
        Ok(removal) => removal,
        Err(error) => return FileResult::failed(source, error.code()),
    };
    if canceled(cancel) {
        return FileResult::failed(source, ERROR_CANCELLED.to_hresult());
    }
    if let Err(error) = native::move_path(&staged.path, target, job.replace) {
        return FileResult::failed(target, error.code());
    }
    // ここからは1件の確定処理. コピーを置いたら, 検証済みの元を処理して結果を記録する.
    drop(held);
    progress.complete(Count { files: 1, bytes: job.size.saturating_sub(bytes.transferred.replace(0)) });
    if let Some(removal) = removal {
        if let Err(error) = native::remove_verified(removal) {
            return FileResult { written: true, moved: false, error: Some((source.to_owned(), error.code())) };
        }
    }
    FileResult { written: true, moved: operation == Operation::Move, error: None }
}

fn try_rename(source: &Path, target: &Path, replace: bool) -> windows::core::Result<bool> {
    match native::move_path(source, target, replace) {
        Ok(()) => Ok(true),
        Err(error) if error.code() == ERROR_NOT_SAME_DEVICE.to_hresult() => Ok(false),
        // ドライバーによって, 別ボリュームへのディレクトリの付け替えがアクセス拒否になる.
        Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => {
            let roots = target.parent().and_then(|parent| {
                Some((native::drive_root(source).ok()?, native::drive_root(parent).ok()?))
            });
            if roots.is_some_and(|(a, b)| !eq_name(a.as_os_str(), b.as_os_str())) {
                Ok(false)
            } else {
                Err(error)
            }
        }
        Err(error) => Err(error),
    }
}

fn verified_source(source: &Path, copy: &Path, held: &fs::File) -> windows::core::Result<fs::File> {
    let code = |error| Error::from_hresult(native::io_code(error));
    let removal = native::open_for_removal(source).map_err(code)?;
    let original = held.metadata().map_err(code)?;
    let copied = fs::metadata(copy).map_err(code)?;
    let original_time = original.modified().map_err(code)?;
    let copied_time = copied.modified().map_err(code)?;
    // FATなどでは更新日時の精度が異なるため, rustyfilesと同様に2秒まで許容する.
    let matching_time = original_time.duration_since(copied_time)
        .or_else(|_| copied_time.duration_since(original_time))
        .is_ok_and(|difference| difference <= Duration::from_secs(2));
    if original.len() != copied.len() || !matching_time || native::file_id(held)? != native::file_id(&removal)? {
        return Err(Error::from_hresult(ERROR_CRC.to_hresult()));
    }
    Ok(removal)
}

struct Staged {
    folder: PathBuf,
    path: PathBuf,
}

impl Staged {
    fn create(target: &Path, id: JobId) -> windows::core::Result<Self> {
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        let pid = std::process::id();
        loop {
            let serial = SEQUENCE.fetch_add(1, Relaxed);
            let folder = target.with_file_name(format!(".tana-{pid}-{id}-{serial}.tmp"));
            match native::create_directory(&folder) {
                Ok(()) => return Ok(Self { path: folder.join("data"), folder }),
                Err(error) if error.code() == ERROR_ALREADY_EXISTS.to_hresult() => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if let Ok(metadata) = fs::symlink_metadata(&self.path) {
            let mut permissions = metadata.permissions();
            if permissions.readonly() {
                permissions.set_readonly(false);
                let _ = fs::set_permissions(&self.path, permissions);
            }
            let _ = fs::remove_file(&self.path);
        }
        let _ = fs::remove_dir(&self.folder);
    }
}

struct CopyBytes<'a> {
    progress: &'a Progress,
    transferred: std::cell::Cell<u64>,
    size: u64,
}

impl CopyBytes<'_> {
    fn update(&self, transferred: u64) {
        let total = transferred.min(self.size).max(self.transferred.get());
        self.progress.bytes.fetch_add(total - self.transferred.replace(total), Relaxed);
    }
}

impl Drop for CopyBytes<'_> {
    fn drop(&mut self) {
        self.progress.bytes.fetch_sub(self.transferred.get(), Relaxed);
    }
}

struct CopyContext<'a> {
    cancel: &'a AtomicBool,
    bytes: &'a CopyBytes<'a>,
}

unsafe extern "system" fn on_chunk(
    message: *const COPYFILE2_MESSAGE,
    context: *const std::ffi::c_void,
) -> COPYFILE2_MESSAGE_ACTION {
    // CopyFile2が戻るまで, 呼び出し元のスタックに置いたcontextを使える.
    let (message, context) = unsafe { (&*message, &*context.cast::<CopyContext>()) };
    if message.Type == COPYFILE2_CALLBACK_CHUNK_FINISHED {
        context.bytes.update(unsafe { message.Info.ChunkFinished.uliTotalBytesTransferred });
    }
    if canceled(context.cancel) { COPYFILE2_PROGRESS_CANCEL } else { COPYFILE2_PROGRESS_CONTINUE }
}

fn copy_file(
    source: &Path,
    target: &Path,
    cancel: &AtomicBool,
    bytes: &CopyBytes,
) -> windows::core::Result<()> {
    let source = native::long_path(source);
    let target = native::long_path(target);
    let context = CopyContext { cancel, bytes };
    let parameters = COPYFILE2_EXTENDED_PARAMETERS {
        dwSize: size_of::<COPYFILE2_EXTENDED_PARAMETERS>() as u32,
        dwCopyFlags: COPY_FILE_FAIL_IF_EXISTS,
        pfCancel: std::ptr::null_mut(),
        pProgressRoutine: Some(on_chunk),
        pvCallbackContext: std::ptr::from_ref(&context).cast_mut().cast(),
    };
    unsafe { CopyFile2(PCWSTR(source.as_ptr()), PCWSTR(target.as_ptr()), Some(&parameters)) }
}
