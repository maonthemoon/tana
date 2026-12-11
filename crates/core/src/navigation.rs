//! フォルダーの移動履歴と絞り込み欄の文字.

use hikidashi_core::pathlike::split_name;

#[derive(Debug, Eq, PartialEq)]
pub enum Backspace {
    Unchanged,
    FilterChanged,
    WentUp { select: String },
}

pub struct Navigation {
    current: String,
    back: Vec<String>,
    forward: Vec<String>,
    filter: String,
}

impl Navigation {
    /// 読み込み先として確定したフォルダーのパスで始める.
    pub fn new(folder: &str) -> Self {
        Self {
            current: normalize(folder),
            back: Vec::new(),
            forward: Vec::new(),
            filter: String::new(),
        }
    }

    pub fn current(&self) -> &str {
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
        self.visit(normalize(folder))
    }

    fn visit(&mut self, folder: String) -> bool {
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
        let root = root_len(&self.current)?;
        if self.current.len() <= root {
            return None;
        }
        let (name, parent) = split_name(&self.current);
        let name = name.to_owned();
        let parent = self.current[..parent.len().max(root)].to_owned();
        self.visit(parent);
        Some(name)
    }

    pub fn backspace(&mut self) -> Backspace {
        if self.filter.pop().is_some() {
            return Backspace::FilterChanged;
        }
        match self.up() {
            Some(select) => Backspace::WentUp { select },
            None => Backspace::Unchanged,
        }
    }
}

fn normalize(folder: &str) -> String {
    let mut folder = folder.replace('/', "\\");
    if let Some(root) = root_len(&folder) {
        let prefix = folder[..root].to_owned();
        let mut parts = Vec::new();
        for part in folder[root..].split('\\') {
            match part {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                name => parts.push(name.to_owned()),
            }
        }
        folder = prefix;
        for part in parts {
            if !folder.ends_with('\\') {
                folder.push('\\');
            }
            folder.push_str(&part);
        }
    }
    folder
}

// ドライブの根は区切りも含む. UNCの根はサーバー名と共有名まで.
fn root_len(path: &str) -> Option<usize> {
    let extended = path.strip_prefix(r"\\?\");
    let unc = match extended {
        Some(rest) if rest.get(..4).is_some_and(|prefix| prefix.eq_ignore_ascii_case("UNC\\")) => {
            Some((8, &rest[4..]))
        }
        Some(_) => None,
        None if !path.starts_with(r"\\.\") => path.strip_prefix(r"\\").map(|rest| (2, rest)),
        None => None,
    };
    if let Some((prefix_len, rest)) = unc {
        let mut parts = rest.split('\\');
        let server = parts.next().filter(|name| !name.is_empty())?;
        let share = parts.next().filter(|name| !name.is_empty())?;
        return Some(prefix_len + server.len() + 1 + share.len());
    }
    let drive = extended.unwrap_or(path);
    match drive.as_bytes() {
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
