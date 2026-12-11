//! Favoritesと設定ファイル(`%APPDATA%\Tana\config.toml`. F76)を管理する.
//! 設定ファイルの読み書きは1つのスレッドで順に行い, 結果はトレイの窓へのメッセージで受け取る(F36).

use super::{box_folder, diag, open_file, pane_handles};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::SystemTime;
use tana_core::config::{write_file, Config, Language, Theme};
use tana_core::favorites::Favorites;
use tana_core::i18n::Lang;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SendMessageW, WM_APP};

/// 裏のスレッドからトレイへの設定の通知.
pub const WM_CONFIG_READY: u32 = WM_APP + 14;
pub const WM_CONFIG_TIMEOUT: u32 = WM_APP + 18;
/// Favoritesが変わったことを棚の窓へ知らせる.
pub const WM_FAVORITES_CHANGED: u32 = WM_APP + 15;

enum Job {
    Load(Option<usize>),
    PocketNotice(tana_core::pocket::AddResult, usize, Vec<String>),
    Apply(Operation),
    OpenFile,
    BoxCues(usize),
    ReadAutostart,
    ToggleAutostart,
}

enum Operation {
    Favorite(FavoriteOperation),
    Theme(Theme),
    Language(Language),
    BoxFolder(String),
    BoxDataFolder(String),
    AddWindows(Vec<String>),
    RemoveWindowItem(String),
    MoveWindowItem(String, bool),
}

enum FavoriteOperation {
    Add(String),
    Remove(String),
    Move(String, bool),
}

enum Loaded {
    Config(Config, bool),
    Reloaded(usize),
    PocketNotice(Lang, tana_core::pocket::AddResult, usize, Vec<String>),
    BoxCues(usize, [String; 2]),
    Autostart(bool, bool),
}

#[derive(Default)]
struct Store {
    tray: usize,
    config: Config,
    favorites: Favorites,
    box_cues: [String; 2],
    box_cue_generation: usize,
    autostart: bool,
    jobs: Option<Sender<Job>>,
    loaded: Option<Receiver<Loaded>>,
    callbacks: HashMap<usize, Box<dyn FnOnce()>>,
    next_callback: usize,
}

thread_local! {
    static STORE: RefCell<Store> = RefCell::new(Store::default());
}

pub fn start(tray: HWND) {
    let (jobs, incoming) = mpsc::channel();
    let (send, loaded) = mpsc::channel();
    let tray = tray.0 as usize;
    match std::thread::Builder::new().name("tana-config".into()).spawn(move || work(incoming, send, tray)) {
        Ok(_) => STORE.with_borrow_mut(|store| {
            store.tray = tray;
            store.jobs = Some(jobs);
            store.loaded = Some(loaded);
        }),
        Err(error) => log_error(error),
    }
    reload();
}

fn queue(job: Job) {
    STORE.with_borrow(|store| {
        if let Some(jobs) = &store.jobs {
            let _ = jobs.send(job);
        }
    });
}

/// 人が直接直したかもしれないので, 更新日時を見て読み直す.
pub fn reload() {
    queue(Job::Load(None));
}

/// 最新の設定を画面に反映した後で, 待っていた操作を画面のスレッドで行う.
pub fn after_reload(callback: impl FnOnce() + 'static) {
    after_reload_timeout(None, callback);
}

/// 指定時間内に読み直しが終わらなければ, 現在の設定のまま操作を続ける.
pub fn after_reload_timeout(timeout: Option<std::time::Duration>, callback: impl FnOnce() + 'static) {
    let mut pending = Some(Box::new(callback) as Box<dyn FnOnce()>);
    let mut timeout_info = None;
    STORE.with_borrow_mut(|store| {
        store.next_callback += 1;
        let generation = store.next_callback;
        if store.jobs.as_ref().is_some_and(|jobs| jobs.send(Job::Load(Some(generation))).is_ok()) {
            store.callbacks.insert(generation, pending.take().unwrap());
            if timeout.is_some() {
                timeout_info = Some((generation, store.tray));
            }
        }
    });
    if let (Some(timeout), Some((generation, tray))) = (timeout, timeout_info) {
        let _ = std::thread::Builder::new().name("tana-config-timeout".into()).spawn(move || {
            std::thread::sleep(timeout);
            let _ = unsafe { PostMessageW(Some(HWND(tray as *mut _)), WM_CONFIG_TIMEOUT, WPARAM(generation), LPARAM(0)) };
        });
    }
    if let Some(callback) = pending {
        callback();
    }
}

pub fn pocket_notice(result: tana_core::pocket::AddResult, total: usize, names: Vec<String>) {
    queue(Job::PocketNotice(result, total, names));
}

