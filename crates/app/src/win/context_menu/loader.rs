//! 設定とクリップボードの確認を, 窓とシェル拡張から離して行う.

use super::{shell, sta, WM_READY};
use crate::win::{diag, favorites};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::Instant;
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

/// 見本は名前だけを返す. STAの起動や見本の確認を画面のスレッドで待たない.
pub fn sample(
    path: PathBuf,
    cancelled: Arc<AtomicBool>,
    finish: impl FnOnce(PathBuf, Option<Vec<String>>) + Send + 'static,
) {
    let worker = std::thread::Builder::new().name("tana-menu-sample".into()).spawn(move || {
        let path = std::path::absolute(&path).unwrap_or(path);
        if cancelled.load(Relaxed) {
            return;
        }
        if !path.is_file() {
            finish(path, None);
            return;
        }
        sta::run_isolated(move |owner| {
            if cancelled.load(Relaxed) {
                return;
            }
            let names = shell::sample_names(owner, path.clone()).ok();
            if !cancelled.load(Relaxed) {
                finish(path, names);
            }
        });
    });
    if let Err(error) = worker {
        log(format!("error: settings sample: {error}"));
    }
}

struct Request {
    folder: PathBuf,
    paths: Vec<PathBuf>,
    windows: Vec<String>,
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
    favorites::after_reload(move || {
        if let Some(worker) = WORKER.get_or_init(start) {
            let windows = favorites::config().context_menu_windows;
            let _ = worker.send(Request { folder, paths, windows, cancelled, reply });
        }
    });
    receiver
}

fn start() -> Option<mpsc::Sender<Request>> {
    let (send, receive) = mpsc::channel::<Request>();
    std::thread::Builder::new().name("tana-menu-config".into()).spawn(move || {
        for Request { folder, paths, windows, cancelled, reply } in receive {
            if cancelled.load(Relaxed) {
                continue;
            }
            if paths.is_empty() {
                let paste = unsafe { IsClipboardFormatAvailable(CF_HDROP.0.into()) }.is_ok();
                reply.send(Items::Background { paste });
                continue;
            }
            if windows.iter().all(|name| name.trim().is_empty()) {
                reply.send(Items::Own);
                continue;
            }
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
