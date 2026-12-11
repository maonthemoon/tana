//! Favorites(F65〜F67)の中身と, 設定ファイル(`%APPDATA%\Tana\config.toml`. F76)の読み書き.
//! 画面のスレッドはディスクを待たない(F36). 読むのと書くのは裏のスレッド1つで順に行い, 読んだ結果は
//! トレイの窓へのメッセージで受け取る. 人が直接直したときは, 一覧を出すときと書く前に更新日時を見て読み直す.
//! 書くときは, 裏のスレッドが最後に読んだ設定にFavoritesだけを入れてファイル全体を書く(ほかの設定と知らないキーを残す).

use super::{diag, pane_handles};
use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::SystemTime;
use tana_core::config::{write_file, Config, Language};
use tana_core::favorites::Favorites;
use tana_core::i18n::Lang;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SendMessageW, WM_APP};

/// 裏のスレッドが設定を読み終えた(トレイの窓へ).
pub const WM_CONFIG_READY: u32 = WM_APP + 14;
/// Favoritesが変わった(棚の窓へ). 一覧を描き直す.
pub const WM_FAVORITES_CHANGED: u32 = WM_APP + 15;

enum Job {
    /// 更新日時が前に読んだときから変わっていれば読む.
    Load,
    PocketNotice(tana_core::pocket::AddResult, usize, Vec<String>),
    /// Favoritesを入れてファイル全体を書き直す. `number`は何回目の書き込みか.
    Apply(Operation),
}

#[derive(Clone)]
enum Operation { Add(String), Remove(String), Move(String, bool) }

enum Loaded {
    Favorites(Vec<String>),
    PocketNotice(Lang, tana_core::pocket::AddResult, usize, Vec<String>),
}

#[derive(Default)]
struct Store {
    favorites: Favorites,
    jobs: Option<Sender<Job>>,
    loaded: Option<Receiver<Loaded>>,
}

thread_local! {
    static STORE: RefCell<Store> = RefCell::new(Store::default());
}

/// 設定を読み始める. 読み終えたら`tray`へ`WM_CONFIG_READY`を送る.
pub fn start(tray: HWND) {
    let (jobs, incoming) = mpsc::channel();
    let (send, loaded) = mpsc::channel();
    let tray = tray.0 as usize;
    let spawned = std::thread::Builder::new().name("tana-config".into()).spawn(move || {
        work(incoming, send, tray);
    });
    match spawned {
        Ok(_) => STORE.with_borrow_mut(|store| {
            store.jobs = Some(jobs);
            store.loaded = Some(loaded);
        }),
        Err(error) => diag::log(&format!("error: config: {error}")),
    }
    reload();
}

/// 人が直接直したかもしれないので, 更新日時を見て読み直す. 結果は後で`receive`に届く.
pub fn reload() {
    STORE.with_borrow(|store| {
        if let Some(jobs) = &store.jobs {
            let _ = jobs.send(Job::Load);
        }
    });
}

pub fn pocket_notice(result: tana_core::pocket::AddResult, total: usize, names: Vec<String>) {
    STORE.with_borrow(|store| {
        if let Some(jobs) = &store.jobs {
            let _ = jobs.send(Job::PocketNotice(result, total, names));
        }
    });
}

pub fn current() -> Favorites {
    STORE.with_borrow(|store| store.favorites.clone())
}

/// Favoritesを変えて書き, 全部の窓に知らせる.
pub fn move_favorite(path: &str, up: bool) { operation(Operation::Move(path.to_owned(), up)); }

fn operation(op: Operation) { STORE.with_borrow(|s| if let Some(j) = &s.jobs { let _ = j.send(Job::Apply(op)); }); }

/// 最後に足す. 同じフォルダーがあれば足さずに`false`.
pub fn add(path: &str) -> bool {
    operation(Operation::Add(path.to_owned())); true
}

/// 外した位置を返す.
pub fn remove(path: &str) -> Option<usize> {
    let index = current().position(path)?;
    operation(Operation::Remove(path.to_owned())); Some(index)
}

/// トレイの窓が`WM_CONFIG_READY`を受けたとき.
pub fn receive() {
    let replies: Vec<_> = STORE.with_borrow(|store| {
        store.loaded.as_ref().map(|loaded| loaded.try_iter().collect()).unwrap_or_default()
    });
    let mut changed = false;
    for reply in replies {
        match reply {
            Loaded::Favorites(folders) => STORE.with_borrow_mut(|store| {
                let favorites = Favorites::new(folders);
                changed |= favorites != store.favorites;
                store.favorites = favorites;
            }),
            Loaded::PocketNotice(lang, result, total, names) => unsafe {
                super::pocket::notice(lang, result, total, &names)
            },
        }
    }
    if changed {
        broadcast();
    }
}

