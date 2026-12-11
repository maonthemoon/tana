//! フォルダーの移動履歴と絞り込み欄の文字.

use std::ffi::{OsStr, OsString};

#[derive(Debug, Eq, PartialEq)]
pub enum Backspace {
    Unchanged,
    FilterChanged,
    WentUp { select: String },
}

pub struct Navigation {
    current: OsString,
    back: Vec<OsString>,
    forward: Vec<OsString>,
    filter: String,
}

impl Navigation {
    /// 読み込み先として確定したフォルダーのパスで始める.
    pub fn new(folder: &str) -> Self {
        Self::with_path(OsStr::new(folder))
    }

    pub fn with_path(folder: &OsStr) -> Self {
        Self {
            current: normalize(folder),
            back: Vec::new(),
            forward: Vec::new(),
            filter: String::new(),
        }
    }

    pub fn current(&self) -> &str {
        self.current.to_str().expect("Unicode folder path")
    }

    pub fn current_path(&self) -> &OsStr {
        &self.current
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    pub fn set_filter(&mut self, text: impl Into<String>) {
        self.filter = text.into();
    }

    /// 存在を確認したフォルダーを履歴に加える.
    pub fn open(&mut self, folder: &str) -> bool {
        self.open_path(OsStr::new(folder))
    }

    pub fn open_path(&mut self, folder: &OsStr) -> bool {
        self.visit(normalize(folder))
    }

    fn visit(&mut self, folder: OsString) -> bool {
        if self.current == folder {
            return false;
        }
        self.back.push(std::mem::replace(&mut self.current, folder));
        self.forward.clear();
        self.filter.clear();
        true
    }

    pub fn back(&mut self) -> bool {
        let Some(folder) = self.back.pop() else {
            return false;
        };
        self.forward.push(std::mem::replace(&mut self.current, folder));
        self.filter.clear();
        true
    }

    pub fn forward(&mut self) -> bool {
        let Some(folder) = self.forward.pop() else {
            return false;
        };
        self.back.push(std::mem::replace(&mut self.current, folder));
        self.filter.clear();
        true
    }

    /// 移動先で選ぶ, 今までいたフォルダーの名前を返す.
    pub fn up(&mut self) -> Option<String> {
        self.up_path().map(|name| name.to_string_lossy().into_owned())
    }

    pub fn up_path(&mut self) -> Option<OsString> {
        let path = self.current.as_encoded_bytes();
        let root = root_len(path)?;
        if path.len() <= root {
            return None;
        }
        let separator = path.iter().rposition(|&byte| byte == b'\\')?;
        let name = encoded(&path[separator + 1..]).to_os_string();
        let parent = encoded(&path[..separator.max(root)]).to_os_string();
        self.visit(parent);
        Some(name)
    }

    pub fn erase_filter_char(&mut self) -> bool {
        self.filter.pop().is_some()
    }

    pub fn backspace(&mut self) -> Backspace {
        if self.erase_filter_char() {
            return Backspace::FilterChanged;
        }
        match self.up() {
            Some(select) => Backspace::WentUp { select },
            None => Backspace::Unchanged,
        }
    }
}

pub(crate) fn normalize(folder: &OsStr) -> OsString {
    let path: Vec<_> = folder.as_encoded_bytes()
        .iter().map(|&byte| if byte == b'/' { b'\\' } else { byte }).collect();
    let Some(root) = root_len(&path) else {
        return encoded(&path).to_os_string();
    };
    let mut parts = Vec::new();
    for part in path[root..].split(|&byte| byte == b'\\') {
        match part {
            b"" | b"." => {}
            b".." => { parts.pop(); }
            name => parts.push(name),
        }
    }
    let mut folder = encoded(&path[..root]).to_os_string();
    for part in parts {
        if !folder.as_encoded_bytes().ends_with(b"\\") {
            folder.push("\\");
        }
        folder.push(encoded(part));
    }
    folder
}

pub(crate) fn encoded(bytes: &[u8]) -> &OsStr {
    // OsStrのバイト列をASCIIの区切りで分けるか, ASCIIの区切りだけを置き換えている.
    unsafe { OsStr::from_encoded_bytes_unchecked(bytes) }
}

// ドライブの根は区切りも含む. UNCの根はサーバー名と共有名まで.
pub(crate) fn root_len(path: &[u8]) -> Option<usize> {
    let extended = path.strip_prefix(b"\\\\?\\");
    let unc = match extended {
        Some(rest) if rest.get(..4).is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"UNC\\")) => {
            Some((8, &rest[4..]))
        }
        Some(_) => None,
        None if !path.starts_with(b"\\\\.\\") => path.strip_prefix(b"\\\\").map(|rest| (2, rest)),
        None => None,
    };
    if let Some((prefix_len, rest)) = unc {
        let mut parts = rest.split(|&byte| byte == b'\\');
        let server = parts.next().filter(|name| !name.is_empty())?;
        let share = parts.next().filter(|name| !name.is_empty())?;
        return Some(prefix_len + server.len() + 1 + share.len());
    }
    let drive = extended.unwrap_or(path);
    match drive {
        [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic() => {
            Some(path.len() - drive.len() + 3)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::Navigation;

    #[test]
    fn navigation_resolves_parent_components_before_adding_history() {
        let mut navigation = Navigation::new(r"C:\start");

        assert!(navigation.open(r"C:\Windows\System32\.."));
        assert_eq!(navigation.current(), r"C:\Windows");
        assert_eq!(navigation.backspace(), super::Backspace::WentUp {
            select: "Windows".to_owned(),
        });
        assert_eq!(navigation.current(), r"C:\");
    }

    #[test]
    fn parent_components_cannot_move_above_drive_root() {
        let navigation = Navigation::new(r"C:\..");
        assert_eq!(navigation.current(), r"C:\");
    }

    #[test]
    fn parent_components_cannot_move_above_unc_share_root() {
        let navigation = Navigation::new(r"\\server\share\..");
        assert_eq!(navigation.current(), r"\\server\share");
    }
}
