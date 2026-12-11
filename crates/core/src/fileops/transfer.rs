use super::names::numbered_name;
use super::{case_key, join_path, path_key, split_path, Operation, PathPair};
use crate::listing::Entry;
use crate::navigation::{encoded, normalize, root_len};
use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

#[derive(Debug, Eq, PartialEq)]
pub enum TreeKind {
    File,
    Folder(Vec<TreeEntry>),
}

impl TreeKind {
    fn is_folder(&self) -> bool {
        matches!(self, Self::Folder(_))
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct TreeEntry {
    /// 親のパスを含まない, 1つの名前.
    pub name: OsString,
    pub kind: TreeKind,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Source {
    /// コピー・移動する項目のフルパス.
    pub path: OsString,
    pub kind: TreeKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConflictAnswer {
    ReplaceAll,
    KeepBoth,
    SkipThese,
    Cancel,
}

#[derive(Debug, Eq, PartialEq)]
pub enum TransferError {
    IntoItself(Operation),
    MissingSourceName(OsString),
}

impl TransferError {
    pub fn message(&self) -> &'static str {
        match self {
            Self::IntoItself(Operation::Copy) => "Can't copy a folder into itself",
            Self::IntoItself(Operation::Move) => "Can't move a folder into itself",
            Self::MissingSourceName(_) => "The source has no file or folder name",
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct Conflict {
    pub paths: PathPair,
    pub keep_both_name: OsString,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedItem {
    pub paths: PathPair,
    pub action: TransferAction,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TransferAction {
    /// 行き先に新しく作る. 事前確認後に同名の項目ができても上書きしない.
    Write,
    Replace,
    /// 既存のフォルダーを使い, 指定した中身だけを処理する.
    Merge(Vec<PlannedItem>),
    Skip,
    Unchanged,
}

#[derive(Debug)]
pub struct TransferPlan {
    items: Vec<PendingItem>,
    conflicts: Vec<Conflict>,
}

#[derive(Debug)]
struct PendingItem {
    paths: PathPair,
    action: PendingAction,
}

#[derive(Debug)]
enum PendingAction {
    Write,
    Conflict { alternate: OsString },
    Merge(Vec<PendingItem>),
    Unchanged,
}

impl TransferPlan {
    /// 取得済みの名前を使い, ディスクに触れずに行き先と確認が必要な項目を決める.
    pub fn prepare(
        operation: Operation,
        sources: Vec<Source>,
        destination: &OsStr,
        existing: Vec<TreeEntry>,
    ) -> Result<Self, TransferError> {
        let destination_key = path_key(&normalize(destination));
        let mut entries = Vec::with_capacity(sources.len());
        for Source { path, kind } in sources {
            let normalized = normalize(&path);
            let source_key = path_key(&normalized);
            if kind.is_folder() && is_same_or_descendant(&source_key, &destination_key) {
                return Err(TransferError::IntoItself(operation));
            }
            let (_, name) = split_path(&normalized);
            if name.is_empty() {
                return Err(TransferError::MissingSourceName(path));
            }
            let (parent, _) = split_path(&source_key);
            let same_folder = parent == destination_key;
            let name = name.to_os_string();
            entries.push((path, TreeEntry { name, kind }, same_folder));
        }

        let mut conflicts = Vec::new();
        let items = prepare_level(operation, entries, destination, existing, &mut conflicts);
        Ok(Self { items, conflicts })
    }

    pub fn conflicts(&self) -> &[Conflict] {
        &self.conflicts
    }

    /// Cancelなら操作全体を取りやめる. Mergeの中だけ個別の行き先を持つ.
    pub fn resolve(self, answer: ConflictAnswer) -> Option<Vec<PlannedItem>> {
        if answer == ConflictAnswer::Cancel {
            return None;
        }
        Some(resolve_items(self.items, answer))
    }
}

fn prepare_level(
    operation: Operation,
    entries: Vec<(OsString, TreeEntry, bool)>,
    destination: &OsStr,
    existing: Vec<TreeEntry>,
    conflicts: &mut Vec<Conflict>,
) -> Vec<PendingItem> {
    let mut existing: HashMap<_, _> = existing
        .into_iter()
        .map(|entry| (case_key(&entry.name), entry))
        .collect();
    // 連番の候補が, 後から処理する項目の本来の名前と重ならないようにする.
    let mut occupied: HashSet<_> = existing
        .keys()
        .cloned()
        .chain(entries.iter().map(|(_, entry, _)| case_key(&entry.name)))
        .collect();
    let mut claimed = HashSet::new();
    let mut items = Vec::with_capacity(entries.len());
    for (source, TreeEntry { name, kind }, same_folder) in entries {
        let name_key = case_key(&name);
        let mut paths = PathPair {
            source,
            destination: join_path(destination, &name),
        };
        let action = if same_folder && operation == Operation::Move {
            PendingAction::Unchanged
        } else if same_folder || !claimed.insert(name_key.clone()) {
            // 元が複数のフォルダーにあるときも, 先に書く元とは別の名前を使う.
            paths.destination = alternate_path(destination, &name, kind.is_folder(), &mut occupied);
            PendingAction::Write
        } else if let Some(old) = existing.remove(&name_key) {
            paths.destination = join_path(destination, &old.name);
            match (kind, old.kind) {
                (TreeKind::Folder(children), TreeKind::Folder(old_children)) => {
                    let children = children
                        .into_iter()
                        .map(|entry| (join_path(&paths.source, &entry.name), entry, false))
                        .collect();
                    PendingAction::Merge(prepare_level(
                        operation, children, &paths.destination, old_children, conflicts,
                    ))
                }
                (TreeKind::File, TreeKind::File) => {
                    let alternate = alternate_path(destination, &name, false, &mut occupied);
                    let (_, keep_both_name) = split_path(&alternate);
                    conflicts.push(Conflict {
                        paths: paths.clone(),
                        keep_both_name: keep_both_name.to_os_string(),
                    });
                    PendingAction::Conflict { alternate }
                }
                (kind, _) => {
                    paths.destination = alternate_path(destination, &name, kind.is_folder(), &mut occupied);
                    PendingAction::Write
                }
            }
        } else {
            PendingAction::Write
        };
        items.push(PendingItem { paths, action });
    }
    items
}

fn alternate_path(
    folder: &OsStr,
    name: &OsStr,
    directory: bool,
    occupied: &mut HashSet<OsString>,
) -> OsString {
    let alternate = numbered_name(name, directory, occupied);
    occupied.insert(case_key(&alternate));
    join_path(folder, &alternate)
}

fn resolve_items(items: Vec<PendingItem>, answer: ConflictAnswer) -> Vec<PlannedItem> {
    items
        .into_iter()
        .map(|PendingItem { mut paths, action }| {
            let action = match action {
                PendingAction::Write => TransferAction::Write,
                PendingAction::Unchanged => TransferAction::Unchanged,
                PendingAction::Merge(children) => {
                    TransferAction::Merge(resolve_items(children, answer))
                }
                PendingAction::Conflict { alternate } => match answer {
                    ConflictAnswer::ReplaceAll => TransferAction::Replace,
                    ConflictAnswer::KeepBoth => {
                        paths.destination = alternate;
                        TransferAction::Write
                    }
                    ConflictAnswer::SkipThese => TransferAction::Skip,
                    ConflictAnswer::Cancel => unreachable!("resolve handles cancellation first"),
                },
            };
            PlannedItem { paths, action }
        })
        .collect()
}

fn is_same_or_descendant(folder: &OsStr, target: &OsStr) -> bool {
    let folder = folder.as_encoded_bytes();
    let target = target.as_encoded_bytes();
    target.strip_prefix(folder).is_some_and(|rest| {
        rest.is_empty() || folder.ends_with(b"\\") || rest.starts_with(b"\\")
    })
}

/// 一覧の外は受け付けず, フォルダーの行だけはその中へ落とす.
pub fn drop_destination(folder: &Path, hit: Option<usize>, rows: &[impl Borrow<Entry>]) -> Option<PathBuf> {
    let index = hit?;
    let directory = rows.get(index).map(Borrow::borrow).filter(|entry| entry.attributes.directory);
    Some(directory.map_or_else(|| folder.to_path_buf(), |entry| folder.join(&entry.name)))
}

/// Ctrl+Shiftはリンクを指定するため, コピー・移動の効果を返さない.
pub fn drop_operation(
    sources: &[impl AsRef<OsStr>],
    destination: &OsStr,
    ctrl: bool,
    shift: bool,
) -> Option<Operation> {
    if sources.is_empty() || (ctrl && shift) {
        return None;
    }
    if ctrl {
        return Some(Operation::Copy);
    }
    if shift {
        return Some(Operation::Move);
    }
    let destination = path_key(&normalize(destination));
    let same_volume = volume(&destination).is_some_and(|destination_volume| {
        sources.iter().all(|source| {
            let source = path_key(&normalize(source.as_ref()));
            volume(&source) == Some(destination_volume)
        })
    });
    Some(if same_volume { Operation::Move } else { Operation::Copy })
}

fn volume(path: &OsStr) -> Option<&OsStr> {
    let bytes = path.as_encoded_bytes();
    Some(encoded(&bytes[..root_len(bytes)?]))
}
