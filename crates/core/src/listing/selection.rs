//! 行の選択と, 項目が増減したときのスクロール位置.

use super::Entry;
use std::borrow::Borrow;
use std::collections::HashSet;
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
    names: HashSet<OsString>,
    anchor: Option<OsString>,
    focus: Option<OsString>,
}

impl Selection {
    pub fn contains(&self, name: &OsStr) -> bool {
        self.names.contains(name)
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
        self.names.retain(|name| exists(name));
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
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let index_of = |name: &OsStr| rows.iter().position(|row| row.borrow().name == name);
        let focus = || self.focus.as_deref().and_then(index_of);
        let (index, extend) = match action {
            SelectionAction::Select(index) => (index, false),
            SelectionAction::ExtendTo(index) => (index, true),
            SelectionAction::Toggle(index) => {
                if let Some(row) = rows.get(index).map(Borrow::borrow) {
                    if !self.names.remove(&row.name) {
                        self.names.insert(row.name.clone());
                    }
                    self.anchor = Some(row.name.clone());
                    self.focus = Some(row.name.clone());
                }
                return;
            }
            SelectionAction::Up { extend } => (focus().unwrap_or(0).saturating_sub(1), extend),
            SelectionAction::Down { extend } => (focus().map_or(0, |i| (i + 1).min(last)), extend),
            SelectionAction::Home => (0, false),
            SelectionAction::End => (last, false),
            SelectionAction::All => {
                self.names = rows.iter().map(|entry| entry.borrow().name.clone()).collect();
                if focus().is_none() {
                    self.anchor = Some(rows[0].borrow().name.clone());
                    self.focus = self.anchor.clone();
                }
                return;
            }
        };
        let Some(row) = rows.get(index).map(Borrow::borrow) else {
            return;
        };
        let anchor = if extend {
            self.anchor.as_deref().and_then(index_of).or_else(focus).unwrap_or(index)
        } else {
            index
        };
        self.anchor = Some(rows[anchor].borrow().name.clone());
        self.focus = Some(row.name.clone());
        self.names = rows[anchor.min(index)..=anchor.max(index)]
            .iter()
            .map(|entry| entry.borrow().name.clone())
            .collect();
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
