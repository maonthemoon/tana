//! Favorites(F65〜F67, F105). フォルダーのパスの一覧(足した順).
//! 一覧を出すときにディスクやネットワークを読まないよう, 名前はパスの文字から作る.

use std::ffi::{OsStr, OsString};

use crate::fileops::case_key;
use crate::listing::{Dict, NameFilter};

mod dropdown;
pub use dropdown::{Dropdown, DropdownAction, DropdownKey};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Favorites {
    folders: Vec<String>,
}

impl Favorites {
    /// 重なったパスは最初の1つだけ残す.
    pub fn new(folders: impl IntoIterator<Item = String>) -> Self {
        let mut favorites = Self::default();
        for folder in folders {
            favorites.add(&folder);
        }
        favorites
    }

    pub fn folders(&self) -> &[String] {
        &self.folders
    }

    pub fn into_folders(self) -> Vec<String> {
        self.folders
    }

    pub fn len(&self) -> usize {
        self.folders.len()
    }

    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    /// 大文字小文字と末尾の`\`の違いは同じパスとみなす.
    pub fn position(&self, path: &str) -> Option<usize> {
        let key = path_key(path);
        self.folders.iter().position(|folder| path_key(folder) == key)
    }

    /// 最後に足す. 同じパスがあれば足さずに`false`.
    pub fn add(&mut self, path: &str) -> bool {
        if path.trim().is_empty() || self.position(path).is_some() {
            return false;
        }
        self.folders.push(path.to_owned());
        true
    }

    /// 外した位置を返す.
    pub fn remove(&mut self, path: &str) -> Option<usize> {
        let index = self.position(path)?;
        self.folders.remove(index);
        Some(index)
    }

    /// 1つ上へ. 動かした後の位置を返す. 先頭(と範囲の外)では何もしない.
    pub fn move_up(&mut self, index: usize) -> Option<usize> {
        if index == 0 || index >= self.folders.len() {
            return None;
        }
        self.folders.swap(index - 1, index);
        Some(index - 1)
    }

    /// 1つ下へ. 動かした後の位置を返す. 末尾(と範囲の外)では何もしない.
    pub fn move_down(&mut self, index: usize) -> Option<usize> {
        if index + 1 >= self.folders.len() {
            return None;
        }
        self.folders.swap(index, index + 1);
        Some(index + 1)
    }

    /// 表示名かパスが合う項目の位置. 空なら全部. ローマ字の照合は一覧の絞り込みと同じ.
    pub fn filter(&self, query: &str, dict: Option<&Dict>) -> Vec<usize> {
        let filter = NameFilter::new(query.trim(), dict);
        self.folders
            .iter()
            .enumerate()
            .filter(|(_, folder)| filter.matches_text(&display_name(folder)) || filter.matches_text(folder))
            .map(|(index, _)| index)
            .collect()
    }
}

/// パスの最後の名前. ドライブの根は`C:\`, `\\server\share`は`share`.
pub fn display_name(path: &str) -> String {
    let trimmed = trim_separators(path);
    if trimmed.is_empty() {
        return path.to_owned();
    }
    if is_drive(trimmed) {
        return format!("{trimmed}\\");
    }
    trimmed.rsplit(is_separator).next().filter(|name| !name.is_empty()).unwrap_or(trimmed).to_owned()
}

/// パスを含むフォルダーの表示名(`C:\a.txt`なら`C:\`). 親がなければ空.
pub fn parent_name(path: &str) -> String {
    let trimmed = trim_separators(path);
    match trimmed.rfind(is_separator) {
        Some(index) => {
            let parent = trim_separators(&trimmed[..index]);
            if parent.is_empty() { String::new() } else { display_name(parent) }
        }
        None => String::new(),
    }
}

/// 同じフォルダーかを比べる鍵. 大文字小文字と末尾の区切りの違いを無くす.
pub fn path_key(path: &str) -> OsString {
    case_key(OsStr::new(trim_separators(path.trim())))
}

