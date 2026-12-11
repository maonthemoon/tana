//! rustyfilesのctxmenu.rsを基に, 選んだ項目のメニューをSTAで読み取って実行する.

use super::{extpin, sta, Popup};
use crate::win::{diag, util::wide_os};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use tana_core::context_menu::{display_name, windows_item_priority};
use windows::core::{Interface, Result, PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IContextMenu, IContextMenu2, IContextMenu3, IShellFolder, SHBindToParent, SHParseDisplayName,
    CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX, CMF_ASYNCVERBSTATE, CMF_EXPLORE, CMIC_MASK_PTINVOKE,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const FIRST: u32 = 1;
const LAST: u32 = 0x7fff;

struct Pidl(*mut ITEMIDLIST);

impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.cast())) };
    }
}

fn parse(path: &Path) -> Result<Pidl> {
    let name = wide_os(path.as_os_str());
    let mut pidl = Pidl(std::ptr::null_mut());
    unsafe { SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut pidl.0, 0, None)? };
    Ok(pidl)
}

fn context(owner: HWND, paths: &[PathBuf]) -> Result<IContextMenu> {
    // 一覧の選択はすべて同じフォルダーにある. 各IDリストは呼び出しが済むまで保つ.
    let items = paths.iter().map(|path| parse(path)).collect::<Result<Vec<_>>>()?;
    let mut children = Vec::with_capacity(items.len());
    let mut child = std::ptr::null_mut();
    let folder: IShellFolder = unsafe { SHBindToParent(items[0].0, Some(&mut child))? };
    children.push(child as *const ITEMIDLIST);
    for item in &items[1..] {
        children.push(unsafe { windows::Win32::UI::Shell::ILFindLastID(item.0) });
    }
    unsafe { folder.GetUIObjectOf(owner, &children, None) }
}

pub enum Item {
    Separator,
    Command { label: String, id: u32, state: MENU_ITEM_STATE },
    Submenu { label: String, items: Vec<Item>, state: MENU_ITEM_STATE },
}

impl Item {
    pub fn label(&self) -> &str {
        match self {
            Self::Command { label, .. } | Self::Submenu { label, .. } => label,
            Self::Separator => "",
        }
    }

    pub fn command_label(&self, command: u32) -> Option<&str> {
        match self {
            Self::Command { label, id, .. } if *id == command => Some(label),
            Self::Submenu { items, .. } => items.iter().find_map(|item| item.command_label(command)),
            _ => None,
        }
    }
}

struct Session {
    _menu: Popup,
    context: IContextMenu,
    folder: PathBuf,
}

thread_local! {
    static SESSIONS: RefCell<HashMap<u64, Session>> = RefCell::new(HashMap::new());
    static NEXT_SESSION: Cell<u64> = const { Cell::new(0) };
}

pub struct Menu {
    id: u64,
    pub items: Vec<Item>,
}

impl Drop for Menu {
    fn drop(&mut self) {
        let id = self.id;
        sta::run(move |_| {
            // 解放時のCOM呼び出しは, SESSIONSの借用を抜けてから行う.
            let session = SESSIONS.with_borrow_mut(|sessions| sessions.remove(&id));
            drop(session);
        });
    }
}

impl Menu {
    pub fn invoke(self, command: u32, x: i32, y: i32, origin: usize, pane: usize, visit: usize) {
        let id = self.id;
        sta::run(move |owner| {
            let session = SESSIONS.with_borrow_mut(|sessions| sessions.remove(&id));
            if let Some(session) = session {
                if let Err(error) = session.invoke(owner, command, POINT { x, y }) {
                    diag::log(&format!("error: Windows menu command: {error}"));
                    let _ = unsafe { PostMessageW(Some(HWND(origin as *mut _)),
                        super::WM_INVOKE_FAILED, WPARAM(pane), LPARAM(visit as isize)) };
                }
                extpin::pin_loaded();
            }
        });
    }
}

impl Session {
    fn invoke(&self, owner: HWND, command: u32, point: POINT) -> Result<()> {
        let offset = (command - FIRST) as usize;
        let dir_w = wide_os(self.folder.as_os_str());
        let dir_a = self.folder.to_str().filter(|path| path.is_ascii())
            .and_then(|path| CString::new(path).ok());
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: 0x4000 | CMIC_MASK_PTINVOKE, // CMIC_MASK_UNICODE
            hwnd: owner,
            lpVerb: PCSTR(offset as *const u8),
            lpVerbW: PCWSTR(offset as *const u16),
            lpDirectory: dir_a.as_ref().map_or(PCSTR::null(), |dir| PCSTR(dir.as_ptr().cast())),
            lpDirectoryW: PCWSTR(dir_w.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: point,
            ..Default::default()
        };
        unsafe { self.context.InvokeCommand(std::ptr::from_ref(&info).cast::<CMINVOKECOMMANDINFO>()) }
    }
}

