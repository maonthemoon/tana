//! 行の選択と, 項目が増減したときのスクロール位置.

use super::Entry;
use std::borrow::Borrow;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectionAction {
    Select(usize),
    ExtendTo(usize),
    Toggle(usize),
    Up { extend: bool },
    Down { extend: bool },
    Home,
    End,
    All,
}

#[derive(Default)]
pub struct Selection {
    names: HashMap<OsString, usize>,
    next_order: usize,
    anchor: Option<OsString>,
    focus: Option<OsString>,
}

impl Selection {
    pub fn contains(&self, name: &OsStr) -> bool {
        self.names.contains_key(name)
    }

    /// 複数を選んだときに, 今も選んでいる行のうち最初に選んだもの.
    pub fn first_selected(&self) -> Option<&OsStr> {
        self.names.iter().min_by_key(|(_, order)| *order).map(|(name, _)| name.as_os_str())
    }

    fn insert(&mut self, name: &OsStr) {
        if !self.names.contains_key(name) {
            self.names.insert(name.to_os_string(), self.next_order);
            self.next_order += 1;
        }
    }

    fn replace_in_order<T>(&mut self, rows: &[T], key: impl Fn(&T) -> &OsStr) {
        let mut previous = std::mem::take(&mut self.names);
        for row in rows {
            let name = key(row);
            if let Some((name, order)) = previous.remove_entry(name) {
                self.names.insert(name, order);
            } else {
                self.insert(name);
            }
        }
    }

    pub fn focused(&self) -> Option<&OsStr> {
        self.focus.as_deref()
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub fn index_in(&self, rows: &[impl Borrow<Entry>]) -> Option<usize> {
        let focus = self.focused()?;
        rows.iter().position(|row| row.borrow().name == focus)
    }

    /// 並べ替えや読み直しのあとに, なくなった名前だけを外す.
    pub fn retain(&mut self, exists: impl Fn(&OsStr) -> bool) {
        self.names.retain(|name, _| exists(name));
        if self.anchor.as_deref().is_some_and(|name| !exists(name)) {
            self.anchor = None;
        }
        if self.focus.as_deref().is_some_and(|name| !exists(name)) {
            self.focus = None;
        }
    }

    /// 読み込みが済んだあとに, 引数で指定されたファイルや上の階層で元いたフォルダーを選ぶ.
    pub fn select_name(&mut self, rows: &[impl Borrow<Entry>], name: &OsStr) {
        if let Some(index) = rows.iter().position(|entry| entry.borrow().name == name) {
            self.apply(rows, SelectionAction::Select(index));
        }
    }

    pub fn apply(&mut self, rows: &[impl Borrow<Entry>], action: SelectionAction) {
        self.apply_by(rows, |row| &row.borrow().name, action);
    }

    /// 表示名が重なる一覧では, フルパスなど項目を区別できる値で選ぶ.
    pub fn apply_by<T>(&mut self, rows: &[T], key: impl Fn(&T) -> &OsStr, action: SelectionAction) {
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let index_of = |name: &OsStr| rows.iter().position(|row| key(row) == name);
        let focus = || self.focus.as_deref().and_then(index_of);
        let (index, extend) = match action {
            SelectionAction::Select(index) => (index, false),
            SelectionAction::ExtendTo(index) => (index, true),
            SelectionAction::Toggle(index) => {
                if let Some(name) = rows.get(index).map(&key) {
                    if self.names.remove(name).is_none() {
                        self.insert(name);
                    }
                    self.anchor = Some(name.to_os_string());
                    self.focus = Some(name.to_os_string());
                }
                return;
            }
            SelectionAction::Up { extend } => (focus().unwrap_or(0).saturating_sub(1), extend),
            SelectionAction::Down { extend } => (focus().map_or(0, |i| (i + 1).min(last)), extend),
            SelectionAction::Home => (0, false),
            SelectionAction::End => (last, false),
            SelectionAction::All => {
                if focus().is_none() {
                    self.anchor = Some(key(&rows[0]).to_os_string());
                    self.focus = self.anchor.clone();
                }
                self.replace_in_order(rows, key);
                return;
            }
        };
        let Some(name) = rows.get(index).map(&key) else {
            return;
        };
        let anchor = if extend {
            self.anchor.as_deref().and_then(index_of).or_else(focus).unwrap_or(index)
        } else {
            index
        };
        self.anchor = Some(key(&rows[anchor]).to_os_string());
        self.focus = Some(name.to_os_string());
        let range = anchor.min(index)..=anchor.max(index);
        if extend {
            self.replace_in_order(&rows[range], key);
        } else {
            self.names.clear();
            self.next_order = 0;
            self.insert(name);
        }
    }
}

/// 更新前の先頭行と, 選んでいる行のうち一覧で最初のものを覚える.
pub struct Viewport {
    top: usize,
    selected: Option<(usize, OsString)>,
}

impl Viewport {
    pub fn capture(rows: &[impl Borrow<Entry>], selection: &Selection, top: usize) -> Self {
        let selected = if selection.is_empty() {
            None
        } else {
            rows.iter()
                .enumerate()
                .find(|(_, row)| selection.contains(&(*row).borrow().name))
                .map(|(index, row)| (index, row.borrow().name.clone()))
        };
        Self { top, selected }
    }

    pub fn restore(&self, rows: &[impl Borrow<Entry>], visible_count: usize) -> usize {
        let mut top = self.top;
        if let Some((old_index, name)) = &self.selected {
            if let Some(new_index) = rows.iter().position(|entry| &entry.borrow().name == name) {
                top = if new_index >= *old_index {
                    top.saturating_add(new_index - old_index)
                } else {
                    top.saturating_sub(old_index - new_index)
                };
            }
        }
        top.min(rows.len().saturating_sub(visible_count))
    }
}

/// 一覧の先頭行. 窓に行が入り切らない高さでも, 1行を単位に移動する.
#[derive(Default)]
pub struct ScrollPosition {
    top: usize,
}

impl ScrollPosition {
    pub fn top(&self) -> usize {
        self.top
    }

    pub fn set(&mut self, top: usize, rows: usize, page: usize) {
        self.top = top.min(rows.saturating_sub(page.max(1)));
    }

    pub fn by(&mut self, delta: isize, rows: usize, page: usize) {
        self.set(self.top.saturating_add_signed(delta), rows, page);
    }

    pub fn reveal(&mut self, index: usize, rows: usize, page: usize) {
        let first_with_index = index.saturating_add(1).saturating_sub(page.max(1));
        self.set(self.top.clamp(first_with_index, index), rows, page);
    }
}
