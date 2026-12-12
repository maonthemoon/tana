//! 読み込みと, 窓に表示する一覧の状態.

use super::{diag, dict, read_folder, util::wide_os, watch_folder::Watch};
use read_folder::ReadEvent;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use tana_core::listing::{
    Change, Entry, Listing, NameFilter, PendingChanges, ReadGeneration, Row, ScrollPosition,
    Selection, SelectionAction, SortOrder, Update, ViewOptions, Viewport,
};
use tana_core::navigation::Navigation;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

pub const LOADING_TIMER: usize = 1;
pub const READ_TIMER: usize = 2;
pub const HIGHLIGHT_TIMER: usize = 3;
const LOADING_DELAY: Duration = Duration::from_millis(400);
const HIGHLIGHT_TIME: Duration = Duration::from_millis(1600);

pub struct FolderView {
    pub navigation: Navigation,
    pub rows: Vec<Row>,
    pub selection: Selection,
    pub scroll: ScrollPosition,
    pub sort: SortOrder,
    pub wheel_remainder: i32,
    listing: Listing,
    replacement: Option<Listing>,
    indexed: HashSet<OsString>,
    read: ReadGeneration,
    events: Option<Receiver<ReadEvent>>,
    watch: Option<Watch>,
    highlights: HashMap<OsString, Instant>,
    highlight_reread: bool,
    started: Instant,
    loading: bool,
    read_scheduled: bool,
    error: Option<String>,
    pub address_error: Option<String>,
    pub file_status: Option<(String, Instant)>,
    pending_selection: Option<OsString>,
    revealed: Option<OsString>,
    unfiltered_count: Cell<Option<usize>>,
    last_log: Option<String>,
    last_status: String,
    last_filter: String,
}

impl FolderView {
    pub fn is_watching(&self) -> bool {
        self.watch.is_some()
    }

    pub fn new(folder: &Path, select: Option<OsString>) -> Self {
        Self {
            navigation: Navigation::with_path(folder.as_os_str()),
            rows: Vec::new(),
            selection: Selection::default(),
            scroll: ScrollPosition::default(),
            sort: SortOrder::default(),
            wheel_remainder: 0,
            listing: Listing::default(),
            replacement: None,
            indexed: HashSet::new(),
            read: ReadGeneration::default(),
            events: None,
            watch: None,
            highlights: HashMap::new(),
            highlight_reread: false,
            started: Instant::now(),
            loading: false,
            read_scheduled: false,
            error: None,
            address_error: None,
            file_status: None,
            pending_selection: select,
            revealed: None,
            unfiltered_count: Cell::default(),
            last_log: None,
            last_status: String::new(),
            last_filter: String::new(),
        }
    }

    pub fn folder(&self) -> &Path {
        Path::new(self.navigation.current_path())
    }

    pub fn title(&self) -> Vec<u16> {
        wide_os(self.folder().file_name().unwrap_or(self.folder().as_os_str()))
    }

    pub fn restart(&mut self, hwnd: HWND, pane: usize, select: Option<OsString>) {
        self.rows.clear();
        self.selection = Selection::default();
        self.scroll = ScrollPosition::default();
        self.wheel_remainder = 0;
        self.listing = Listing::default();
        self.replacement = None;
        self.indexed.clear();
        self.highlights.clear();
        self.highlight_reread = false;
        self.stop_highlight_timer(hwnd);
        self.pending_selection = select;
        self.revealed = None;
        self.unfiltered_count.set(None);
        self.start(hwnd, pane);
    }

    pub fn reread(&mut self, hwnd: HWND, pane: usize, highlight: bool) {
        self.replacement = (highlight || !self.listing.is_empty()).then(Listing::default);
        self.highlight_reread = highlight;
        self.address_error = None;
        self.start(hwnd, pane);
    }