fn trim_separators(path: &str) -> &str {
    path.trim_end_matches(is_separator)
}

fn is_separator(character: char) -> bool {
    character == '\\' || character == '/'
}

fn is_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn favorites(folders: &[&str]) -> Favorites {
        Favorites::new(folders.iter().map(|folder| folder.to_string()))
    }

    #[test]
    fn adds_in_order_and_skips_the_same_folder() {
        let mut list = favorites(&[]);
        assert!(list.add("C:\\Users\\you\\Downloads"));
        assert!(list.add("D:\\Work"));
        assert!(!list.add("c:\\users\\YOU\\downloads\\"));
        assert!(!list.add("D:\\WORK\\"));
        assert!(!list.add("  "));
        assert_eq!(list.folders(), ["C:\\Users\\you\\Downloads", "D:\\Work"]);
        assert_eq!(list.position("d:\\work"), Some(1));
    }

    #[test]
    fn removes_by_path_ignoring_case_and_trailing_separator() {
        let mut list = favorites(&["C:\\A", "C:\\B", "C:\\C"]);
        assert_eq!(list.remove("c:\\b\\"), Some(1));
        assert_eq!(list.remove("C:\\B"), None);
        assert_eq!(list.folders(), ["C:\\A", "C:\\C"]);
    }

    #[test]
    fn moving_stops_at_both_ends() {
        let mut list = favorites(&["A", "B", "C"]);
        assert_eq!(list.move_up(0), None);
        assert_eq!(list.move_down(2), None);
        assert_eq!(list.move_down(5), None);
        assert_eq!(list.move_up(5), None);
        assert_eq!(list.folders(), ["A", "B", "C"]);
        assert_eq!(list.move_down(0), Some(1));
        assert_eq!(list.folders(), ["B", "A", "C"]);
        assert_eq!(list.move_up(2), Some(1));
        assert_eq!(list.folders(), ["B", "C", "A"]);
        assert_eq!(favorites(&[]).move_down(0), None);
    }

    #[test]
    fn names_come_from_the_last_part_of_the_path() {
        assert_eq!(display_name("C:\\Users\\you\\Downloads"), "Downloads");
        assert_eq!(display_name("C:\\Users\\you\\Downloads\\"), "Downloads");
        assert_eq!(display_name("C:\\"), "C:\\");
        assert_eq!(display_name("d:"), "d:\\");
        assert_eq!(display_name("\\\\server\\share"), "share");
        assert_eq!(display_name("\\\\server\\share\\"), "share");
        assert_eq!(display_name("\\\\server\\share\\定例"), "定例");
    }

    #[test]
    fn parent_names() {
        assert_eq!(parent_name("C:\\Users\\you\\a.txt"), "you");
        assert_eq!(parent_name("C:\\a.txt"), "C:\\");
        assert_eq!(parent_name("\\\\server\\share\\a.txt"), "share");
        assert_eq!(parent_name("a.txt"), "");
    }

    #[test]
    fn filters_names_and_paths_with_romaji() {
        let list = favorites(&["C:\\Users\\you\\Downloads", "C:\\Users\\you\\Box\\共有\\定例", "\\\\server\\share"]);
        let dict = Dict::parse(";; okuri-nasi entries.\nていれい /定例/\nきょうゆう /共有/\n");
        assert_eq!(list.filter("", Some(&dict)), [0, 1, 2]);
        assert_eq!(list.filter("  ", None), [0, 1, 2]);
        assert_eq!(list.filter("down", None), [0]);
        assert_eq!(list.filter("teirei", Some(&dict)), [1]);
        // 表示名にない語でもパスに合えば出す
        assert_eq!(list.filter("kyouyuu", Some(&dict)), [1]);
        assert_eq!(list.filter("users", None), [0, 1]);
        assert_eq!(list.filter("SERVER", None), [2]);
        assert!(list.filter("nothing", Some(&dict)).is_empty());
    }
}
