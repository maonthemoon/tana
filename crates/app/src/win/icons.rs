//! hikidashiの icons.rs から, 拡張子とフォルダーでWindowsのアイコンを引く部分を流用.

use super::util::wide_os;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use tana_core::listing::Entry;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_ICONS_READY: u32 = WM_APP + 4;

thread_local! {
    static ICONS: RefCell<Option<Icons>> = const { RefCell::new(None) };
}

#[derive(Clone, Eq, Hash, PartialEq)]
pub(super) enum Kind {
    Folder,
    Extension(OsString),
}

impl Kind {
    pub(super) fn file(name: &OsStr) -> Self {
        let extension = Path::new(name).extension().unwrap_or(OsStr::new(""));
        Self::Extension(extension.to_ascii_lowercase())
    }

    pub(super) fn entry(entry: &Entry) -> Self {
        if entry.attributes.directory { Self::Folder } else { Self::file(&entry.name) }
    }
}

struct Icon(usize);

impl Icon {
    fn handle(&self) -> HICON {
        HICON(self.0 as *mut _)
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        let _ = unsafe { DestroyIcon(self.handle()) };
    }
}

struct Icons {
    cache: HashMap<Kind, Option<Icon>>,
    requests: Sender<Kind>,
    results: Receiver<(Kind, Option<Icon>)>,
}

pub fn initialize(notify: HWND) {
    let (requests, wanted) = mpsc::channel();
    let (loaded, results) = mpsc::channel();
    let notify = notify.0 as usize;
    let worker = std::thread::Builder::new()
        .name("tana-icons".into())
        .spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                return;
            }
            for kind in wanted {
                let icon = load_by_type(&kind);
                if loaded.send((kind, icon)).is_err() {
                    break;
                }
                let _ = PostMessageW(
                    Some(HWND(notify as *mut _)),
                    WM_ICONS_READY,
                    Default::default(),
                    Default::default(),
                );
            }
            CoUninitialize();
        });
    if worker.is_ok() {
        ICONS.set(Some(Icons {
            cache: HashMap::new(),
            requests,
            results,
        }));
    }
}

/// 拡張子(またはフォルダー)のアイコンを引く. 実ファイルのパスをシェルへ渡さない.
unsafe fn load_by_type(kind: &Kind) -> Option<Icon> {
    let (name, attr) = match kind {
        Kind::Folder => (OsString::from("folder"), FILE_ATTRIBUTE_DIRECTORY),
        Kind::Extension(ext) => {
            let mut name = OsString::from("x");
            if !ext.is_empty() {
                name.push(".");
                name.push(ext);
            }
            (name, FILE_ATTRIBUTE_NORMAL)
        }
    };
    let name = wide_os(&name);
    let mut info = SHFILEINFOW::default();
    let result = SHGetFileInfoW(
        PCWSTR(name.as_ptr()),
        attr,
        Some(&mut info),
        std::mem::size_of::<SHFILEINFOW>() as u32,
        SHGFI_ICON | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES,
    );
    (result != 0 && !info.hIcon.is_invalid()).then(|| Icon(info.hIcon.0 as usize))
}

pub(super) fn receive() -> Vec<Kind> {
    ICONS.with_borrow_mut(|icons| {
        let Some(icons) = icons else { return Vec::new() };
        let mut changed = Vec::new();
        for (kind, icon) in icons.results.try_iter() {
            if icon.is_some() {
                changed.push(kind.clone());
            }
            icons.cache.insert(kind, icon);
        }
        changed
    })
}

pub unsafe fn draw(hdc: HDC, entry: &Entry, x: i32, y: i32, size: i32) {
    draw_kind(hdc, Kind::entry(entry), x, y, size);
}

/// フォルダーのアイコン. Favoritesの行はディスクを読まずに描く.
pub(super) unsafe fn draw_folder(hdc: HDC, x: i32, y: i32, size: i32) {
    draw_kind(hdc, Kind::Folder, x, y, size);
}

pub(super) unsafe fn draw_file(hdc: HDC, name: &OsStr, x: i32, y: i32, size: i32) {
    draw_kind(hdc, Kind::file(name), x, y, size);
}

unsafe fn draw_kind(hdc: HDC, kind: Kind, x: i32, y: i32, size: i32) {
    ICONS.with_borrow_mut(|icons| {
        let Some(icons) = icons else { return };
        let icon = icons.cache.entry(kind.clone()).or_insert_with(|| {
            let _ = icons.requests.send(kind);
            None
        });
        if let Some(icon) = icon {
            let _ = DrawIconEx(hdc, x, y, icon.handle(), size, size, 0, None, DI_NORMAL);
        }
    });
}