    pub fn reread_select(&mut self, hwnd: HWND, pane: usize, name: Option<OsString>) {
        self.pending_selection = name;
        self.reread(hwnd, pane, false);
    }

    pub fn clear_filter_if_excluding(&mut self, name: &OsStr) -> bool {
        if !self.filter().matches_name(name) {
            self.navigation.set_filter("");
            return true;
        }
        false
    }

    pub fn is_reading(&self) -> bool {
        self.events.is_some()
    }

    pub fn start(&mut self, hwnd: HWND, pane: usize) {
        let ticket = self.read.begin();
        self.events = None;
        self.watch = None;
        self.stop_read_timer(hwnd);
        self.started = Instant::now();
        self.loading = false;
        self.error = None;
        self.stop_timer(hwnd);
        match read_folder::start(hwnd, pane, self.folder().to_path_buf(), ticket) {
            Ok(events) => {
                self.events = Some(events);
                unsafe { SetTimer(Some(hwnd), LOADING_TIMER, LOADING_DELAY.as_millis() as u32, None) };
            }
            Err(error) => {
                diag::log(&format!("error: list {}: {error}", self.folder().display()));
                self.error = Some("Cannot start reading folder".into());
            }
        }
    }

    pub fn cancel(&mut self, hwnd: HWND) {
        self.read.cancel();
        self.events = None;
        self.watch = None;
        self.stop_read_timer(hwnd);
        self.stop_timer(hwnd);
        self.stop_highlight_timer(hwnd);
    }

    fn stop_timer(&self, hwnd: HWND) {
        let _ = unsafe { KillTimer(Some(hwnd), LOADING_TIMER) };
    }

    pub fn loading_timeout(&mut self, hwnd: HWND) -> bool {
        if self.events.is_some() && self.listing.is_empty() && self.started.elapsed() >= LOADING_DELAY {
            self.stop_timer(hwnd);
            self.loading = true;
            return true;
        }
        false
    }

    pub fn schedule_read(&mut self, hwnd: HWND, generation: usize) {
        if self.events.is_some() && self.read.accepts(generation) && !self.read_scheduled {
            // タイマーは入力と描画の後に届くので, 次々と読み込んでも操作を先に処理できる.
            self.read_scheduled = unsafe { SetTimer(Some(hwnd), READ_TIMER, 16, None) } != 0;
        }
    }

    fn stop_read_timer(&mut self, hwnd: HWND) {
        self.read_scheduled = false;
        let _ = unsafe { KillTimer(Some(hwnd), READ_TIMER) };
    }

