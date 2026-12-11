//! OLEで受け取るファイルと, 一覧のドロップ先を結び付ける.

use super::{clipboard, diag, drag_out, fileops::Job, Window};
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, OnceLock};
use tana_core::fileops::{drop_destination, drop_operation, Operation};
use windows::core::{AgileReference, Interface, IUnknown, IUnknown_Vtbl, Result, GUID, HRESULT};
use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, HWND, POINT, POINTL, S_OK};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::HDROP;

pub(super) struct Ole;

impl Ole {
    pub fn initialize() -> Result<Self> {
        unsafe { OleInitialize(None)? };
        Ok(Self)
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        unsafe { OleUninitialize() };
    }
}

struct Incoming {
    paths: Arc<OnceLock<Vec<PathBuf>>>,
    local: Option<Arc<[PathBuf]>>,
}

impl Incoming {
    fn read(data: &IDataObject) -> Result<Self> {
        let data = AgileReference::new(data)?;
        let paths = Arc::new(OnceLock::new());
        let output = paths.clone();
        std::thread::Builder::new().name("tana-drop-data".into()).spawn(move || {
            let _ = output.set(read_paths(data).unwrap_or_default());
        }).map_err(windows::core::Error::from)?;
        Ok(Self { paths, local: drag_out::active_paths() })
    }

    fn preview(&self) -> &[PathBuf] {
        self.paths.get().map(Vec::as_slice).or(self.local.as_deref()).unwrap_or_default()
    }
}

fn read_paths(data: AgileReference<IDataObject>) -> Result<Vec<PathBuf>> {
    let _ole = Ole::initialize()?;
    let data = data.resolve()?;
    let format = clipboard::file_drop_format();
    unsafe {
        let mut medium = data.GetData(&format)?;
        let paths = if medium.tymed == TYMED_HGLOBAL.0 as u32 && !medium.u.hGlobal.is_invalid() {
            clipboard::hdrop_paths(HDROP(medium.u.hGlobal.0)).into_iter()
                .filter(|path| path.is_absolute()).collect()
        } else {
            Vec::new()
        };
        ReleaseStgMedium(&mut medium);
        Ok(paths)
    }
}

#[derive(Clone, Copy)]
struct Effects {
    allowed: DROPEFFECT,
    keys: MODIFIERKEYS_FLAGS,
}

impl Effects {
    fn operation(self, paths: &[PathBuf], destination: &Path) -> Option<Operation> {
        let ctrl = self.keys.contains(MK_CONTROL);
        let shift = self.keys.contains(MK_SHIFT);
        let operation = drop_operation(paths, destination.as_os_str(), ctrl, shift)?;
        if self.allowed.contains(effect(operation)) {
            return Some(operation);
        }
        // コピー専用の受け渡し元では, 同じドライブでもコピーできる.
        let other = if operation == Operation::Move { Operation::Copy } else { Operation::Move };
        (!ctrl && !shift && self.allowed.contains(effect(other))).then_some(other)
    }
}

fn effect(operation: Operation) -> DROPEFFECT {
    match operation {
        Operation::Copy => DROPEFFECT_COPY,
        Operation::Move => DROPEFFECT_MOVE,
    }
}

pub(super) struct PendingDrop {
    incoming: Incoming,
    destination: PathBuf,
    effects: Effects,
}

impl PendingDrop {
    pub fn ready(&self) -> bool {
        self.incoming.paths.get().is_some()
    }

    pub fn job(self) -> Option<Job> {
        let paths = self.incoming.paths.get()?;
        let operation = self.effects.operation(paths, &self.destination)?;
        if operation == Operation::Move && self.incoming.local.as_deref() == Some(paths.as_slice()) {
            // 棚が引き取った移動は, OLEの戻り値で送り元に元の削除を求めない.
            diag::log(&format!("drag: out {} effect=move", paths.len()));
        }
        Some(Job { operation, sources: paths.clone(), destination: self.destination })
    }
}

#[repr(C)]
struct Target {
    vtable: &'static IDropTarget_Vtbl,
    hwnd: HWND,
    window: Weak<Window>,
    incoming: RefCell<Option<Incoming>>,
}

