//! 設定とクリップボードの確認を, 窓とシェル拡張から離して行う.

use super::{shell, sta, WM_READY};
use crate::win::{dark, diag};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::{Instant, SystemTime};
use tana_core::context_menu::windows_items;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;
use windows::Win32::System::Ole::CF_HDROP;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub enum Items {
    Own,
    Background { paste: bool },
    Windows(shell::Menu),
}

pub struct Reply {
    pub items: Items,
    pub ready: Instant,
}

struct Request {
    folder: PathBuf,
    paths: Vec<PathBuf>,
    cancelled: Arc<AtomicBool>,
    reply: ReplyTo,
}

struct ReplyTo {
    hwnd: usize,
    pane: usize,
    sender: Option<mpsc::Sender<Reply>>,
}

impl ReplyTo {
    fn send(mut self, items: Items) {
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(Reply { items, ready: Instant::now() });
        }
    }
}

impl Drop for ReplyTo {
    fn drop(&mut self) {
        drop(self.sender.take());
        let _ = unsafe { PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_READY, WPARAM(0), LPARAM(self.pane as isize)) };
    }
}

pub fn load(hwnd: HWND, pane: usize, folder: PathBuf, paths: Vec<PathBuf>, cancelled: Arc<AtomicBool>) -> mpsc::Receiver<Reply> {
    static WORKER: OnceLock<Option<mpsc::Sender<Request>>> = OnceLock::new();
    let (sender, receiver) = mpsc::channel();
    let reply = ReplyTo { hwnd: hwnd.0 as usize, pane, sender: Some(sender) };
    if let Some(worker) = WORKER.get_or_init(start) {
        let _ = worker.send(Request { folder, paths, cancelled, reply });
    }
    receiver
}

fn start() -> Option<mpsc::Sender<Request>> {
    let (send, receive) = mpsc::channel::<Request>();
    std::thread::Builder::new().name("tana-menu-config".into()).spawn(move || {
        dark::prepare_menu();
        let mut config = Config::default();
        for Request { folder, paths, cancelled, reply } in receive {
            if cancelled.load(Relaxed) {
                continue;
            }
            if paths.is_empty() {
                let paste = unsafe { IsClipboardFormatAvailable(CF_HDROP.0.into()) }.is_ok();
                reply.send(Items::Background { paste });
                config.reload();
                continue;
            }
            config.reload();
            if config.windows.iter().all(|name| name.trim().is_empty()) {
                reply.send(Items::Own);
                continue;
            }
            let windows = config.windows.clone();
            sta::run(move |owner| {
                if cancelled.load(Relaxed) {
                    return;
                }
                match shell::build(owner, &paths, folder, &windows) {
                    Ok(Some(menu)) => reply.send(Items::Windows(menu)),
                    Ok(None) => reply.send(Items::Own),
                    Err(error) => {
                        diag::log(&format!("error: reading Windows menu: {error}"));
                        reply.send(Items::Own);
                    }
                }
            });
        }
    }).ok()?;
    Some(send)
}

pub fn log(message: String) {
    static LOG: OnceLock<Option<mpsc::Sender<String>>> = OnceLock::new();
    if let Some(log) = LOG.get_or_init(|| {
        let (send, receive) = mpsc::channel::<String>();
        std::thread::Builder::new().name("tana-menu-log".into()).spawn(move || {
            for message in receive {
                diag::log(&message);
            }
        }).ok()?;
        Some(send)
    }) {
        let _ = log.send(message);
    }
}

#[derive(Default)]
struct Config {
    modified: Option<SystemTime>,
    windows: Vec<String>,
}

impl Config {
    fn reload(&mut self) {
        let Some(appdata) = std::env::var_os("APPDATA") else { return };
        let path = PathBuf::from(appdata).join("Tana").join("config.toml");
        let modified = match fs::metadata(&path).and_then(|meta| meta.modified()) {
            Ok(modified) => modified,
            Err(error) => {
                *self = Self::default();
                if error.kind() != io::ErrorKind::NotFound {
                    diag::log(&format!("config: error {error}"));
                }
                return;
            }
        };
        if self.modified == Some(modified) {
            return;
        }
        self.windows = match fs::read_to_string(&path) {
            Ok(text) => {
                self.modified = Some(modified);
                match windows_items(Some(&text)) {
                    Ok(names) => names,
                    Err(error) => {
                        diag::log(&format!("config: error {}", error.to_string().replace(['\r', '\n'], " ")));
                        Vec::new()
                    }
                }
            }
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    diag::log(&format!("config: error {error}"));
                }
                self.modified = None;
                Vec::new()
            }
        };
    }
}