    pub fn receive(&mut self, hwnd: HWND, pane: usize, number: u32, show_hidden: bool, page: usize) -> bool {
        let Some(events) = &self.events else {
            self.stop_read_timer(hwnd);
            return false;
        };
        let mut indexed = Vec::new();
        let mut entries = Vec::new();
        let mut finished = None;
        // 1回に扱う量を区切って, 次の入力や描画に処理を戻す.
        for _ in 0..4 {
            match events.try_recv() {
                Ok(ReadEvent::Watch(watch)) => self.watch = Some(watch),
                Ok(ReadEvent::Indexed(batch)) => indexed.extend(batch),
                Ok(ReadEvent::Entries(batch)) => entries.extend(batch),
                Ok(ReadEvent::Finished { result, elapsed }) => {
                    finished = Some((result, elapsed));
                    break;
                }
                Err(_) => break,
            }
        }
        if indexed.is_empty() && entries.is_empty() && finished.is_none() {
            self.stop_read_timer(hwnd);
            return false;
        }
        self.stop_timer(hwnd);
        self.loading = false;
        if let Some(replacement) = self.replacement.as_mut() {
            replacement.extend(indexed.iter().cloned());
            replacement.extend(entries);
        } else {
            self.indexed.extend(indexed.iter().map(|entry| entry.name.clone()));
            let detailed = !entries.is_empty() && !self.indexed.is_empty();
            self.append_rows(indexed, show_hidden, page);
            for entry in &entries {
                self.indexed.remove(&entry.name);
            }
            self.append_rows(entries, show_hidden, page);
            if detailed {
                self.retain_visible_selection();
            }
        }
        if let Some((result, elapsed)) = finished {
            self.events = None;
            self.stop_read_timer(hwnd);
            match result {
                Ok(count) => {
                    self.finish_listing(hwnd, show_hidden, page);
                    diag::log(&format!(
                        "list: {number} {} {count} items {}ms",
                        self.folder().display(), elapsed.as_millis()
                    ));
                }
                Err(error) => {
                    if matches!(error, read_folder::ReadError::Timeout) {
                        if let Some(replacement) = self.replacement.take() {
                            self.listing = replacement;
                            self.update_rows(show_hidden, page);
                        }
                    } else {
                        self.replacement = None;
                    }
                    if matches!(error, read_folder::ReadError::Unavailable(_)) {
                        self.listing = Listing::default();
                        self.indexed.clear();
                        self.update_rows(show_hidden, page);
                    }
                    self.error = Some(error.text());
                }
            }
            if let Some(target) = &self.pending_selection {
                if let Some(entry) = self.listing.find_name(target) {
                    let name = entry.name.clone();
                    if entry.dimmed() && !show_hidden {
                        self.revealed = Some(name.clone());
                        self.update_rows(show_hidden, page);
                    }
                    self.pending_selection = Some(name);
                    self.select_requested(page);
                }
            }
            self.pending_selection = None;
            self.receive_watch(hwnd, pane, number, show_hidden, page);
        }
        true
    }

    fn append_rows(&mut self, entries: Vec<Entry>, show_hidden: bool, page: usize) {
        if entries.is_empty() {
            return;
        }
        let viewport = Viewport::capture(&self.rows, &self.selection, self.scroll.top());
        if let Some(target) = &self.pending_selection {
            // 引数で明示した項目は, 隠し属性があってもこの窓で選べるようにする.
            if !show_hidden && entries.iter().any(|entry| entry.dimmed() && &entry.name == target) {
                self.revealed = Some(target.clone());
            }
        }
        let options = self.options(show_hidden);
        let filter = self.filter();
        self.listing.extend_view(&mut self.rows, entries, options, &filter);
        self.unfiltered_count.set(None);
        self.scroll.set(viewport.restore(&self.rows, page), self.rows.len(), page);
        self.select_requested(page);
    }

    fn finish_listing(&mut self, hwnd: HWND, show_hidden: bool, page: usize) {
        if let Some(replacement) = self.replacement.take() {
            if self.highlight_reread {
                let added = replacement
                    .names()
                    .filter(|name| !self.listing.contains(name))
                    .map(OsStr::to_os_string)
                    .collect();
                self.highlight(hwnd, added);
            }
            self.listing = replacement;
            self.indexed.clear();
            self.update_rows(show_hidden, page);
        } else if !self.indexed.is_empty() {
            // 索引の写しにしかない項目を外し, 直接読んだ結果にそろえる.
            let stale = self.indexed.drain().map(Change::Removed).collect();
            self.listing.apply(PendingChanges::Apply(stale));
            self.update_rows(show_hidden, page);
        }
    }

    pub fn watch_message(
        &mut self,
        hwnd: HWND,
        generation: usize,
        pane: usize,
        number: u32,
        show_hidden: bool,
        page: usize,
    ) -> bool {
        if self.watch.as_ref().is_some_and(|watch| watch.generation == generation) {
            return self.receive_watch(hwnd, pane, number, show_hidden, page);
        }
        false
    }

