//! rustyfilesのclipboard.rsを基に, エクスプローラーとファイルを受け渡す.

use super::{diag, util::wide_os};
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;
use tana_core::fileops::{copy_paths, Operation};
use windows::core::{w, Error, Result, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, IDataObject, COINIT_APARTMENTTHREADED, DVASPECT_CONTENT,
    FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    DragQueryFileW, ILClone, ILFindLastID, ILFree, ILGetSize, ILRemoveLastID, SHParseDisplayName,
    DROPFILES, HDROP,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_CLIPBOARD_RESULT: u32 = WM_APP + 10;
const DROPEFFECT_COPY: u32 = 1;
const DROPEFFECT_MOVE: u32 = 2;
const DROPEFFECT_LINK: u32 = 4;

pub struct Files {
    pub paths: Vec<PathBuf>,
    pub operation: Operation,
    pub sequence: u32,
}

pub enum Request {
    SetFiles(Vec<PathBuf>, Operation),
    SetPaths(Vec<PathBuf>),
    GetFiles(PathBuf),
    ClearCut(u32),
}

pub enum Reply {
    Status(String),
    Paste(Files, PathBuf),
}

pub struct Worker {
    pub send: Sender<(usize, Request)>,
    pub replies: Receiver<(usize, Reply)>,
}

impl Worker {
    pub fn start(owner: HWND) -> std::io::Result<Self> {
        let (send, requests) = mpsc::channel();
        let (results, replies) = mpsc::channel();
        let owner = owner.0 as usize;
        std::thread::Builder::new().name("tana-clipboard".into()).spawn(move || {
            let owner = HWND(owner as *mut _);
            let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            for (id, request) in requests {
                let Some(reply) = process(owner, request, com) else { continue };
                if results.send((id, reply)).is_err() {
                    break;
                }
                let _ = unsafe { PostMessageW(Some(owner), WM_CLIPBOARD_RESULT, WPARAM(0), LPARAM(0)) };
            }
            if com {
                unsafe { CoUninitialize() };
            }
        })?;
        Ok(Self { send, replies })
    }
}

fn process(owner: HWND, request: Request, com: bool) -> Option<Reply> {
    let result = match request {
        Request::SetFiles(paths, operation) => {
            set_files(owner, &paths, operation, com).map(|()| {
                let verb = if operation == Operation::Copy { "copy" } else { "cut" };
                diag::log(&format!("clip: set {verb} {}", paths.len()));
                Reply::Status(operation.clipboard_status(paths.len()))
            })
        }
        Request::SetPaths(paths) => {
            let (text, status) = copy_paths(&paths)?;
            set_text(owner, &text).map(|()| {
                diag::log(&format!("clip: path {}", paths.len()));
                Reply::Status(status)
            })
        }
        Request::GetFiles(destination) => get_files(owner).map(|files| match files {
            Some(files) => Reply::Paste(files, destination),
            None => {
                diag::log("clip: empty");
                Reply::Status("Nothing to paste".into())
            }
        }),
        Request::ClearCut(sequence) => {
            if let Err(error) = clear_cut(owner, sequence) {
                diag::log(&format!("error: clearing clipboard: {error}"));
            }
            return None;
        }
    };
    Some(result.unwrap_or_else(|error| {
        diag::log(&format!("error: clipboard: {error}"));
        Reply::Status(format!("Can't use clipboard: {error}"))
    }))
}

struct Clipboard;

impl Clipboard {
    fn open(owner: HWND) -> Result<Self> {
        for _ in 0..10 {
            if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
                return Ok(Self);
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        unsafe { OpenClipboard(Some(owner))? };
        Ok(Self)
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

struct Block(HGLOBAL);

impl Block {
    fn new(bytes: &[u8]) -> Result<Self> {
        unsafe {
            let block = Self(GlobalAlloc(GMEM_MOVEABLE, bytes.len())?);
            let ptr = GlobalLock(block.0).cast::<u8>();
            if ptr.is_null() {
                return Err(Error::from_thread());
            }
            ptr.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            let _ = GlobalUnlock(block.0);
            Ok(block)
        }
    }

    fn set(self, format: u32) -> Result<()> {
        unsafe { SetClipboardData(format, Some(HANDLE(self.0.0)))? };
        // 成功するとWindowsがメモリーを所有する.
        std::mem::forget(self);
        Ok(())
    }

    fn set_file_data(self, data: &IDataObject) -> Result<()> {
        let format = file_drop_format();
        let medium = STGMEDIUM {
            tymed: format.tymed,
            u: STGMEDIUM_0 { hGlobal: self.0 },
            ..Default::default()
        };
        unsafe { data.SetData(&format, &medium, true)? };
        // 成功するとデータオブジェクトがメモリーを所有する.
        std::mem::forget(self);
        Ok(())
    }
}

pub(super) fn file_drop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        let _ = unsafe { GlobalFree(Some(self.0)) };
    }
}

fn format_id(name: PCWSTR) -> Result<u32> {
    let format = unsafe { RegisterClipboardFormatW(name) };
    if format == 0 {
        return Err(Error::from_thread());
    }
    Ok(format)
}

fn file_drop_block(paths: &[PathBuf]) -> Result<Block> {
    let header = DROPFILES {
        pFiles: std::mem::size_of::<DROPFILES>() as u32,
        pt: POINT::default(),
        fNC: false.into(),
        fWide: true.into(),
    };
    let mut bytes = unsafe {
        std::slice::from_raw_parts(std::ptr::from_ref(&header).cast(), std::mem::size_of_val(&header))
    }.to_vec();
    for path in paths {
        bytes.extend(wide_os(path.as_os_str()).into_iter().flat_map(u16::to_le_bytes));
    }
    bytes.extend_from_slice(&[0, 0]);
    Block::new(&bytes)
}

pub(super) fn set_drop_paths(data: &IDataObject, paths: &[PathBuf]) -> Result<()> {
    file_drop_block(paths)?.set_file_data(data)
}

fn set_files(owner: HWND, paths: &[PathBuf], operation: Operation, com: bool) -> Result<()> {
    let effect = match operation {
        Operation::Copy => DROPEFFECT_COPY | DROPEFFECT_LINK,
        Operation::Move => DROPEFFECT_MOVE,
    };
    let drop = file_drop_block(paths)?;
    let preferred_format = format_id(w!("Preferred DropEffect"))?;
    let preferred = Block::new(&effect.to_le_bytes())?;

    // シェルへの問い合わせが終わってから開き, 他のアプリを待たせない.
    let cida = if com { shell_id_list(paths) } else { None };
    let _clipboard = Clipboard::open(owner)?;
    unsafe { EmptyClipboard()? };
    if let Err(error) = preferred.set(preferred_format).and_then(|()| drop.set(CF_HDROP.0.into())) {
        let _ = unsafe { EmptyClipboard() };
        return Err(error);
    }
    if let Some(cida) = cida {
        // シェルで名前を引けなくても, CF_HDROPで貼り付けられる.
        let _ = format_id(w!("Shell IDList Array")).and_then(|format| Block::new(&cida)?.set(format));
    }
    Ok(())
}

fn set_text(owner: HWND, text: &OsStr) -> Result<()> {
    let bytes: Vec<_> = wide_os(text).into_iter().flat_map(u16::to_le_bytes).collect();
    let text = Block::new(&bytes)?;
    let _clipboard = Clipboard::open(owner)?;
    unsafe { EmptyClipboard()? };
    text.set(CF_UNICODETEXT.0.into())
}

fn get_files(owner: HWND) -> Result<Option<Files>> {
    let _clipboard = Clipboard::open(owner)?;
    if unsafe { IsClipboardFormatAvailable(CF_HDROP.0.into()) }.is_err() {
        return Ok(None);
    }
    unsafe {
        let hdrop = HDROP(GetClipboardData(CF_HDROP.0.into())?.0);
        let paths = hdrop_paths(hdrop);
        if paths.is_empty() {
            return Ok(None);
        }
        let operation = if preferred_effect().unwrap_or(0) & DROPEFFECT_MOVE != 0 {
            Operation::Move
        } else {
            Operation::Copy
        };
        Ok(Some(Files { paths, operation, sequence: GetClipboardSequenceNumber() }))
    }
}

pub(super) unsafe fn hdrop_paths(hdrop: HDROP) -> Vec<PathBuf> {
    let count = DragQueryFileW(hdrop, u32::MAX, None);
    (0..count).filter_map(|index| {
        let len = DragQueryFileW(hdrop, index, None) as usize;
        let mut text = vec![0; len + 1];
        let read = DragQueryFileW(hdrop, index, Some(&mut text)) as usize;
        (read != 0).then(|| PathBuf::from(OsString::from_wide(&text[..read])))
    }).collect()
}

unsafe fn preferred_effect() -> Option<u32> {
    let format = format_id(w!("Preferred DropEffect")).ok()?;
    let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
    if GlobalSize(memory) < std::mem::size_of::<u32>() {
        return None;
    }
    let ptr = GlobalLock(memory).cast::<u32>();
    if ptr.is_null() {
        return None;
    }
    let effect = ptr.read_unaligned();
    let _ = GlobalUnlock(memory);
    Some(effect)
}

fn clear_cut(owner: HWND, sequence: u32) -> Result<()> {
    let _clipboard = Clipboard::open(owner)?;
    // 移動中に他のコピーが行われた場合は, 新しい内容を消さない.
    unsafe {
        if sequence == GetClipboardSequenceNumber() {
            EmptyClipboard()?;
        }
    }
    Ok(())
}

pub(super) struct ItemId(pub(super) *mut ITEMIDLIST);

impl ItemId {
    pub(super) fn parse(path: &OsStr) -> Option<Self> {
        let text = wide_os(path);
        let mut ptr = std::ptr::null_mut();
        unsafe { SHParseDisplayName(PCWSTR(text.as_ptr()), None, &mut ptr, 0, None) }.ok()?;
        (!ptr.is_null()).then_some(Self(ptr))
    }

    unsafe fn bytes(ptr: *const ITEMIDLIST) -> Vec<u8> {
        std::slice::from_raw_parts(ptr.cast(), ILGetSize(Some(ptr)) as usize).to_vec()
    }
}

impl Drop for ItemId {
    fn drop(&mut self) {
        unsafe { ILFree(Some(self.0)) };
    }
}

/// CIDA: 件数, 親と子のオフセット, 共通の親の絶対ID, 各項目の相対ID.
fn shell_id_list(paths: &[PathBuf]) -> Option<Vec<u8>> {
    let first = paths.first()?;
    let parent = first.parent()?;
    if paths.iter().any(|path| path.parent() != Some(parent)) {
        return None;
    }
    unsafe {
        let item = ItemId::parse(first.as_os_str())?;
        let parent = ILClone(item.0);
        if parent.is_null() {
            return None;
        }
        let parent = ItemId(parent);
        if !ILRemoveLastID(Some(parent.0)).as_bool() {
            return None;
        }
        let mut parts = vec![ItemId::bytes(parent.0), ItemId::bytes(ILFindLastID(item.0))];
        for path in &paths[1..] {
            let item = ItemId::parse(path.as_os_str())?;
            parts.push(ItemId::bytes(ILFindLastID(item.0)));
        }
        let count = u32::try_from(paths.len()).ok()?;
        let mut offset = count.checked_add(2)?.checked_mul(4)?;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&count.to_le_bytes());
        for part in &parts {
            bytes.extend_from_slice(&offset.to_le_bytes());
            offset = offset.checked_add(part.len().try_into().ok()?)?;
        }
        for part in parts {
            bytes.extend(part);
        }
        Some(bytes)
    }
}