pub fn config() -> Config {
    STORE.with_borrow(|store| store.config.clone())
}

fn resolve_language(language: Language) -> Lang {
    let japanese = unsafe { GetUserDefaultUILanguage() } & 0x03ff == 0x11;
    language.resolve(if japanese { "ja" } else { "en" })
}

pub fn lang() -> Lang {
    resolve_language(STORE.with_borrow(|store| store.config.language))
}

pub fn current() -> Favorites {
    STORE.with_borrow(|store| store.favorites.clone())
}

pub fn move_favorite(path: &str, up: bool) {
    queue(Job::Apply(Operation::Favorite(FavoriteOperation::Move(path.to_owned(), up))));
}

/// 最後に足す. 表示中の一覧に同じフォルダーがあるかを返す. 書く前にも改めて確かめる.
pub fn add(path: &str) -> bool {
    let new = STORE.with_borrow(|store| store.favorites.position(path).is_none());
    queue(Job::Apply(Operation::Favorite(FavoriteOperation::Add(path.to_owned()))));
    new
}

/// 外した位置を返す.
pub fn remove(path: &str) -> Option<usize> {
    let index = STORE.with_borrow(|store| store.favorites.position(path))?;
    queue(Job::Apply(Operation::Favorite(FavoriteOperation::Remove(path.to_owned()))));
    Some(index)
}

pub fn set_theme(theme: Theme) {
    queue(Job::Apply(Operation::Theme(theme)));
}

pub fn set_language(language: Language) {
    queue(Job::Apply(Operation::Language(language)));
}

pub fn set_box_folder(folder: String) {
    queue(Job::Apply(Operation::BoxFolder(folder)));
}

pub fn set_box_data_folder(folder: String) {
    queue(Job::Apply(Operation::BoxDataFolder(folder)));
}

pub fn add_windows(names: Vec<String>) {
    queue(Job::Apply(Operation::AddWindows(names)));
}

pub fn remove_window_item(name: &str) {
    queue(Job::Apply(Operation::RemoveWindowItem(name.to_owned())));
}

pub fn move_window_item(name: &str, up: bool) {
    queue(Job::Apply(Operation::MoveWindowItem(name.to_owned(), up)));
}

pub fn open_config_file() {
    queue(Job::OpenFile);
}

pub fn box_cues() -> [String; 2] {
    STORE.with_borrow(|store| store.box_cues.clone())
}

pub fn refresh_box_cues() {
    let generation = STORE.with_borrow_mut(|store| {
        store.box_cue_generation += 1;
        store.box_cue_generation
    });
    queue(Job::BoxCues(generation));
}

pub fn autostart() -> bool {
    STORE.with_borrow(|store| store.autostart)
}

pub fn refresh_autostart() {
    queue(Job::ReadAutostart);
}

pub fn toggle_autostart() {
    queue(Job::ToggleAutostart);
}

/// トレイの窓が`WM_CONFIG_READY`を受けたとき. 同期で窓に知らせる前に`STORE`の借用を終える.
pub fn receive() {
    while let Some(reply) = STORE.with_borrow(|store| store.loaded.as_ref()?.try_recv().ok()) {
        match reply {
            Loaded::Config(config, applied) => {
                let previous = STORE.with_borrow_mut(|store| {
                    if store.config.favorites != config.favorites {
                        store.favorites = Favorites::new(config.favorites.clone());
                    }
                    if store.config.box_data_folder != config.box_data_folder {
                        store.box_cues[0].clear();
                    }
                    std::mem::replace(&mut store.config, config)
                });
                let current = self::config();
                if previous.box_data_folder != current.box_data_folder {
                    refresh_box_cues();
                }
                super::config_changed(&previous, &current, applied);
                if previous.favorites != current.favorites {
                    for hwnd in unsafe { pane_handles() } {
                        unsafe { SendMessageW(hwnd, WM_FAVORITES_CHANGED, None, None) };
                    }
                }
            }
            Loaded::Reloaded(generation) => {
                let callback = STORE.with_borrow_mut(|store| store.callbacks.remove(&generation));
                if let Some(callback) = callback {
                    callback();
                }
            }
            Loaded::PocketNotice(lang, result, total, names) => unsafe {
                super::pocket::notice(lang, result, total, &names);
            },
            Loaded::BoxCues(generation, cues) => {
                let current = STORE.with_borrow_mut(|store| {
                    if store.box_cue_generation != generation {
                        return None;
                    }
                    store.box_cues = cues;
                    Some(store.config.clone())
                });
                if let Some(config) = current {
                    super::config_changed(&config, &config, false);
                }
            }
            Loaded::Autostart(on, applied) => {
                let config = STORE.with_borrow_mut(|store| {
                    store.autostart = on;
                    store.config.clone()
                });
                super::config_changed(&config, &config, applied);
            }
        }
    }
}