    fn receive_watch(&mut self, hwnd: HWND, pane: usize, number: u32, show_hidden: bool, page: usize) -> bool {
        if self.events.is_some() {
            return false;
        }
        let mut changed = false;
        while let Some(batch) = self.watch.as_ref().and_then(Watch::take) {
            match self.listing.apply(batch) {
                Update::Reread => {
                    if changed {
                        self.update_rows(show_hidden, page);
                    }
                    diag::log(&format!("watch: {number} reread"));
                    self.reread(hwnd, pane, true);
                    return true;
                }
                Update::Applied(summary) if !summary.is_empty() => {
                    diag::log(&format!(
                        "watch: {number} +{} -{} ~{}",
                        summary.added.len(),
                        summary.removed,
                        summary.modified
                    ));
                    self.highlight(hwnd, summary.added);
                    changed = true;
                }
                Update::Applied(_) => {}
            }
        }
        if changed {
            self.update_rows(show_hidden, page);
        }
        changed
    }

    fn highlight(&mut self, hwnd: HWND, added: Vec<OsString>) {
        if !added.is_empty() {
            let now = Instant::now();
            self.highlights.extend(added.into_iter().map(|name| (name, now)));
            unsafe { SetTimer(Some(hwnd), HIGHLIGHT_TIMER, 33, None) };
        }
    }

    pub fn highlight_tick(&mut self, hwnd: HWND) -> bool {
        let had_highlights = !self.highlights.is_empty();
        self.highlights.retain(|_, started| started.elapsed() < HIGHLIGHT_TIME);
        if self.highlights.is_empty() {
            self.stop_highlight_timer(hwnd);
        }
        had_highlights
    }

    fn stop_highlight_timer(&self, hwnd: HWND) {
        let _ = unsafe { KillTimer(Some(hwnd), HIGHLIGHT_TIMER) };
    }

    pub fn highlight_amount(&self, name: &OsStr) -> f32 {
        self.highlights.get(name).map_or(0.0, |started| {
            let remaining = HIGHLIGHT_TIME.saturating_sub(started.elapsed());
            (remaining.as_secs_f32() / HIGHLIGHT_TIME.as_secs_f32()).powi(2)
        })
    }

    pub fn has_metadata(&self, name: &OsStr) -> bool {
        !self.indexed.contains(name)
    }

    fn select_requested(&mut self, page: usize) {
        let Some(target) = &self.pending_selection else { return };
        if !self.listing.contains(target) || self.indexed.contains(target) {
            return;
        }
        if let Some(index) = self.rows.iter().position(|row| &row.entry().name == target) {
            self.select(SelectionAction::Select(index), page);
        }
    }

    pub fn select(&mut self, action: SelectionAction, page: usize) {
        self.select_with_reveal(action, page, true);
    }

    pub fn select_from_mouse(&mut self, action: SelectionAction) {
        self.select_with_reveal(action, 1, false);
    }

    pub fn clear_selection(&mut self) {
        self.pending_selection = None;
        self.selection = Selection::default();
    }

    fn select_with_reveal(&mut self, action: SelectionAction, page: usize, reveal: bool) {
        self.pending_selection = None;
        self.selection.apply(&self.rows, action);
        if reveal && action != SelectionAction::All {
            if let Some(index) = self.selection.index_in(&self.rows) {
                self.scroll.reveal(index, self.rows.len(), page);
            }
        }
    }

    fn options(&self, show_hidden: bool) -> ViewOptions {
        ViewOptions { sort: self.sort, show_hidden }
    }

    fn filter(&self) -> NameFilter {
        NameFilter::new(self.navigation.filter(), dict::get()).reveal(self.revealed.as_deref())
    }

    pub fn filter_total(&self, show_hidden: bool) -> usize {
        if show_hidden {
            return self.listing.len();
        }
        if let Some(count) = self.unfiltered_count.get() {
            return count;
        }
        let count = self.listing.unfiltered_count(self.revealed.as_deref());
        self.unfiltered_count.set(Some(count));
        count
    }
 
    pub fn clear_revealed(&mut self) {
        self.revealed = None;
    }

