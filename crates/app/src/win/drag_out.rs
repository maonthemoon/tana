//! rustyfilesのdnd.rsを基に, シェルと同じデータで外へドラッグする.

use super::{clipboard::{set_drop_paths, ItemId}, diag, drag_drop::Ole, util::wide_os};
use std::path::PathBuf;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};
use windows::core::{Result, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{ILFindLastID, IShellFolder, SHCreateDataObject, SHDoDragDrop, SHGetDesktopFolder};
use windows::Win32::UI::WindowsAndMessaging::*;

static BUSY: AtomicBool = AtomicBool::new(false);
static ACTIVE: Mutex<Option<Arc<[PathBuf]>>> = Mutex::new(None);

pub(super) fn active_paths() -> Option<Arc<[PathBuf]>> {
    ACTIVE.lock().unwrap().clone()
}

pub(super) fn start(hwnd: HWND, paths: Vec<PathBuf>) {
    if paths.is_empty() || BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let owner = hwnd.0 as usize;
    let ui = unsafe { GetCurrentThreadId() };
    let result = std::thread::Builder::new().name("tana-drag".into()).spawn(move || {
        let count = paths.len();
        let result = unsafe { drag(HWND(owner as *mut _), ui, paths.into()) };
        BUSY.store(false, Ordering::Release);
        match result {
            Ok(DROPEFFECT_NONE) => {},
            Ok(effect) => {
                let verb = match effect {
                    DROPEFFECT_MOVE => "move",
                    DROPEFFECT_COPY => "copy",
                    DROPEFFECT_LINK => "link",
                    _ => "none",
                };
                diag::log(&format!("drag: out {count} effect={verb}"));
            }
            Err(error) => diag::log(&format!("error: drag: {error}")),
        }
    });
    if let Err(error) = result {
        BUSY.store(false, Ordering::Release);
        diag::log(&format!("error: drag: {error}"));
    }
}

unsafe fn drag(owner: HWND, ui: u32, paths: Arc<[PathBuf]>) -> Result<DROPEFFECT> {
    let _ole = Ole::initialize()?;
    let data = data_object(&paths)?;
    // AttachThreadInputには双方のメッセージキューが必要.
    let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
    let thread = GetCurrentThreadId();
    let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
    let left = if swapped { VK_RBUTTON } else { VK_LBUTTON };
    let right = if swapped { VK_LBUTTON } else { VK_RBUTTON };
    if GetAsyncKeyState(left.0.into()) >= 0 || !IsWindow(Some(owner)).as_bool() {
        return Ok(DROPEFFECT_NONE);
    }
    let attached = AttachThreadInput(thread, ui, true).as_bool();
    // 入力をつないだときに消えるボタンと修飾キーの状態を, 実際の状態に戻す.
    let mut keys = [0u8; 256];
    let held = GetAsyncKeyState(left.0.into()) < 0;
    let effect = if held {
        if GetKeyboardState(&mut keys).is_ok() {
            for (logical, physical) in [(VK_LBUTTON, left), (VK_RBUTTON, right),
                (VK_CONTROL, VK_CONTROL), (VK_SHIFT, VK_SHIFT), (VK_MENU, VK_MENU)]
            {
                let down = GetAsyncKeyState(physical.0.into()) < 0;
                let state = &mut keys[logical.0 as usize];
                *state = (*state & 0x7f) | (u8::from(down) << 7);
            }
            let _ = SetKeyboardState(&keys);
        }
        *ACTIVE.lock().unwrap() = Some(paths);
        let result = SHDoDragDrop(Some(owner), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK);
        *ACTIVE.lock().unwrap() = None;
        result
    } else {
        Ok(DROPEFFECT_NONE)
    };
    if attached {
        let _ = AttachThreadInput(thread, ui, false);
    }
    effect
}

unsafe fn data_object(paths: &[PathBuf]) -> Result<IDataObject> {
    let parent = paths.first().and_then(|path| path.parent()).ok_or(E_FAIL)?;
    let parent = ItemId::parse(parent.as_os_str()).ok_or(E_FAIL)?;
    let folder: Option<IShellFolder> = SHGetDesktopFolder().and_then(|desktop| desktop.BindToObject(parent.0, None)).ok();
    let mut ids = Vec::with_capacity(paths.len());
    for path in paths {
        let relative = folder.as_ref().zip(path.file_name()).and_then(|(folder, name)| {
            let name = wide_os(name);
            let mut item = std::ptr::null_mut();
            folder.ParseDisplayName(HWND::default(), None, PCWSTR(name.as_ptr()), None,
                &mut item, std::ptr::null_mut()).ok()?;
            (!item.is_null()).then_some(ItemId(item))
        });
        ids.push(match relative {
            Some(id) => (id, true),
            None => (ItemId::parse(path.as_os_str()).ok_or(E_FAIL)?, false),
        });
    }
    let children: Vec<*const ITEMIDLIST> = ids.iter().map(|(id, relative)| {
        if *relative { id.0.cast_const() } else { ILFindLastID(id.0).cast_const() }
    }).collect();
    let data = SHCreateDataObject(Some(parent.0), Some(&children), None)?;
    set_drop_paths(&data, paths)?;
    Ok(data)
}
