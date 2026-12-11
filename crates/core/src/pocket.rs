//! ポケット(F14, F21, F30, F56, F58〜F60, F105). 棚全体で1つ. 棚が動いている間だけ覚える.

use std::ffi::{OsStr, OsString};

use crate::favorites::{display_name, parent_name};
use crate::fileops::{case_key, PathPair};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PocketItem {
    /// フルパス.
    pub path: OsString,
    pub folder: bool,
    /// 元のフォルダーの名前. 移動で貼ったら移動先のフォルダーの名前.
    pub origin: String,
    /// 移動で貼って場所が変わった(F58).
    pub moved: bool,
    /// 確かめたときに見つからなかった(F59).
    pub missing: bool,
}

impl PocketItem {
    fn new(path: OsString, folder: bool) -> Self {
        let origin = parent_name(&path.to_string_lossy());
        Self { path, folder, origin, moved: false, missing: false }
    }

    pub fn name(&self) -> String {
        display_name(&self.path.to_string_lossy())
    }

    /// 行の下の小さい文字.
    pub fn subtitle(&self) -> String {
        let mut text = format!("from {}", self.origin);
        if self.moved {
            text.push_str(" (moved)");
        }
        if self.folder {
            text.push_str(" · folder");
        }
        text
    }
}

/// 入れた結果. 帯とログの文言に使う.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AddResult {
    pub added: usize,
    pub already: usize,
    /// 入れたうち最初の項目の名前.
    pub first_added: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Pocket {
    items: Vec<PocketItem>,
}

impl Pocket {
    pub fn items(&self) -> &[PocketItem] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn position(&self, path: &OsStr) -> Option<usize> {
        let key = key(path);
        self.items.iter().position(|item| self::key(&item.path) == key)
    }

    /// (フルパス, フォルダーか)を最後に入れる. 同じパス(大文字小文字は区別しない)は入れない.
    pub fn add(&mut self, items: impl IntoIterator<Item = (OsString, bool)>) -> AddResult {
        let mut result = AddResult::default();
        for (path, folder) in items {
            if path.is_empty() {
                continue;
            }
            if self.position(&path).is_some() {
                result.already += 1;
                continue;
            }
            let item = PocketItem::new(path, folder);
            result.added += 1;
            result.first_added.get_or_insert_with(|| item.name());
            self.items.push(item);
        }
        result
    }

