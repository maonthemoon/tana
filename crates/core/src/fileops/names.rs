use super::case_key;
use crate::navigation::encoded;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::ops::Range;

pub fn keep_both_name<I, N>(name: &OsStr, directory: bool, existing: I) -> OsString
where
    I: IntoIterator<Item = N>,
    N: AsRef<OsStr>,
{
    let occupied = existing.into_iter().map(|name| case_key(name.as_ref())).collect();
    numbered_name(name, directory, &occupied)
}

pub fn new_folder_name<I, N>(existing: I) -> OsString
where
    I: IntoIterator<Item = N>,
    N: AsRef<OsStr>,
{
    let name = OsStr::new("New folder");
    let occupied: HashSet<_> = existing.into_iter().map(|name| case_key(name.as_ref())).collect();
    if occupied.contains(&case_key(name)) {
        numbered_name(name, true, &occupied)
    } else {
        name.to_os_string()
    }
}

pub(super) fn numbered_name(
    name: &OsStr,
    directory: bool,
    occupied: &HashSet<OsString>,
) -> OsString {
    let bytes = name.as_encoded_bytes();
    let (stem, extension) = bytes.split_at(extension_start(bytes, directory));
    for number in 2.. {
        let mut candidate = encoded(stem).to_os_string();
        candidate.push(format!(" ({number})"));
        candidate.push(encoded(extension));
        if !occupied.contains(&case_key(&candidate)) {
            return candidate;
        }
    }
    unreachable!()
}

fn extension_start(bytes: &[u8], directory: bool) -> usize {
    if directory {
        return bytes.len();
    }
    bytes
        .iter()
        .rposition(|&b| b == b'.')
        .filter(|&i| i > 0)
        .unwrap_or(bytes.len())
}

/// WindowsのEDITに渡す, UTF-16の選択範囲.
pub fn rename_selection(name: &str, directory: bool) -> Range<usize> {
    let end = extension_start(name.as_bytes(), directory);
    0..name[..end].encode_utf16().count()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RenameInput {
    Commit,
    Cancel,
}

pub enum RenameTrigger {
    Key { key: u16, modified: bool, composing: bool },
    OutsideClick,
}

impl RenameInput {
    pub fn from_trigger(trigger: RenameTrigger) -> Option<Self> {
        match trigger {
            RenameTrigger::OutsideClick
            | RenameTrigger::Key { key: 0x0D, modified: false, composing: false } => Some(Self::Commit),
            RenameTrigger::Key { key: 0x1B, modified: false, composing: false } => Some(Self::Cancel),
            _ => None,
        }
    }

    /// 入力欄を閉じるだけならNone, 書き換えるなら検証済みの名前を返す.
    pub fn new_name(self, original: &OsStr, input: &OsStr) -> Result<Option<OsString>, String> {
        if self == Self::Cancel || original == input {
            return Ok(None);
        }
        let name = validate_name(input.to_str().ok_or("Type a valid name")?)?;
        Ok((original != name).then(|| OsString::from(name)))
    }
}

/// 前後の空白を除いた名前か, 帯に出す文言を返す.
pub fn validate_name(input: &str) -> Result<&str, String> {
    let name = input.trim();
    if name.is_empty() {
        return Err("Type a name".into());
    }
    if name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(|c| c <= '\u{1f}')
    {
        return Err(r#"A name can't contain \ / : * ? " < > |"#.into());
    }
    if name.ends_with(['.', ' ']) {
        return Err("A name can't end with a dot or a space".into());
    }
    let base = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || matches!(base.as_bytes(), [b'C', b'O', b'M', b'1'..=b'9'] | [b'L', b'P', b'T', b'1'..=b'9'])
        || matches!(base.as_str(), "COM¹" | "COM²" | "COM³" | "LPT¹" | "LPT²" | "LPT³")
    {
        return Err(format!("{name} is reserved by Windows"));
    }
    Ok(name)
}