pub fn build(owner: HWND, paths: &[PathBuf], folder: PathBuf, names: &[String]) -> Result<Option<Menu>> {
    let (context, popup, handler) = query(owner, paths)?;
    let items = handler.read(popup.0, Some(names), 0, true);
    extpin::pin_loaded();
    if items.is_empty() {
        return Ok(None);
    }
    let id = NEXT_SESSION.get();
    NEXT_SESSION.set(id + 1);
    SESSIONS.with_borrow_mut(|sessions| sessions.insert(id, Session { context, _menu: popup, folder }));
    Ok(Some(Menu { id, items }))
}

pub fn sample_names(owner: HWND, path: PathBuf) -> Result<Vec<String>> {
    let (_context, popup, handler) = query(owner, &[path])?;
    // 設定の前方一致が対象にするのは最上位の名前. 見本では子のメニューまで開かない.
    let items = handler.read(popup.0, None, 0, false);
    let mut seen = std::collections::HashSet::new();
    Ok(items.into_iter().filter_map(|item| match item {
        Item::Command { label, .. } | Item::Submenu { label, .. } if seen.insert(label.to_lowercase()) => Some(label),
        _ => None,
    }).collect())
}

fn query(owner: HWND, paths: &[PathBuf]) -> Result<(IContextMenu, Popup, Submenus)> {
    let context = context(owner, paths)?;
    let popup = Popup::new()?;
    let queried = unsafe { context.QueryContextMenu(popup.0, 0, FIRST, LAST, CMF_EXPLORE | CMF_ASYNCVERBSTATE) };
    extpin::pin_loaded();
    queried.ok()?;
    let handler = Submenus { v3: context.cast().ok(), v2: context.cast().ok() };
    Ok((context, popup, handler))
}

struct Submenus {
    v3: Option<IContextMenu3>,
    v2: Option<IContextMenu2>,
}

impl Submenus {
    unsafe fn initialize(&self, menu: HMENU, position: u32) {
        let (wp, lp) = (WPARAM(menu.0 as usize), LPARAM(position as isize));
        if let Some(v3) = &self.v3 {
            let _ = v3.HandleMenuMsg2(WM_INITMENUPOPUP, wp, lp, Some(&mut LRESULT(0)));
        } else if let Some(v2) = &self.v2 {
            let _ = v2.HandleMenuMsg(WM_INITMENUPOPUP, wp, lp);
        }
    }

    fn read(&self, menu: HMENU, names: Option<&[String]>, depth: u8, descend: bool) -> Vec<Item> {
        // 拡張が同じメニューを子として返しても, 再帰が止まるようにする.
        if depth == 16 {
            return Vec::new();
        }
        let mut items = Vec::new();
        let count = unsafe { GetMenuItemCount(Some(menu)) };
        for pos in 0..count.max(0) as u32 {
            let mut buf = [0u16; 512];
            let mut info = MENUITEMINFOW {
                cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_SUBMENU | MIIM_STRING,
                dwTypeData: PWSTR(buf.as_mut_ptr()),
                cch: (buf.len() - 1) as u32,
                ..Default::default()
            };
            if unsafe { GetMenuItemInfoW(menu, pos, true, &mut info) }.is_err() {
                continue;
            }
            if info.fType.contains(MFT_SEPARATOR) {
                if names.is_none() && items.last().is_some_and(|(_, item)| !matches!(item, Item::Separator)) {
                    items.push((0, Item::Separator));
                }
                continue;
            }
            let label = display_name(&String::from_utf16_lossy(&buf[..(info.cch as usize).min(buf.len())]));
            if label.is_empty() {
                continue;
            }
            let priority = match names {
                Some(names) => match windows_item_priority(&label, names) {
                    Some(priority) => priority,
                    None => continue,
                },
                None => 0,
            };
            let state = info.fState;
            let item = if !info.hSubMenu.is_invalid() {
                let children = if descend {
                    unsafe { self.initialize(info.hSubMenu, pos) };
                    let children = self.read(info.hSubMenu, None, depth + 1, true);
                    if children.is_empty() {
                        continue;
                    }
                    children
                } else {
                    Vec::new()
                };
                Item::Submenu { label, items: children, state }
            } else if (FIRST..=LAST).contains(&info.wID) {
                Item::Command { label, id: info.wID, state }
            } else {
                continue;
            };
            items.push((priority, item));
        }
        if items.last().is_some_and(|(_, item)| matches!(item, Item::Separator)) {
            items.pop();
        }
        items.sort_by_key(|(priority, _)| *priority);
        items.into_iter().map(|(_, item)| item).collect()
    }
}