fn broadcast() {
    for hwnd in unsafe { pane_handles() } {
        unsafe { SendMessageW(hwnd, WM_FAVORITES_CHANGED, None, None) };
    }
}

fn config_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Tana").join("config.toml"))
}

fn log_error(error: impl std::fmt::Display) {
    diag::log(&format!("config: error {}", error.to_string().replace(['\r', '\n'], " ")));
}

/// 裏のスレッドが持つ, 最後に読んだ設定と, そのときの更新日時.
#[derive(Default)]
struct Disk {
    config: Option<Config>,
    /// 前に読んだか書いたときの更新日時. ファイルがなければ`Some(None)`.
    seen: Option<Option<SystemTime>>,
}

impl Disk {
    /// 更新日時が変わっていれば読み直す. 読み直したら`true`.
    fn load_if_changed(&mut self, path: &Path) -> bool {
        let modified = match fs::metadata(path) {
            Ok(meta) => meta.modified().ok(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                self.config = None;
                log_error(error);
                return false;
            }
        };
        if self.seen == Some(modified) {
            return false;
        }
        let text = match fs::read_to_string(path) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                self.config = None;
                log_error(error);
                return false;
            }
        };
        let (config, errors) = Config::load(text.as_deref());
        for error in errors {
            log_error(error);
        }
        self.config = Some(config);
        self.seen = Some(modified);
        true
    }
}

fn work(jobs: Receiver<Job>, loaded: Sender<Loaded>, tray: usize) {
    let path = config_path();
    if path.is_none() {
        diag::log("config: error APPDATA is not set");
    }
    let mut disk = Disk::default();
    for job in jobs {
        match job {
            Job::Load => {
                if !path.as_ref().is_some_and(|path| disk.load_if_changed(path)) {
                    continue;
                }
                let folders = disk.config.as_ref().map(|config| config.favorites.clone()).unwrap_or_default();
                send_loaded(&loaded, tray, Loaded::Favorites(folders));
            }
            Job::PocketNotice(result, total, names) => {
                if let Some(path) = &path {
                    if disk.load_if_changed(path) {
                        let folders = disk.config.as_ref().map(|config| config.favorites.clone()).unwrap_or_default();
                        send_loaded(&loaded, tray, Loaded::Favorites(folders));
                    }
                }
                let setting = disk.config.as_ref().map_or(Language::default(), |config| config.language);
                let japanese = unsafe { GetUserDefaultUILanguage() } & 0x03ff == 0x11;
                let lang = setting.resolve(if japanese { "ja" } else { "en" });
                send_loaded(&loaded, tray, Loaded::PocketNotice(lang, result, total, names));
            }
            Job::Apply(operation) => {
                let Some(path) = &path else { continue };
                // 更新日時に依存せず, 書く直前に必ず最新ファイルを読む.
                disk.seen = None;
                disk.load_if_changed(path);
                // 読めなかったときは, ほかの設定を消さないよう書かない.
                let Some(config) = disk.config.as_mut() else {
                    log_error("config file could not be read; not writing favorites");
                    continue;
                };
                if config.is_unreadable() { log_error("config file could not be read; not writing favorites"); continue; }
                let mut favorites = Favorites::new(config.favorites.clone());
                let log = match operation {
                    Operation::Add(path) => { let added = favorites.add(&path); format!("fav: {} {path}", if added { "add" } else { "dup" }) }
                    Operation::Remove(path) => { favorites.remove(&path); format!("fav: remove {path}") }
                    Operation::Move(path, up) => { let i = favorites.position(&path); let to = i.and_then(|i| if up { favorites.move_up(i) } else { favorites.move_down(i) }); i.zip(to).map(|(i,to)| format!("fav: move {path} {i}->{to}")).unwrap_or_default() }
                };
                config.favorites = favorites.into_folders();
                if let Err(error) = write_file(path, config) {
                    log_error(error);
                } else if !log.is_empty() {
                    diag::log(&log);
                }
                disk.seen = Some(fs::metadata(path).ok().and_then(|meta| meta.modified().ok()));
                if let Some(config) = disk.config.as_ref() {
                    send_loaded(&loaded, tray, Loaded::Favorites(config.favorites.clone()));
                }
            }
        }
    }
}

fn send_loaded(loaded: &Sender<Loaded>, tray: usize, reply: Loaded) {
    if loaded.send(reply).is_ok() {
        let _ = unsafe { PostMessageW(Some(HWND(tray as *mut _)), WM_CONFIG_READY, WPARAM(0), LPARAM(0)) };
    }
}
