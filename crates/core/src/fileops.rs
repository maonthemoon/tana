//! ファイル操作の事前確認, 表示文言, 元に戻す記録.

mod names;
mod report;
mod transfer;
#[cfg(test)]
mod tests;

pub use names::{
    keep_both_name, new_folder_name, rename_selection, validate_name, RenameInput, RenameTrigger,
};
pub use report::{
    conflict_date, conflict_text, copy_paths, recycle_selection, recycle_status, TransferChanges,
    TransferProgress, TransferResult, UndoAction, UndoRecord, UndoStack, UndoUnavailable,
};
pub use transfer::{
    drop_destination, drop_operation, Conflict, ConflictAnswer, PlannedItem, Source, TransferAction, TransferError,
    TransferPlan, TreeEntry, TreeKind,
};

use crate::navigation::{encoded, root_len};
use std::ffi::{OsStr, OsString};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Copy,
    Move,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClipboardCommand {
    Copy,
    Cut,
    Paste,
    CopyPaths,
}

impl ClipboardCommand {
    pub fn from_key(list_focused: bool, key: u16, ctrl: bool, shift: bool, alt: bool) -> Option<Self> {
        if !list_focused || !ctrl || alt {
            // EDITに届く文字のショートカットはWindowsに任せる.
            return None;
        }
        match (key, shift) {
            (0x43, false) => Some(Self::Copy), // C
            (0x58, false) => Some(Self::Cut), // X
            (0x56, false) => Some(Self::Paste), // V
            (0x43, true) => Some(Self::CopyPaths),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PathPair {
    pub source: OsString,
    pub destination: OsString,
}

pub fn case_key(text: &OsStr) -> OsString {
    if let Some(text) = text.to_str() {
        let folded: String = text
            .chars()
            .map(|character| {
                let mut uppercase = character.to_uppercase();
                let first = uppercase.next().unwrap_or(character);
                if uppercase.next().is_none() { first } else { character }
            })
            .collect();
        return folded.into();
    }
    let folded = text.as_encoded_bytes().to_ascii_lowercase();
    // Unicodeにできない部分も, ASCIIの大小を変えるだけでそのまま保つ.
    encoded(&folded).to_os_string()
}

// normalizeでそろえたパスから, 大小文字と長いパス用の接頭辞をそろえた比較用の文字を作る.
fn path_key(path: &OsStr) -> OsString {
    let bytes = path.as_encoded_bytes();
    if let Some(rest) = bytes.strip_prefix(b"\\\\?\\") {
        if rest
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"UNC\\"))
        {
            let mut unc = OsString::from("\\\\");
            unc.push(encoded(&rest[4..]));
            return case_key(&unc);
        }
        if root_len(rest).is_some() {
            return case_key(encoded(rest));
        }
    }
    case_key(path)
}

pub(crate) fn split_path(path: &OsStr) -> (&OsStr, &OsStr) {
    let bytes = path.as_encoded_bytes();
    let root = root_len(bytes).unwrap_or(0);
    let separator = |b| matches!(b, b'\\' | b'/');
    let end = bytes
        .iter()
        .rposition(|&b| !separator(b))
        .map_or(0, |i| i + 1);
    if end <= root {
        return (path, OsStr::new(""));
    }
    let split = bytes[..end].iter().rposition(|&b| separator(b));
    let parent_end = split.map_or(0, |i| i.max(root));
    let name_start = split.map_or(0, |i| i + 1);
    (
        encoded(&bytes[..parent_end]),
        encoded(&bytes[name_start..end]),
    )
}

fn path_label(path: &OsStr) -> &OsStr {
    let (_, name) = split_path(path);
    if name.is_empty() {
        // UNCの根では共有名, ドライブの根ではドライブ文字とコロンを出す.
        return path
            .as_encoded_bytes()
            .rsplit(|&b| matches!(b, b'\\' | b'/'))
            .find(|part| !part.is_empty())
            .map_or(name, encoded);
    }
    name
}

pub(crate) fn join_path(folder: &OsStr, name: &OsStr) -> OsString {
    let mut path = folder.to_os_string();
    if !matches!(folder.as_encoded_bytes().last(), Some(b'\\' | b'/')) {
        path.push("\\");
    }
    path.push(name);
    path
}