    pub fn update_rows(&mut self, show_hidden: bool, page: usize) {
        self.unfiltered_count.set(None);
        let viewport = Viewport::capture(&self.rows, &self.selection, self.scroll.top());
        self.rows = self.listing.view(self.options(show_hidden), &self.filter());
        self.retain_visible_selection();
        self.scroll.set(viewport.restore(&self.rows, page), self.rows.len(), page);
    }

    fn retain_visible_selection(&mut self) {
        if !self.selection.is_empty() {
            let visible: HashSet<_> = self.rows.iter().map(|row| row.entry().name.as_os_str()).collect();
            self.selection.retain(|name| visible.contains(name));
        }
    }

    pub fn row(&self, index: usize) -> Option<&Entry> {
        self.rows.get(index).map(Row::entry)
    }

    pub fn focused(&self) -> Option<&Entry> {
        if self.selection.is_empty() {
            return None;
        }
        let selected = |entry: &&Entry| self.selection.contains(&entry.name);
        self.selection.index_in(&self.rows).and_then(|index| self.row(index))
            .filter(selected).or_else(|| self.rows.iter().map(Row::entry).find(selected))
    }

    pub fn expire_file_status(&mut self) -> bool {
        if self.file_status.as_ref().is_some_and(|(_, until)| Instant::now() < *until) {
            return false;
        }
        self.file_status = None;
        true
    }

    pub fn status(&self) -> String {
        if let Some(error) = &self.address_error {
            return error.clone();
        }
        if let Some((status, _)) = &self.file_status {
            return status.clone();
        }
        if let Some(error) = &self.error {
            return error.clone();
        }
        if self.loading {
            return "Loading…".into();
        }
        let count = self.rows.len();
        let query = self.navigation.filter();
        if count == 0 && !query.is_empty() {
            return format!("No items match \"{query}\"");
        }
        if self.selection.is_empty() {
            format!("{count} items")
        } else {
            format!("{count} items · {} selected", self.selection.len())
        }
    }

    pub fn log_view(&mut self, number: u32, side: &str) {
        let sort = match self.sort {
            SortOrder::NameAscending => "name-asc",
            SortOrder::NameDescending => "name-desc",
            SortOrder::ModifiedDescending => "date-desc",
            SortOrder::ModifiedAscending => "date-asc",
        };
        fn names(row: &Row) -> std::borrow::Cow<'_ , str> {
            row.entry().name.to_string_lossy()
        }
        let rows = self.rows.iter().take(20).map(names).collect::<Vec<_>>().join("|");
        let selected = if self.selection.is_empty() {
            String::new()
        } else {
            self.rows.iter().filter(|row| self.selection.contains(&row.entry().name))
                .map(names).collect::<Vec<_>>().join("|")
        };
        let line = format!(
            "view: {side} {number} {} sort={sort} top={} sel={selected} rows={rows}",
            self.folder().display(), self.scroll.top()
        );
        if self.last_log.as_ref() != Some(&line) {
            diag::log(&line);
            self.last_log = Some(line);
        }
        self.log_status(number);
    }

    pub fn log_status(&mut self, number: u32) {
        let status = self.status();
        if status != self.last_status {
            diag::log(&format!("status: {number} {status}"));
            self.last_status = status;
        }
    }

    pub fn log_filter(&mut self, number: u32, show_hidden: bool) {
        let query = self.navigation.filter();
        if query != self.last_filter {
            diag::log(&format!(
                "filter: {number} \"{query}\" {}/{}",
                self.rows.len(),
                self.filter_total(show_hidden)
            ));
            self.last_filter = query.to_owned();
        }
    }

    pub fn selected_path(&self, entry: &Entry) -> PathBuf {
        self.folder().join(&entry.name)
    }

    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.rows.iter().map(Row::entry)
            .filter(|entry| self.selection.contains(&entry.name))
            .map(|entry| self.selected_path(entry))
            .collect()
    }
}