    /// 位置で外す. 外した数を返す. ファイルは消さない.
    pub fn remove(&mut self, indices: &[usize]) -> usize {
        let before = self.items.len();
        let mut index = 0;
        self.items.retain(|_| {
            let keep = !indices.contains(&index);
            index += 1;
            keep
        });
        before - self.items.len()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// 移動で貼った後, 動かせた項目の場所を移動先に書き換えて`移動した`印を付ける(F58).
    /// 書き換えた(元, 新しい)の組を返す.
    pub fn apply_moves(&mut self, moved: &[PathPair]) -> Vec<PathPair> {
        let mut changed = Vec::new();
        for pair in moved {
            let Some(index) = self.position(&pair.source) else { continue };
            let item = &mut self.items[index];
            item.path = pair.destination.clone();
            item.origin = parent_name(&pair.destination.to_string_lossy());
            item.moved = true;
            item.missing = false;
            changed.push(pair.clone());
        }
        changed
    }

    /// 見つからない印を付け外しする. 印が変わったら`true`.
    pub fn set_missing(&mut self, path: &OsStr, missing: bool) -> bool {
        match self.position(path) {
            Some(index) if self.items[index].missing != missing => {
                self.items[index].missing = missing;
                true
            }
            _ => false,
        }
    }

    /// 貼る対象のパス. 見つからないものを除く. `selected`があればその位置の項目だけ.
    pub fn paste_targets(&self, selected: Option<&[usize]>) -> Vec<OsString> {
        self.items
            .iter()
            .enumerate()
            .filter(|(index, item)| !item.missing && selected.is_none_or(|selected| selected.contains(index)))
            .map(|(_, item)| item.path.clone())
            .collect()
    }
}

/// Unicodeにできないパスは, 末尾の区切りを除かずに比べる.
fn key(path: &OsStr) -> OsString {
    match path.to_str() {
        Some(text) => crate::favorites::path_key(text),
        None => case_key(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> (OsString, bool) {
        (path.into(), false)
    }

    fn folder(path: &str) -> (OsString, bool) {
        (path.into(), true)
    }

    fn pair(source: &str, destination: &str) -> PathPair {
        PathPair { source: source.into(), destination: destination.into() }
    }

    #[test]
    fn adding_skips_items_already_in_the_pocket() {
        let mut pocket = Pocket::default();
        let result = pocket.add([file("C:\\p1\\x.txt"), folder("C:\\p1\\sub")]);
        assert_eq!(result, AddResult { added: 2, already: 0, first_added: Some("x.txt".into()) });
        let result = pocket.add([file("c:\\P1\\X.TXT"), file("C:\\p1\\y.txt"), file("C:\\p1\\y.txt")]);
        assert_eq!(result, AddResult { added: 1, already: 2, first_added: Some("y.txt".into()) });
        let result = pocket.add([folder("C:\\p1\\sub\\")]);
        assert_eq!(result, AddResult { added: 0, already: 1, first_added: None });
        assert_eq!(pocket.len(), 3);
    }

    #[test]
    fn removing_and_clearing() {
        let mut pocket = Pocket::default();
        pocket.add([file("C:\\a"), file("C:\\b"), file("C:\\c")]);
        assert_eq!(pocket.remove(&[0, 2, 9]), 2);
        assert_eq!(pocket.items().iter().map(PocketItem::name).collect::<Vec<_>>(), ["b"]);
        pocket.clear();
        assert!(pocket.is_empty());
    }

    #[test]
    fn rows_say_where_the_item_came_from() {
        let mut pocket = Pocket::default();
        pocket.add([file("C:\\Users\\you\\p1\\x.txt"), folder("C:\\Users\\you\\p1\\sub"), file("C:\\top.txt"), file("\\\\server\\share\\a.txt")]);
        let subtitles = pocket.items().iter().map(PocketItem::subtitle).collect::<Vec<_>>();
        assert_eq!(subtitles, ["from p1", "from p1 · folder", "from C:\\", "from share"]);
    }

    #[test]
    fn moving_rewrites_the_place_and_marks_it_moved() {
        let mut pocket = Pocket::default();
        pocket.add([file("C:\\p1\\x.txt"), file("C:\\p1\\y.txt"), folder("C:\\p1\\sub")]);
        pocket.set_missing(OsStr::new("C:\\p1\\x.txt"), true);
        let changed = pocket.apply_moves(&[pair("c:\\p1\\X.txt", "C:\\p2\\x.txt"), pair("C:\\p1\\sub", "C:\\p2\\sub"), pair("C:\\other.txt", "C:\\p2\\other.txt")]);
        assert_eq!(changed, [pair("c:\\p1\\X.txt", "C:\\p2\\x.txt"), pair("C:\\p1\\sub", "C:\\p2\\sub")]);
        let items = pocket.items();
        assert_eq!(items[0].path, "C:\\p2\\x.txt");
        assert!(items[0].moved && !items[0].missing);
        assert_eq!(items[0].subtitle(), "from p2 (moved)");
        assert_eq!(items[1].subtitle(), "from p1");
        assert_eq!(items[2].subtitle(), "from p2 (moved) · folder");
        assert_eq!(pocket.position(OsStr::new("C:\\p2\\x.txt")), Some(0));
        assert_eq!(pocket.position(OsStr::new("C:\\p1\\x.txt")), None);
    }

    #[test]
    fn missing_items_are_not_pasted() {
        let mut pocket = Pocket::default();
        pocket.add([file("C:\\p1\\x.txt"), file("C:\\p1\\y.txt"), folder("C:\\p1\\sub")]);
        assert!(pocket.set_missing(OsStr::new("C:\\P1\\Y.TXT"), true));
        assert!(!pocket.set_missing(OsStr::new("C:\\p1\\y.txt"), true));
        assert!(!pocket.set_missing(OsStr::new("C:\\nothing"), true));
        let all: Vec<OsString> = ["C:\\p1\\x.txt", "C:\\p1\\sub"].map(OsString::from).into();
        assert_eq!(pocket.paste_targets(None), all);
        assert_eq!(pocket.paste_targets(Some(&[1, 2])), [OsString::from("C:\\p1\\sub")]);
        assert!(pocket.paste_targets(Some(&[1])).is_empty());
        assert!(pocket.set_missing(OsStr::new("C:\\p1\\y.txt"), false));
        assert_eq!(pocket.paste_targets(None).len(), 3);
        assert!(Pocket::default().paste_targets(None).is_empty());
    }
}
