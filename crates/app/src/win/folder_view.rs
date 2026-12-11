//! 読み込みと, 窓に表示する一覧の状態.

use super::{diag, dict, read_folder, util::wide_os};
use read_folder::ReadEvent;
use std::cell::Cell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use tana_core::listing::{
    Entry, Listing, NameFilter, ReadGeneration, Row, ScrollPosition, Selection, SelectionAction,
    SortOrder, ViewOptions, Viewport,
};
use tana_core::navigation::Navigation;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

pub const LOADING_TIMER: usize = 1;
pub const READ_TIMER: usize = 2;
const LOADING_DELAY: Duration = Duration::from_millis(400);

pub struct FolderView {
    pub navigation: Navigation,
    pub rows: Vec<Row>,
    pub selection: Selection,
    pub scroll: ScrollPosition,
    pub sort: SortOrder,
    pub wheel_remainder: i32,
    listing: Listing,
    read: ReadGeneration,
    events: Option<Receiver<ReadEvent>>,
    started: Instant,
    loading: bool,
    read_scheduled: bool,
    error: Option<String>,
    pub address_error: Option<String>,
    pending_selection: Option<OsString>,
    revealed: Option<OsString>,
    unfiltered_count: Cell<Option<usize>>,
    last_log: Option<String>,
    last_filter: String,
}

impl FolderView {
    pub fn new(folder: &Path, select: Option<OsString>) -> Self {
        Self {
            navigation: Navigation::with_path(folder.as_os_str()),
            rows: Vec::new(),
            selection: Selection::default(),
            scroll: ScrollPosition::default(),
            sort: SortOrder::default(),
            wheel_remainder: 0,
            listing: Listing::default(),
            read: ReadGeneration::default(),
            events: None,
            started: Instant::now(),
            loading: false,
            read_scheduled: false,
            error: None,
            address_error: None,
            pending_selection: select,
            revealed: None,
            unfiltered_count: Cell::default(),
            last_log: None,
            last_filter: String::new(),
        }
    }

    pub fn folder(&self) -> &Path {
        Path::new(self.navigation.current_path())
    }

    pub fn title(&self) -> Vec<u16> {
        wide_os(self.folder().file_name().unwrap_or(self.folder().as_os_str()))
    }

    pub fn restart(&mut self, hwnd: HWND, select: Option<OsString>) {
        self.rows.clear();
        self.selection = Selection::default();
        self.scroll = ScrollPosition::default();
        self.wheel_remainder = 0;
        self.listing = Listing::default();
        self.pending_selection = select;
        self.revealed = None;
        self.unfiltered_count.set(None);
        self.start(hwnd);
    }

    pub fn start(&mut self, hwnd: HWND) {
        let ticket = self.read.begin();
        self.events = None;
        self.stop_read_timer(hwnd);
        self.started = Instant::now();
        self.loading = false;
        self.error = None;
        self.stop_timer(hwnd);
        match read_folder::start(hwnd, self.folder().to_path_buf(), ticket) {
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
        self.stop_read_timer(hwnd);
        self.stop_timer(hwnd);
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
        if self.read.accepts(generation) && !self.read_scheduled {
            // タイマーは入力と描画の後に届くので, 次々と読み込んでも操作を先に処理できる.
            self.read_scheduled = unsafe { SetTimer(Some(hwnd), READ_TIMER, 16, None) } != 0;
        }
    }

    fn stop_read_timer(&mut self, hwnd: HWND) {
        self.read_scheduled = false;
        let _ = unsafe { KillTimer(Some(hwnd), READ_TIMER) };
    }

    pub fn receive(&mut self, hwnd: HWND, number: u32, show_hidden: bool, page: usize) -> bool {
        let Some(events) = &self.events else {
            self.stop_read_timer(hwnd);
            return false;
        };
        let mut entries = Vec::new();
        let mut finished = None;
        // 1回に扱う量を区切って, 次の入力や描画に処理を戻す.
        for _ in 0..4 {
            match events.try_recv() {
                Ok(ReadEvent::Entries(batch)) => entries.extend(batch),
                Ok(ReadEvent::Finished { result, elapsed }) => {
                    finished = Some((result, elapsed));
                    break;
                }
                Err(_) => break,
            }
        }
        if entries.is_empty() && finished.is_none() {
            self.stop_read_timer(hwnd);
            return false;
        }
        self.stop_timer(hwnd);
        self.loading = false;
        if !entries.is_empty() {
            let viewport = Viewport::capture(&self.rows, &self.selection, self.scroll.top());
            if let Some(target) = &self.pending_selection {
                // 引数で明示した項目は, 隠し属性があってもこの窓で選べるようにする.
                if !show_hidden {
                    self.revealed = entries.iter()
                        .find(|entry| entry.dimmed() && &entry.name == target)
                        .map(|entry| entry.name.clone());
                }
            }
            let options = self.options(show_hidden);
            let filter = self.filter();
            self.listing.extend_view(&mut self.rows, entries, options, &filter);
            self.unfiltered_count.set(None);
            self.scroll.set(viewport.restore(&self.rows, page), self.rows.len(), page);
            self.select_requested(page);
        }
        if let Some((result, elapsed)) = finished {
            self.cancel(hwnd);
            match result {
                Ok(count) => diag::log(&format!(
                    "list: {number} {} {count} items {}ms",
                    self.folder().display(), elapsed.as_millis()
                )),
                Err(error) => self.error = Some(read_folder::error_text(&error)),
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
        }
        true
    }

    fn select_requested(&mut self, page: usize) {
        let Some(target) = &self.pending_selection else { return };
        if !self.listing.contains(target) {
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
        let visible: std::collections::HashSet<_> =
            self.rows.iter().map(|row| row.entry().name.as_os_str()).collect();
        self.selection.retain(|name| visible.contains(name));
        self.scroll.set(viewport.restore(&self.rows, page), self.rows.len(), page);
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

    pub fn status(&self) -> String {
        if let Some(error) = &self.address_error {
            return error.clone();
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

    pub fn log_view(&mut self, number: u32) {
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
            "view: {number} {} sort={sort} top={} sel={selected} rows={rows}",
            self.folder().display(), self.scroll.top()
        );
        if self.last_log.as_ref() != Some(&line) {
            diag::log(&line);
            self.last_log = Some(line);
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
}