impl Target {
    unsafe fn destination(&self, window: &Window, point: &POINTL) -> Option<PathBuf> {
        let mut point = POINT { x: point.x, y: point.y };
        if !ScreenToClient(self.hwnd, &mut point).as_bool() {
            return None;
        }
        if !window.has_visible_folder() {
            return None;
        }
        let layout = window.list_layout(self.hwnd);
        let view = window.view.borrow();
        let hit = layout.hit_row(point.x, point.y, view.scroll.top());
        drop_destination(view.folder(), hit, &view.rows)
    }
}

pub(super) unsafe fn register(hwnd: HWND, window: &Rc<Window>) -> Result<()> {
    let target = Rc::new(Target {
        vtable: &VTABLE,
        hwnd,
        window: Rc::downgrade(window),
        incoming: RefCell::new(None),
    });
    // IDropTargetのCOM参照1個をRcの強参照1個に対応させる.
    let target = IDropTarget::from_raw(Rc::into_raw(target).cast_mut().cast());
    RegisterDragDrop(hwnd, &target)
}

static VTABLE: IDropTarget_Vtbl = IDropTarget_Vtbl {
    base__: IUnknown_Vtbl { QueryInterface: query_interface, AddRef: add_ref, Release: release },
    DragEnter: drag_enter,
    DragOver: drag_over,
    DragLeave: drag_leave,
    Drop: drop_files,
};

unsafe extern "system" fn query_interface(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    if out.is_null() || iid.is_null() { return E_POINTER; }
    *out = std::ptr::null_mut();
    if *iid != IUnknown::IID && *iid != IDropTarget::IID { return E_NOINTERFACE; }
    add_ref(this);
    *out = this;
    S_OK
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    let target = this.cast::<Target>();
    Rc::increment_strong_count(target);
    Rc::strong_count(&std::mem::ManuallyDrop::new(Rc::from_raw(target))) as u32
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    let target = Rc::from_raw(this.cast::<Target>());
    (Rc::strong_count(&target) - 1) as u32
}

// RegisterDragDropが窓のスレッドへ呼び出しを届ける.
unsafe extern "system" fn drag_enter(this: *mut c_void, data: *mut c_void, keys: MODIFIERKEYS_FLAGS, point: POINTL, chosen: *mut DROPEFFECT) -> HRESULT {
    let target = &*this.cast::<Target>();
    let incoming = IDataObject::from_raw_borrowed(&data).and_then(|data| Incoming::read(data).ok());
    target.incoming.replace(incoming);
    drag_over(this, keys, point, chosen)
}

unsafe extern "system" fn drag_over(this: *mut c_void, keys: MODIFIERKEYS_FLAGS, point: POINTL, chosen: *mut DROPEFFECT) -> HRESULT {
    let Some(chosen) = chosen.as_mut() else { return E_POINTER; };
    let effects = Effects { keys, allowed: *chosen };
    *chosen = DROPEFFECT_NONE;
    let target = &*this.cast::<Target>();
    if let Some(window) = target.window.upgrade() {
        if let Some(destination) = target.destination(&window, &point) {
            if let Some(incoming) = target.incoming.borrow().as_ref() {
                *chosen = effects.operation(incoming.preview(), &destination).map_or(DROPEFFECT_NONE, effect);
            }
        }
    }
    S_OK
}

unsafe extern "system" fn drag_leave(this: *mut c_void) -> HRESULT {
    (*this.cast::<Target>()).incoming.take();
    S_OK
}

unsafe extern "system" fn drop_files(this: *mut c_void, _: *mut c_void, keys: MODIFIERKEYS_FLAGS, point: POINTL, chosen: *mut DROPEFFECT) -> HRESULT {
    let Some(chosen) = chosen.as_mut() else { return E_POINTER; };
    let effects = Effects { keys, allowed: *chosen };
    *chosen = DROPEFFECT_NONE;
    let target = &*this.cast::<Target>();
    let Some(incoming) = target.incoming.take() else { return S_OK; };
    let Some(window) = target.window.upgrade() else { return S_OK; };
    let Some(destination) = target.destination(&window, &point) else { return S_OK; };
    if let Some(paths) = incoming.paths.get() {
        // 移動元の削除は転送処理が行う. 送り元には削除を依頼しない.
        if effects.operation(paths, &destination) == Some(Operation::Copy) {
            *chosen = DROPEFFECT_COPY;
        }
    }
    window.queue_drop(target.hwnd, PendingDrop { incoming, destination, effects });
    S_OK
}
