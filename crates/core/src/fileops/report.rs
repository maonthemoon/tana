use super::{path_label, Operation, PathPair};
use crate::listing::{size_text, LocalDateTime};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::time::Duration;

impl Operation {
    pub fn clipboard_status(self, count: usize) -> String {
        match self {
            Self::Copy => format!("{} copied", item_count(count)),
            Self::Move => format!("{count} items cut"),
        }
    }

    fn ongoing(self) -> &'static str {
        match self {
            Self::Copy => "Copying",
            Self::Move => "Moving",
        }
    }

    fn past(self) -> &'static str {
        match self {
            Self::Copy => "Copied",
            Self::Move => "Moved",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TransferProgress {
    pub files_done: usize,
    pub files_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub elapsed: Duration,
}

impl TransferProgress {
    pub fn text(&self, operation: Operation, destination: &OsStr) -> (String, String) {
        let title = format!(
            "{} to {}",
            operation.ongoing(),
            path_label(destination).to_string_lossy(),
        );
        let current = self.files_done.saturating_add(1).min(self.files_total);
        let mut line = format!(
            "{current} of {} · {} of {}",
            self.files_total, size_text(self.bytes_done), size_text(self.bytes_total),
        );
        if self.elapsed >= Duration::from_secs(1) && self.bytes_done > 0 {
            let remaining_bytes = self.bytes_total.saturating_sub(self.bytes_done);
            let seconds =
                self.elapsed.as_secs_f64() * remaining_bytes as f64 / self.bytes_done as f64;
            let remaining = if seconds < 60.0 {
                format!("{:.0} s", seconds.ceil())
            } else {
                format!("{:.0} min", (seconds / 60.0).ceil())
            };
            line.push_str(&format!(" · about {remaining} left"));
        }
        (title, line)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TransferResult {
    pub done: usize,
    pub total: usize,
    pub replaced: usize,
    pub skipped: usize,
    pub failed: usize,
    pub first_failure: Option<String>,
    pub canceled: bool,
}

impl TransferResult {
    pub fn notification_text(&self, operation: Operation, destination: &OsStr) -> (String, String) {
        let verb = operation.past();
        if self.canceled {
            return (
                "Canceled".into(),
                format!("{verb} {} of {} items", self.done, self.total),
            );
        }
        let title = format!("{verb} to {}", path_label(destination).to_string_lossy());
        let mut line = item_count(self.done);
        self.append_counts(&mut line);
        (title, line)
    }

    pub fn status_text(&self, operation: Operation, destination: &OsStr) -> String {
        let verb = operation.past();
        if self.canceled {
            return format!(
                "Canceled · {} {} of {} items",
                verb.to_ascii_lowercase(),
                self.done,
                self.total,
            );
        }
        let mut text = format!(
            "{verb} {} to {}",
            item_count(self.done),
            path_label(destination).to_string_lossy(),
        );
        self.append_counts(&mut text);
        if let Some(reason) = self.first_failure.as_deref().filter(|_| self.failed > 0) {
            text.push_str(": ");
            text.push_str(reason);
        }
        text
    }

    fn append_counts(&self, text: &mut String) {
        if self.replaced > 0 {
            text.push_str(&format!(" ({} replaced)", self.replaced));
        }
        append_skipped(text, self.skipped);
        if self.failed > 0 {
            text.push_str(&format!(" · {} failed", self.failed));
        }
    }
}

fn item_count(count: usize) -> String {
    if count == 1 {
        "1 item".into()
    } else {
        format!("{count} items")
    }
}

fn append_skipped(text: &mut String, skipped: usize) {
    if skipped > 0 {
        text.push_str(&format!(" ({skipped} skipped)"));
    }
}

pub fn conflict_text(
    count: usize,
    total: usize,
    destination: &OsStr,
    example: &OsStr,
) -> (String, String, String) {
    let title = if count == 1 {
        "1 file already exists".into()
    } else {
        format!("{count} files already exist")
    };
    let body = format!(
        "{count} of {total} files already exist in {}.",
        path_label(destination).to_string_lossy(),
    );
    let hint = format!("Keep both names the copy like {}.", example.to_string_lossy());
    (title, body, hint)
}

pub fn conflict_date(date: Option<LocalDateTime>, current_year: i32) -> String {
    let Some(LocalDateTime { year, month, day, .. }) = date else {
        return "—".into();
    };
    if year == current_year {
        format!("{month}/{day:02}")
    } else {
        format!("{year:04}/{month:02}/{day:02}")
    }
}

/// 選択したフルパスを, 選択の順番のままクリップボード用の文字にする.
pub fn copy_paths(paths: &[impl AsRef<OsStr>]) -> Option<(OsString, String)> {
    let (first, rest) = paths.split_first()?;
    let mut text = first.as_ref().to_os_string();
    for path in rest {
        text.push("\r\n");
        text.push(path.as_ref());
    }
    let status = if rest.is_empty() {
        "Copied path".into()
    } else {
        format!("Copied {} paths", paths.len())
    };
    Some((text, status))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UndoAction {
    Copy {
        destination: OsString,
        created: Vec<OsString>,
    },
    Move {
        entries: Vec<PathPair>,
        removed_folders: Vec<OsString>,
    },
    Rename(PathPair),
    Recycle(Vec<PathPair>),
}

pub fn recycle_status(moved: usize, no_bin: bool, failure: Option<&str>) -> String {
    if no_bin {
        return "No Recycle Bin on this drive · nothing was deleted".into();
    }
    let mut text = format!("Moved {} to the Recycle Bin", item_count(moved));
    if let Some(reason) = failure {
        if moved == 0 {
            return format!("Can't move to the Recycle Bin: {reason}");
        }
        text.push_str(&format!(" · {reason}"));
    }
    text
}

/// 消えた最初の行の次に残っている行を選ぶ. 末尾なら前の行を選ぶ.
pub fn recycle_selection<'a>(rows: &'a [OsString], removed: &HashSet<&OsStr>) -> Option<&'a OsStr> {
    let index = rows.iter().position(|name| removed.contains(name.as_os_str()))?;
    rows[index + 1..].iter().chain(rows[..index].iter().rev())
        .find(|name| !removed.contains(name.as_os_str()))
        .map(OsString::as_os_str)
}

impl UndoAction {
    /// 失敗して飛ばした項目の数は, 戻す処理をした呼び出し側から受け取る.
    pub fn completion_text(&self, skipped: usize) -> String {
        // 1件も戻せなかったときは, 戻ったように読めないよう別の文言にする
        let total = self.item_total();
        if total > 0 && skipped >= total {
            return format!("Nothing was undone: {skipped} skipped");
        }
        let mut text = match self {
            Self::Copy { destination, created } => format!(
                "Undid: copy to {} ({} items to the Recycle Bin)",
                path_label(destination).to_string_lossy(),
                created.len().saturating_sub(skipped),
            ),
            Self::Move { entries, removed_folders } => {
                let name = match (entries.as_slice(), removed_folders.as_slice()) {
                    ([], [folder]) => path_label(folder).to_string_lossy().into_owned(),
                    ([], folders) => item_count(folders.len().saturating_sub(skipped)),
                    _ => undo_items(entries, skipped),
                };
                let parent = entries
                    .first()
                    .map(|entry| entry.source.as_os_str())
                    .or_else(|| removed_folders.first().map(OsString::as_os_str))
                    .map(|source| super::split_path(source).0)
                    .unwrap_or_default();
                format!(
                    "Undid: moved {name} back to {}",
                    path_label(parent).to_string_lossy(),
                )
            }
            Self::Rename(pair) => format!(
                "Undid: renamed {} back to {}",
                path_label(&pair.destination).to_string_lossy(),
                path_label(&pair.source).to_string_lossy(),
            ),
            Self::Recycle(entries) => format!(
                "Undid: restored {} from the Recycle Bin",
                undo_items(entries, skipped),
            ),
        };
        append_skipped(&mut text, skipped);
        text
    }
}

impl UndoAction {
    /// 戻す対象の数. 飛ばした数と比べ, 1件も戻せなかったかを見るのに使う.
    fn item_total(&self) -> usize {
        match self {
            Self::Copy { created, .. } => created.len(),
            Self::Move { entries, removed_folders } if entries.is_empty() => removed_folders.len(),
            Self::Move { entries, .. } => entries.len(),
            Self::Rename(_) => 1,
            Self::Recycle(entries) => entries.len(),
        }
    }
}

fn undo_items(entries: &[PathPair], skipped: usize) -> String {
    if let [entry] = entries {
        return path_label(&entry.source).to_string_lossy().into_owned();
    }
    item_count(entries.len().saturating_sub(skipped))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UndoRecord {
    pub operation_id: u64,
    pub action: UndoAction,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UndoUnavailable {
    Replaced,
    Empty,
}

impl UndoUnavailable {
    pub fn message(self) -> &'static str {
        match self {
            Self::Replaced => "Undo is not available: files were replaced",
            Self::Empty => "Nothing to undo",
        }
    }
}

#[derive(Default)]
pub struct TransferChanges {
    pub created: Vec<OsString>,
    pub moved: Vec<PathPair>,
    pub removed_folders: Vec<OsString>,
}

#[derive(Default)]
pub struct UndoStack {
    records: Vec<(Option<usize>, Option<UndoRecord>)>,
}

impl UndoStack {
    pub fn push(&mut self, record: UndoRecord, replaced: bool) {
        self.push_for(None, record, replaced);
    }

    pub fn push_for(&mut self, pane: Option<usize>, record: UndoRecord, replaced: bool) {
        self.records.push((pane, (!replaced).then_some(record)));
    }

    pub fn record_transfer(
        &mut self,
        operation_id: u64,
        operation: Operation,
        destination: OsString,
        changes: TransferChanges,
        replaced: bool,
    ) {
        self.record_transfer_for(None, operation_id, operation, destination, changes, replaced);
    }

    pub fn record_transfer_for(
        &mut self,
        pane: Option<usize>,
        operation_id: u64,
        operation: Operation,
        destination: OsString,
        changes: TransferChanges,
        replaced: bool,
    ) {
        let TransferChanges { created, moved, removed_folders } = changes;
        // 途中で止めた操作も, 実際に書き込んだものは戻せるようにする.
        let action = match operation {
            Operation::Copy if replaced || !created.is_empty() => UndoAction::Copy { destination, created },
            Operation::Move if replaced || !moved.is_empty() || !removed_folders.is_empty() => {
                UndoAction::Move { entries: moved, removed_folders }
            }
            _ => return,
        };
        self.push_for(pane, UndoRecord { operation_id, action }, replaced);
    }

    pub fn pop(&mut self) -> Result<UndoRecord, UndoUnavailable> {
        self.pop_matching(|_| true)
    }

    pub fn pop_for(&mut self, pane: usize) -> Result<UndoRecord, UndoUnavailable> {
        self.pop_matching(|owner| owner.is_none_or(|owner| owner == pane))
    }

    fn pop_matching(&mut self, matches: impl Fn(Option<usize>) -> bool) -> Result<UndoRecord, UndoUnavailable> {
        let index = self.records.iter().rposition(|(owner, _)| matches(*owner));
        let Some(index) = index else { return Err(UndoUnavailable::Empty) };
        self.records.remove(index).1.ok_or(UndoUnavailable::Replaced)
    }
}

#[cfg(test)]
mod undo_stack_tests {
    use super::*;

    fn record(operation_id: u64) -> UndoRecord {
        UndoRecord {
            operation_id,
            action: UndoAction::Rename(PathPair {
                source: "old.txt".into(),
                destination: "new.txt".into(),
            }),
        }
    }

    #[test]
    fn pane_undo_skips_newer_records_from_other_panes() {
        let mut undo = UndoStack::default();
        undo.push_for(Some(1), record(1), false);
        undo.push_for(Some(2), record(2), false);

        assert_eq!(undo.pop_for(1).unwrap().operation_id, 1);
        assert_eq!(undo.pop_for(2).unwrap().operation_id, 2);
    }
}
