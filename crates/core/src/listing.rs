//! フォルダーの項目と, 一覧に出す順序や表記.

mod reading;
mod selection;
mod watch;
#[cfg(test)]
mod tests;

pub use reading::{ReadGeneration, ReadTicket};
pub use selection::{ScrollPosition, Selection, SelectionAction, Viewport};
pub use watch::{AppliedChanges, Change, ChangeBatcher, PendingChanges, Update};

use std::borrow::Borrow;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::sync::Arc;
use std::time::SystemTime;

use hikidashi_core::migemo;
pub use hikidashi_core::migemo::Dict;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Attributes {
    pub directory: bool,
    pub hidden: bool,
    pub system: bool,
    pub online_only: bool,
}

impl Attributes {
    pub fn from_windows_bits(bits: u32) -> Self {
        Self {
            directory: bits & 0x10 != 0,
            hidden: bits & 0x2 != 0,
            system: bits & 0x4 != 0,
            // OFFLINE, RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS
            online_only: bits & (0x1000 | 0x40000 | 0x400000) != 0,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub name: OsString,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub attributes: Attributes,
}

impl Entry {
    /// 隠し項目を出すときも, これらの項目は薄く描く.
    pub fn dimmed(&self) -> bool {
        self.attributes.hidden || self.attributes.system
    }

    pub fn size_text(&self) -> String {
        if self.attributes.directory {
            return String::new();
        }
        size_text(self.size)
    }
}

pub(crate) fn size_text(size: u64) -> String {
    const KIB: u128 = 1024;
    let bytes = u128::from(size);
    if bytes < KIB * KIB {
        let kb = ((bytes + KIB / 2) / KIB).max(u128::from(bytes != 0));
        return format!("{kb} KB");
    }
    let mut unit = KIB * KIB;
    let mut label = "MB";
    for next_label in ["GB", "TB", "PB", "EB"] {
        if bytes < unit * KIB {
            break;
        }
        unit *= KIB;
        label = next_label;
    }
    let tenths = (bytes * 10 + unit / 2) / unit;
    format!("{}.{} {label}", tenths / 10, tenths % 10)
}

/// 現地時刻への変換は呼び出し側で行う.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalDateTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

impl LocalDateTime {
    pub fn format(self, current_year: i32) -> String {
        let Self {
            year,
            month,
            day,
            hour,
            minute,
        } = self;
        if year == current_year {
            format!("{month}/{day:02} {hour:02}:{minute:02}")
        } else {
            format!("{year:04}/{month:02}/{day:02}")
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SortColumn {
    Name,
    Modified,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SortOrder {
    #[default]
    NameAscending,
    NameDescending,
    ModifiedDescending,
    ModifiedAscending,
}

impl SortOrder {
    pub fn column(self) -> SortColumn {
        match self {
            Self::NameAscending | Self::NameDescending => SortColumn::Name,
            Self::ModifiedDescending | Self::ModifiedAscending => SortColumn::Modified,
        }
    }

    pub fn select_column(self, column: SortColumn) -> Self {
        match (self, column) {
            (Self::NameAscending, SortColumn::Name) => Self::NameDescending,
            (Self::ModifiedDescending, SortColumn::Modified) => Self::ModifiedAscending,
            (_, SortColumn::Name) => Self::NameAscending,
            (_, SortColumn::Modified) => Self::ModifiedDescending,
        }
    }

    pub fn switch_column(self) -> Self {
        match self.column() {
            SortColumn::Name => Self::ModifiedDescending,
            SortColumn::Modified => Self::NameAscending,
        }
    }

    fn compare(self, left: &Entry, left_name: &str, right: &Entry, right_name: &str) -> Ordering {
        right
            .attributes
            .directory
            .cmp(&left.attributes.directory)
            .then_with(|| {
                let by_name =
                    || natural_cmp(left_name, right_name).then_with(|| left.name.cmp(&right.name));
                match self {
                    Self::NameAscending => by_name(),
                    Self::NameDescending => by_name().reverse(),
                    Self::ModifiedDescending => right.modified.cmp(&left.modified).then_with(by_name),
                    Self::ModifiedAscending => left.modified.cmp(&right.modified).then_with(by_name),
                }
            })
    }
}

// 数字の並びは先頭の0を除き, 桁数と各桁で比べる. 整数型の範囲に収まらない名前も比べられる.
pub(crate) fn natural_cmp(mut left: &str, mut right: &str) -> Ordering {
    loop {
        let (Some(a), Some(b)) = (left.chars().next(), right.chars().next()) else {
            return left.cmp(right);
        };
        let order = if a.is_ascii_digit() && b.is_ascii_digit() {
            let left_rest = left.trim_start_matches(|ch: char| ch.is_ascii_digit());
            let right_rest = right.trim_start_matches(|ch: char| ch.is_ascii_digit());
            let left_digits = left[..left.len() - left_rest.len()].trim_start_matches('0');
            let right_digits = right[..right.len() - right_rest.len()].trim_start_matches('0');
            left = left_rest;
            right = right_rest;
            left_digits
                .len()
                .cmp(&right_digits.len())
                .then_with(|| left_digits.cmp(right_digits))
        } else {
            left = &left[a.len_utf8()..];
            right = &right[b.len_utf8()..];
            a.cmp(&b)
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

/// アプリで1つ持ち, 各窓の一覧を作るときに渡す.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ViewOptions {
    pub sort: SortOrder,
    pub show_hidden: bool,
}

/// 欄の文字が変わるたびに作る. 辞書の展開は各項目で繰り返さない.
pub struct NameFilter {
    literal: String,
    expanded: Option<migemo::Expansion>,
    revealed: Option<OsString>,
}

impl NameFilter {
    pub fn new(query: &str, dict: Option<&migemo::Dict>) -> Self {
        let literal = query.to_lowercase();
        let expanded = dict.filter(|_| !literal.is_empty()).map(|dict| migemo::expand(&literal, Some(dict)));
        Self { literal, expanded, revealed: None }
    }

    pub fn reveal(mut self, name: Option<&OsStr>) -> Self {
        self.revealed = name.map(OsStr::to_os_string);
        self
    }

    pub fn matches_name(&self, name: &OsStr) -> bool {
        let name = name.to_string_lossy();
        self.matches(&name, &name.to_lowercase())
    }

    /// 一覧の名前以外(Favoritesの表示名とパスなど)に同じ照合を当てる.
    pub fn matches_text(&self, text: &str) -> bool {
        self.matches(text, &text.to_lowercase())
    }

    fn matches(&self, name: &str, folded: &str) -> bool {
        folded.contains(&self.literal)
            || self
                .expanded
                .as_ref()
                .is_some_and(|expanded| expanded.find(name).is_some())
    }
}

/// 表示順を作るときに, 名前の小文字化を繰り返さない.
#[derive(Clone)]
pub struct Row(Arc<RowData>);

struct RowData {
    entry: Entry,
    folded: String,
}

impl Row {
    fn new(entry: Entry) -> Self {
        let folded = entry.name.to_string_lossy().to_lowercase();
        Self(Arc::new(RowData { entry, folded }))
    }

    pub fn entry(&self) -> &Entry {
        &self.0.entry
    }

    fn compare(&self, other: &Self, sort: SortOrder) -> Ordering {
        sort.compare(self.entry(), &self.0.folded, other.entry(), &other.0.folded)
    }

    fn visible(&self, options: ViewOptions, filter: &NameFilter) -> bool {
        self.passes_visibility(options.show_hidden, filter.revealed.as_deref())
            && filter.matches(&self.entry().name.to_string_lossy(), &self.0.folded)
    }

    fn passes_visibility(&self, show_hidden: bool, revealed: Option<&OsStr>) -> bool {
        show_hidden || !self.entry().dimmed() || revealed == Some(self.entry().name.as_os_str())
    }
}

impl Borrow<Entry> for Row {
    fn borrow(&self) -> &Entry {
        self.entry()
    }
}

/// フォルダー1つ分の項目を, 表示から外れているものも含めて持つ.
#[derive(Default)]
pub struct Listing {
    entries: HashMap<OsString, Row>,
}

impl Listing {
    pub fn extend(&mut self, entries: impl IntoIterator<Item = Entry>) {
        self.entries.extend(entries.into_iter().map(|entry| {
            (entry.name.clone(), Row::new(entry))
        }));
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn unfiltered_count(&self, revealed: Option<&OsStr>) -> usize {
        self.entries.values().filter(|row| row.passes_visibility(false, revealed)).count()
    }

    pub fn contains(&self, name: &OsStr) -> bool {
        self.entries.contains_key(name)
    }

    pub fn names(&self) -> impl Iterator<Item = &OsStr> {
        self.entries.keys().map(OsString::as_os_str)
    }

    /// 引数の大文字小文字がディスク上の名前と違うときも, 実際の名前を返す.
    pub fn find_name(&self, name: &OsStr) -> Option<&Entry> {
        if let Some(row) = self.entries.get(name) {
            return Some(row.entry());
        }
        let folded = name.to_str()?.to_lowercase();
        self.entries.values().find(|row| row.0.folded == folded).map(Row::entry)
    }

    /// 項目や表示条件が変わったときに, 見える順の一覧を作る.
    pub fn rows(&self, options: ViewOptions, filter: &NameFilter) -> Vec<&Entry> {
        self.sorted(options, filter).into_iter().map(Row::entry).collect()
    }

    pub fn view(&self, options: ViewOptions, filter: &NameFilter) -> Vec<Row> {
        self.sorted(options, filter).into_iter().cloned().collect()
    }

    fn sorted(&self, options: ViewOptions, filter: &NameFilter) -> Vec<&Row> {
        let mut rows: Vec<_> = self.entries.values()
            .filter(|row| row.visible(options, filter))
            .collect();
        rows.sort_unstable_by(|left, right| left.compare(right, options.sort));
        rows
    }

    /// 読み込み途中の一覧に次のまとまりを足す. 並べ直すのは新しい項目だけ.
    pub fn extend_view(
        &mut self,
        rows: &mut Vec<Row>,
        entries: Vec<Entry>,
        options: ViewOptions,
        filter: &NameFilter,
    ) {
        let mut changed = Vec::new();
        let mut replaced = std::collections::HashSet::new();
        for entry in entries {
            let name = entry.name.clone();
            let row = Row::new(entry);
            if row.visible(options, filter) {
                changed.push(row.clone());
            }
            if let Some(previous) = self.entries.insert(name, row) {
                replaced.insert(previous.entry().name.clone());
            }
        }
        if !replaced.is_empty() {
            rows.retain(|row| !replaced.contains(&row.entry().name));
            // 同じ項目がまとまりの中で更新されたら, 最後に受け取った行だけを足す.
            changed.retain(|row| Arc::ptr_eq(&row.0, &self.entries[&row.entry().name].0));
        }
        if changed.is_empty() {
            return;
        }
        changed.sort_unstable_by(|left, right| left.compare(right, options.sort));
        let start = rows.partition_point(|row| row.compare(&changed[0], options.sort).is_lt());
        let end = rows.partition_point(|row| row.compare(changed.last().unwrap(), options.sort).is_lt());
        let mut existing = rows[start..end].iter().cloned().peekable();
        let mut merged = Vec::with_capacity(end - start + changed.len());
        for row in changed {
            while existing.peek().is_some_and(|old| old.compare(&row, options.sort).is_lt()) {
                merged.extend(existing.next());
            }
            merged.push(row);
        }
        merged.extend(existing);
        rows.splice(start..end, merged);
    }
}