pub fn config_timeout(generation: usize) {
    let callback = STORE.with_borrow_mut(|store| store.callbacks.remove(&generation));
    if let Some(callback) = callback {
        callback();
    }
}

fn config_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Tana").join("config.toml"))
}

fn log_error(error: impl std::fmt::Display) {
    diag::log(&format!("config: error {}", error.to_string().replace(['\r', '\n'], " ")));
}

#[derive(Default)]
struct Disk {
    config: Config,
    /// 前に読んだか書いたときの更新日時. ファイルがなければ`Some(None)`.
    seen: Option<Option<SystemTime>>,
}

impl Disk {
    fn read(&mut self, path: &Path, force: bool) -> io::Result<bool> {
        let modified = match fs::metadata(path) {
            Ok(meta) => Some(meta.modified()?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        if !force && self.seen == Some(modified) {
            return Ok(false);
        }
        let text = match fs::read_to_string(path) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let (config, errors) = Config::load(text.as_deref());
        let changed = self.seen != Some(modified) || self.config != config;
        if changed {
            if self.seen.is_some() {
                diag::log("config: reload");
            }
            for error in errors {
                log_error(error);
            }
        }
        self.config = config;
        self.seen = Some(modified);
        Ok(changed)
    }

    fn write(&mut self, path: &Path, config: Config) -> io::Result<()> {
        write_file(path, &config)?;
        self.config = config;
        self.seen = fs::metadata(path).and_then(|meta| meta.modified()).ok().map(Some);
        Ok(())
    }

    fn publish(&self, loaded: &Sender<Loaded>, tray: usize, applied: bool) {
        box_folder::configure(&self.config.box_folder, &self.config.box_data_folder);
        send_loaded(loaded, tray, Loaded::Config(self.config.clone(), applied));
    }

    fn sync(&mut self, path: &Path, force: bool, loaded: &Sender<Loaded>, tray: usize) -> bool {
        match self.read(path, force) {
            Ok(changed) => {
                if changed {
                    self.publish(loaded, tray, false);
                }
                true
            }
            Err(error) => {
                log_error(error);
                false
            }
        }
    }
}

/// 設定を1項目ずつ変更する. 書く直前に読み直した設定へ加えるので, ほかの項目と知らないキーは残る.
impl Operation {
    fn apply(self, config: &mut Config) -> Option<String> {
        match self {
            Self::Favorite(operation) => operation.apply(&mut config.favorites),
            Self::Theme(theme) => {
                config.theme = theme;
                Some(format!("settings: set theme={}", theme.as_str()))
            }
            Self::Language(language) => {
                config.language = language;
                Some(format!("settings: set language={}", language.as_str()))
            }
            Self::BoxFolder(folder) => {
                let log = format!("settings: set box folder={folder}");
                config.box_folder = folder;
                Some(log)
            }
            Self::BoxDataFolder(folder) => {
                let log = format!("settings: set box data_folder={folder}");
                config.box_data_folder = folder;
                Some(log)
            }
            Self::AddWindows(names) => {
                let added = config.add_windows_items(names);
                (!added.is_empty()).then(|| format!("settings: add windows {}", added.join(" | ")))
            }
            Self::RemoveWindowItem(name) => {
                config.remove_windows_item(&name);
                None
            }
            Self::MoveWindowItem(name, up) => {
                config.move_windows_item(&name, up);
                None
            }
        }
    }
}

impl FavoriteOperation {
    fn apply(self, folders: &mut Vec<String>) -> Option<String> {
        let mut favorites = Favorites::new(std::mem::take(folders));
        let log = match self {
            Self::Add(path) => {
                let added = favorites.add(&path);
                Some(format!("fav: {} {path}", if added { "add" } else { "dup" }))
            }
            Self::Remove(path) => favorites.remove(&path).map(|_| format!("fav: remove {path}")),
            Self::Move(path, up) => favorites.position(&path).and_then(|from| {
                let to = if up { favorites.move_up(from) } else { favorites.move_down(from) }?;
                Some(format!("fav: move {path} {from}->{to}"))
            }),
        };
        *folders = favorites.into_folders();
        log
    }
}

fn apply(disk: &mut Disk, path: &Path, op: Operation, loaded: &Sender<Loaded>, tray: usize) {
    // 書く直前は更新日時が同じでも実際の中身を読み, 人が書いたキーを消さない.
    if !disk.sync(path, true, loaded, tray) {
        disk.publish(loaded, tray, false);
        return;
    }
    let mut updated = disk.config.clone();
    let log_duplicate = matches!(op, Operation::Favorite(FavoriteOperation::Add(_)));
    let log = op.apply(&mut updated);
    if updated == disk.config {
        if let Some(log) = log.filter(|_| log_duplicate) {
            diag::log(&log);
        }
        return;
    }
    match disk.write(path, updated) {
        Ok(()) => {
            if let Some(log) = log {
                diag::log(&log);
            }
            disk.publish(loaded, tray, true);
        }
        Err(error) => {
            log_error(error);
            disk.publish(loaded, tray, false);
        }
    }
}

fn open_config(disk: &mut Disk, path: &Path) -> io::Result<()> {
    match fs::metadata(path) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let config = if disk.config.is_unreadable() { Config::default() } else { disk.config.clone() };
            disk.write(path, config)?;
        }
        Err(error) => return Err(error),
    }
    open_file::open(path.to_path_buf());
    Ok(())
}

