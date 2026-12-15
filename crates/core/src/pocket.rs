//! ポケット(F14, F21, F30, F56, F58〜F60, F105). 棚全体で1つ. 棚が動いている間だけ覚える.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};

use crate::favorites::{display_name, parent_name};
use crate::fileops::{case_key, join_path, split_path, PathPair};
use crate::listing::Selection;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PocketItem {
    /// フルパス.
    pub path: OsString,
    pub folder: bool,
    /// 元のフォルダーの名前. 移動で貼ったら移動先のフォルダーの名前.
    pub origin: String,
    /// ポケットに入れたときのフルパス. `moved`を決めるのに使う.
    pub added: OsString,
    /// 移動で貼って, 入れたときと違う場所にある(F58). 移動を元に戻して入れた場所へ帰ったら外す(F107, F111).
    pub moved: bool,
    /// 確かめたときに見つからなかった(F59).
    pub missing: bool,
    /// 有無の確認を始めたあと, 同じ場所を指しているかを見分ける番号.
    pub revision: u64,
}

impl PocketItem {
    fn new(path: OsString, folder: bool, revision: u64) -> Self {
        let origin = parent_name(&path.to_string_lossy());
        Self { added: path.clone(), path, folder, origin, moved: false, missing: false, revision }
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

/// ポケットを描く内容. 有無の確認に使う世代は画面に出ないので比べない.
#[derive(Debug, Eq, PartialEq)]
pub struct RowsSnapshot {
    rows: Vec<DisplayedRow>,
    top: usize,
}

#[derive(Debug, Eq, PartialEq)]
struct DisplayedRow {
    path: OsString,
    folder: bool,
    origin: String,
    moved: bool,
    missing: bool,
    selected: bool,
}

impl RowsSnapshot {
    pub fn new(items: &[PocketItem], selection: &Selection, top: usize) -> Self {
        let rows = items.iter().map(|item| DisplayedRow {
            path: item.path.clone(),
            folder: item.folder,
            origin: item.origin.clone(),
            moved: item.moved,
            missing: item.missing,
            selected: selection.contains(&item.path),
        }).collect();
        Self { rows, top }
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
    revision: u64,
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
            self.revision += 1;
            let item = PocketItem::new(path, folder, self.revision);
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
        self.apply_transfer_moves(moved, &[])
    }

    /// フォルダーを丸ごと移動した組は配下にも適用する. 統合して元が消えたフォルダーは
    /// そのパスだけを書き換える. 中身の行き先は実際に移動した組から引く.
    pub fn apply_transfer_moves(&mut self, moved: &[PathPair], merged: &[PathPair]) -> Vec<PathPair> {
        let moved: HashMap<_, _> = moved.iter().map(|pair| (key(&pair.source), pair)).collect();
        let merged: HashMap<_, _> = merged.iter().map(|pair| (key(&pair.source), pair)).collect();
        let mut changed = Vec::new();
        let mut destinations = HashSet::new();
        for item in &mut self.items {
            let item_key = key(&item.path);
            let pair = moved.get(&item_key).or_else(|| merged.get(&item_key))
                .map(|pair| (*pair).clone())
                .or_else(|| moved_ancestor(&item.path, &moved));
            let Some(pair) = pair else { continue };
            item.path = pair.destination.clone();
            item.origin = parent_name(&pair.destination.to_string_lossy());
            item.moved = key(&item.path) != key(&item.added);
            item.missing = false;
            self.revision += 1;
            item.revision = self.revision;
            destinations.insert(key(&item.path));
            changed.push(pair);
        }
        if !changed.is_empty() {
            // 行き先もポケットにあれば, 移動した行を残して同じパスを1行にする.
            let first_moved = self.revision - changed.len() as u64;
            self.items.retain(|item| {
                item.revision > first_moved || !destinations.contains(&key(&item.path))
            });
            let mut seen = HashSet::new();
            self.items.retain(|item| seen.insert(key(&item.path)));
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

    /// 現在の場所を確かめた結果だけを使い, 印が変わった項目を返す.
    pub fn record_checks(&mut self, answers: &HashMap<u64, bool>) -> Vec<(OsString, bool)> {
        let mut changed = Vec::new();
        for item in &mut self.items {
            if let Some(&missing) = answers.get(&item.revision).filter(|&&missing| missing != item.missing) {
                item.missing = missing;
                changed.push((item.path.clone(), missing));
            }
        }
        changed
    }

    /// 貼る対象のパス. 見つからないものを除く. `selected`があればその位置の項目だけ.
    pub fn paste_targets(&self, selected: Option<&[usize]>) -> Vec<OsString> {
        self.targets_where(|index, _| selected.is_none_or(|selected| selected.contains(&index)))
    }

    /// 貼る前に今の場所にあると確認できた項目を, ポケットの並びで返す.
    pub fn checked_paste_targets(&self, answers: &HashMap<u64, bool>, selected: Option<&HashSet<u64>>) -> Vec<OsString> {
        self.targets_where(|_, item| {
            answers.get(&item.revision) == Some(&false)
                && selected.is_none_or(|selected| selected.contains(&item.revision))
        })
    }

    fn targets_where(&self, mut include: impl FnMut(usize, &PocketItem) -> bool) -> Vec<OsString> {
        self.items
            .iter()
            .enumerate()
            .filter(|(index, item)| !item.missing && include(*index, item))
            .map(|(_, item)| item.path.clone())
            .collect()
    }
}

fn moved_ancestor(path: &OsStr, moved: &HashMap<OsString, &PathPair>) -> Option<PathPair> {
    let mut parent = path;
    let mut names = Vec::new();
    loop {
        let (next, name) = split_path(parent);
        if next.is_empty() || name.is_empty() {
            return None;
        }
        names.push(name);
        parent = next;
        if let Some(pair) = moved.get(&key(parent)) {
            let destination = names.into_iter().rev()
                .fold(pair.destination.clone(), |folder, name| join_path(&folder, name));
            return Some(PathPair { source: path.to_os_string(), destination });
        }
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
    use crate::listing::SelectionAction;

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
    fn pocket_rows_change_when_a_missing_marker_changes() {
        let mut pocket = Pocket::default();
        pocket.add([file("C:\\p1\\x.txt")]);
        let selection = Selection::default();
        let before = RowsSnapshot::new(pocket.items(), &selection, 0);
        let revision = pocket.items()[0].revision;

        pocket.record_checks(&HashMap::from([(revision, false)]));
        assert_eq!(RowsSnapshot::new(pocket.items(), &selection, 0), before);

        pocket.record_checks(&HashMap::from([(revision, true)]));
        assert_ne!(RowsSnapshot::new(pocket.items(), &selection, 0), before);
        pocket.record_checks(&HashMap::from([(revision, false)]));
        assert_eq!(RowsSnapshot::new(pocket.items(), &selection, 0), before);
    }

    #[test]
    fn pocket_rows_change_with_selection_scroll_moves_and_removals() {
        let mut pocket = Pocket::default();
        pocket.add([file("C:\\p1\\x.txt"), folder("C:\\p1\\sub")]);
        let mut selection = Selection::default();
        let before = RowsSnapshot::new(pocket.items(), &selection, 0);
        selection.apply_by(pocket.items(), |item| &item.path, SelectionAction::Select(1));
        let selected = RowsSnapshot::new(pocket.items(), &selection, 0);
        assert_ne!(selected, before);
        assert_ne!(RowsSnapshot::new(pocket.items(), &selection, 1), selected);
        selection.apply_by(pocket.items(), |item| &item.path, SelectionAction::Select(1));
        assert_eq!(RowsSnapshot::new(pocket.items(), &selection, 0), selected);

        pocket.apply_moves(&[pair("C:\\p1\\x.txt", "C:\\p2\\x.txt")]);
        let moved = RowsSnapshot::new(pocket.items(), &selection, 0);
        assert_ne!(moved, selected);
        pocket.remove(&[0]);
        assert_ne!(RowsSnapshot::new(pocket.items(), &selection, 0), moved);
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
    fn undoing_a_move_back_to_where_it_was_added_clears_the_mark() {
        let mut pocket = Pocket::default();
        pocket.add([file(r"C:\a\x.txt"), folder(r"C:\a\sub"), file(r"C:\a\sub\z.txt")]);
        pocket.apply_moves(&[pair(r"C:\a\x.txt", r"C:\b\x.txt"), pair(r"C:\a\sub", r"C:\b\sub")]);
        assert!(pocket.items().iter().all(|item| item.moved));
        // 元に戻すと, 移動先から元の場所への組が来る(大文字と小文字の違いは同じ場所).
        pocket.apply_moves(&[pair(r"C:\b\x.txt", r"c:\A\X.txt"), pair(r"C:\b\sub", r"C:\a\sub")]);
        let items = pocket.items();
        assert_eq!(items[0].path, r"c:\A\X.txt");
        assert!(items.iter().all(|item| !item.moved));
        assert_eq!(items[0].subtitle(), "from A");
        assert_eq!(items[2].subtitle(), "from sub");
    }

    #[test]
    fn undoing_one_of_two_moves_keeps_the_mark_until_it_is_back_where_it_was_added() {
        let mut pocket = Pocket::default();
        pocket.add([file(r"C:\a\x.txt")]);
        pocket.apply_moves(&[pair(r"C:\a\x.txt", r"C:\b\x.txt")]);
        pocket.apply_moves(&[pair(r"C:\b\x.txt", r"C:\c\x.txt")]);
        pocket.apply_moves(&[pair(r"C:\c\x.txt", r"C:\b\x.txt")]);
        assert_eq!(pocket.items()[0].subtitle(), "from b (moved)");
        pocket.apply_moves(&[pair(r"C:\b\x.txt", r"C:\a\x.txt")]);
        assert_eq!(pocket.items()[0].subtitle(), "from a");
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

    #[test]
    fn uses_actual_move_destinations_for_merged_folders_and_their_contents() {
        let mut pocket = Pocket::default();
        pocket.add([
            folder(r"C:\p1\sub"),
            file(r"C:\p1\sub\x.txt"),
            file(r"C:\p1\sub\keep.txt"),
            file(r"C:\p1\sub\inner\z.txt"),
            file(r"C:\p2\sub\x (2).txt"),
        ]);
        let renamed = pair(r"C:\p1\sub\x.txt", r"C:\p2\sub\x (2).txt");
        let inner = pair(r"C:\p1\sub\inner", r"C:\p2\sub\inner");
        let merged = pair(r"C:\p1\sub", r"C:\p2\sub");
        let changed = pocket.apply_transfer_moves(&[renamed.clone(), inner], &[merged.clone()]);
        assert_eq!(changed, [
            merged, renamed, pair(r"C:\p1\sub\inner\z.txt", r"C:\p2\sub\inner\z.txt"),
        ]);
        assert_eq!(pocket.len(), 4);
        assert_eq!(pocket.items()[2].path, r"C:\p1\sub\keep.txt");
        assert!(pocket.items()[1].moved);
    }

    #[test]
    fn ignores_checks_for_entries_that_were_moved_or_removed_and_added_again() {
        let mut pocket = Pocket::default();
        pocket.add([file(r"C:\p1\x.txt"), file(r"C:\p1\y.txt")]);
        let old = pocket.items().iter().map(|item| (item.revision, true)).collect();
        pocket.apply_moves(&[pair(r"C:\p1\x.txt", r"C:\p2\x.txt")]);
        pocket.remove(&[1]);
        pocket.add([file(r"C:\p1\y.txt")]);
        assert!(pocket.record_checks(&old).is_empty());
        let revision = pocket.items()[0].revision;
        assert_eq!(pocket.record_checks(&HashMap::from([(revision, true)])),
            [(r"C:\p2\x.txt".into(), true)]);
        assert_eq!(pocket.record_checks(&HashMap::from([(revision, false)])),
            [(r"C:\p2\x.txt".into(), false)]);
    }

    #[test]
    fn paste_uses_only_confirmed_paths_from_the_requested_selection() {
        let mut pocket = Pocket::default();
        pocket.add([file(r"C:\p1\x.txt"), folder(r"C:\p1\sub"), file(r"C:\p1\gone.txt"), file(r"Z:\offline.txt")]);
        let items = pocket.items();
        let selected = HashSet::from([items[1].revision, items[2].revision, items[3].revision]);
        let answers = HashMap::from([(items[0].revision, false), (items[1].revision, false), (items[2].revision, true)]);
        pocket.record_checks(&answers);
        assert_eq!(pocket.checked_paste_targets(&answers, Some(&selected)), [OsString::from(r"C:\p1\sub")]);
        assert_eq!(pocket.checked_paste_targets(&answers, None), [
            OsString::from(r"C:\p1\x.txt"), OsString::from(r"C:\p1\sub"),
        ]);
        assert!(!pocket.items()[3].missing);
    }
}