fn work(jobs: Receiver<Job>, loaded: Sender<Loaded>, tray: usize) {
    let path = config_path();
    if path.is_none() {
        log_error("APPDATA is not set");
    }
    let mut disk = Disk::default();
    for job in jobs {
        match job {
            Job::Load(callback) => {
                if let Some(path) = &path {
                    disk.sync(path, false, &loaded, tray);
                }
                if let Some(callback) = callback {
                    send_loaded(&loaded, tray, Loaded::Reloaded(callback));
                }
            }
            Job::PocketNotice(result, total, names) => {
                if let Some(path) = &path {
                    disk.sync(path, false, &loaded, tray);
                }
                let lang = resolve_language(disk.config.language);
                send_loaded(&loaded, tray, Loaded::PocketNotice(lang, result, total, names));
            }
            Job::Apply(op) => {
                if let Some(path) = &path {
                    apply(&mut disk, path, op, &loaded, tray);
                }
            }
            Job::OpenFile => {
                if let Some(path) = &path {
                    if let Err(error) = open_config(&mut disk, path) {
                        log_error(error);
                    }
                }
            }
            Job::BoxCues(generation) => {
                let data = disk.config.box_data_folder.clone();
                let loaded = loaded.clone();
                if let Err(error) = std::thread::Builder::new().name("tana-box-settings".into()).spawn(move || {
                    send_loaded(&loaded, tray, Loaded::BoxCues(generation, box_folder::cues(&data)));
                }) {
                    log_error(error);
                }
            }
            Job::ReadAutostart => {
                send_loaded(&loaded, tray, Loaded::Autostart(read_autostart(), false));
            }
            Job::ToggleAutostart => {
                let on = !read_autostart();
                let applied = match write_autostart(on) {
                    Ok(()) => {
                        diag::log(if on { "settings: autostart on" } else { "settings: autostart off" });
                        true
                    }
                    Err(error) => {
                        log_error(error);
                        false
                    }
                };
                send_loaded(&loaded, tray, Loaded::Autostart(read_autostart(), applied));
            }
        }
    }
}

fn send_loaded(loaded: &Sender<Loaded>, tray: usize, reply: Loaded) {
    if loaded.send(reply).is_ok() {
        let _ = unsafe { PostMessageW(Some(HWND(tray as *mut _)), WM_CONFIG_READY, WPARAM(0), LPARAM(0)) };
    }
}

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("Tana");

fn read_autostart() -> bool {
    let mut bytes = 0;
    let result = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, RRF_RT_REG_SZ, None, None, Some(&mut bytes))
    };
    result.is_ok() && bytes > 2
}

fn write_autostart(on: bool) -> io::Result<()> {
    if !on {
        let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE) };
        return if result.is_ok() || matches!(result, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(result.0 as i32))
        };
    }
    let exe = std::env::current_exe()?;
    let command: Vec<u16> = std::iter::once(b'"' as u16)
        .chain(exe.as_os_str().encode_wide())
        .chain([b'"' as u16, 0])
        .collect();
    unsafe {
        let mut key = HKEY::default();
        let opened = RegCreateKeyExW(
            HKEY_CURRENT_USER, RUN_KEY, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE, None, &mut key, None,
        );
        if !opened.is_ok() {
            return Err(io::Error::from_raw_os_error(opened.0 as i32));
        }
        let value = std::slice::from_raw_parts(command.as_ptr().cast(), command.len() * 2);
        let written = RegSetValueExW(key, RUN_VALUE, None, REG_SZ, Some(value));
        let _ = RegCloseKey(key);
        if written.is_ok() { Ok(()) } else { Err(io::Error::from_raw_os_error(written.0 as i32)) }
    }
}
