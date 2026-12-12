//! 一覧でSpaceを押すと開く, 棚の窓に重ねるプレビュー.

mod draw;
mod loader;

use super::{diag, icons, open_file, pocket, window_of, Window};
use loader::{Loader, Request};
use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{mpsc, Arc};
use std::sync::atomic::Ordering;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tana_core::listing::{Attributes, SelectionAction};
use tana_core::placement::scale;
use tana_core::preview::{OfficeApp, Sheet};
use windows::core::{w, Error, PCWSTR, Result};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("TanaPreview");
const WM_READY: u32 = WM_APP + 32;
const LOADING_TIMER: usize = 1;
const LOADING_DELAY: Duration = Duration::from_millis(200);
const CORNER: i32 = 10;

thread_local! {
    static NEXT_REQUEST: Cell<usize> = const { Cell::new(0) };
    static LOG: RefCell<Option<mpsc::Sender<String>>> = const { RefCell::new(None) };
}
pub(super) static LATEST_PREVIEW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[derive(Clone)]
struct Item {
    path: PathBuf,
    listing: Option<(Attributes, u64)>,
}

impl Item {
    fn name(&self) -> &OsStr {
        self.path.file_name().unwrap_or(self.path.as_os_str())
    }
}

struct Bitmap {
    // GDIのビットマップを作ったスレッドから受け取り, UIが描いた後に解放する.
    handle: usize,
    width: i32,
    height: i32,
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe { let _ = DeleteObject(HBITMAP(self.handle as *mut _).into()); }
    }
}

struct Part {
    index: usize,
    count: usize,
}

enum Content {
    Image(Bitmap),
    Pdf { part: Part, image: std::result::Result<Bitmap, String> },
    Excel { names: Arc<[String]>, index: usize, sheet: std::result::Result<Sheet, String> },
    PowerPoint(Option<Bitmap>),
    Label(OfficeApp),
    Online { in_box: bool, size: String },
    Unsupported,
    Error(String),
}

impl Content {
    fn kind(&self) -> &'static str {
        match self {
            Self::Image(_) => "image",
            Self::Pdf { image: Ok(_), .. } => "pdf",
            Self::Excel { sheet: Ok(_), .. } => "xlsx",
            Self::PowerPoint(_) => "pptx",
            Self::Label(_) => "label",
            Self::Online { .. } => "online",
            Self::Unsupported => "none",
            Self::Error(_) | Self::Pdf { .. } | Self::Excel { .. } => "error",
        }
    }

    fn section_count(&self) -> usize {
        match self {
            Self::Pdf { part, .. } => part.count,
            Self::Excel { names, .. } => names.len(),
            _ => 0,
        }
    }

    fn section_log(&self) -> Option<String> {
        match self {
            Self::Pdf { part, image: Ok(_) } =>
                Some(format!("preview: page {}/{}", part.index + 1, part.count)),
            Self::Excel { names, index, sheet: Ok(_) } =>
                Some(format!("preview: sheet {}/{} {}", index + 1, names.len(), names[*index])),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct Source {
    hwnd: HWND,
    pane_id: usize,
    visit: usize,
    pocket: bool,
}

impl Source {
    unsafe fn pane(self) -> Option<Rc<Window>> {
        window_of(self.hwnd).filter(|pane| {
            pane.pane_id == self.pane_id && pane.pocket.get() == self.pocket
                && (self.pocket || pane.visit.get() == self.visit && pane.has_visible_folder())
        })
    }

    unsafe fn next(self, path: &std::path::Path, down: bool) -> Option<Item> {
        let pane = self.pane()?;
        let (index, item) = if self.pocket {
            pocket::with_items(|items| {
                let current = items.iter().position(|item| item.path == path.as_os_str())?;
                let index = adjacent(current, items.len(), down, |&i| !items[i].folder)?;
                Some((index, Item { path: PathBuf::from(&items[index].path), listing: None }))
            })?
        } else {
            let view = pane.view.borrow();
            let current = view.rows.iter().position(|row| Some(row.entry().name.as_os_str()) == path.file_name())?;
            let index = adjacent(current, view.rows.len(), down, |&i| !view.rows[i].entry().attributes.directory)?;
            let entry = view.rows[index].entry();
            (index, Item { path: view.selected_path(entry), listing: Some((entry.attributes, entry.size)) })
        };
        if self.pocket {
            pane.select_pocket_row(self.hwnd, SelectionAction::Select(index));
        } else {
            pane.select_row(self.hwnd, SelectionAction::Select(index));
        }
        Some(item)
    }
}

fn adjacent(current: usize, count: usize, down: bool, file: impl FnMut(&usize) -> bool) -> Option<usize> {
    if down {
        (current + 1..count).find(file)
    } else {
        (0..current).rev().find(file)
    }
}

struct State {
    owner: HWND,
    source: Source,
    item: Item,
    loader: Option<Loader>,
    request: Request,
    started: Option<Instant>,
    loading: bool,
    content: Option<Content>,
    last_kind: Option<&'static str>,
    region_size: Option<(i32, i32, u32)>,
    opened: bool,
}

impl State {
    fn request(&mut self, index: usize) -> Request {
        let generation = NEXT_REQUEST.get().wrapping_add(1);
        NEXT_REQUEST.set(generation);
        self.request = Request { generation, index };
        LATEST_PREVIEW.store(generation, Ordering::Release);
        if let Some(loader) = &self.loader {
            loader.latest.store(generation, Ordering::Release);
        }
        self.started = Some(Instant::now());
        self.loading = false;
        self.request
    }
}

pub(super) unsafe fn register(instance: HINSTANCE) -> Result<Logging> {
    if RegisterClassW(&WNDCLASSW {
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpfnWndProc: Some(window_proc),
        lpszClassName: CLASS,
        style: CS_DROPSHADOW | CS_HREDRAW | CS_VREDRAW,
        ..Default::default()
    }) == 0 {
        return Err(Error::from_thread());
    }
    let (send, receive) = mpsc::channel::<String>();
    let thread = thread::Builder::new().name("tana-preview-log".into()).spawn(move || {
        for line in receive {
            diag::log(&line);
        }
    }).map_err(Error::from)?;
    LOG.replace(Some(send));
    Ok(Logging(Some(thread)))
}

pub(super) struct Logging(Option<JoinHandle<()>>);

impl Drop for Logging {
    fn drop(&mut self) {
        // メッセージループが終わり, 最後の窓を閉じてから残りのログを書き出す.
        LOG.take();
        if let Some(thread) = self.0.take() {
            let _ = thread.join();
        }
    }
}

fn log(line: impl Into<String>) {
    LOG.with_borrow(|log| {
        if let Some(send) = log {
            let _ = send.send(line.into());
        }
    });
}

pub(super) unsafe fn list_key(hwnd: HWND, pane: &Window, msg: &MSG) -> bool {
    let pressed = VIRTUAL_KEY(msg.wParam.0 as u16);
    if msg.message != WM_KEYDOWN || msg.hwnd != hwnd || GetFocus() != hwnd
        || !matches!(pressed, VK_SPACE | VK_ESCAPE | VK_RETURN | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT)
        || [VK_MENU, VK_CONTROL, VK_SHIFT].iter().any(|key| GetKeyState(key.0 as i32) < 0)
    {
        return false;
    }
    let repeated = msg.lParam.0 & (1 << 30) != 0;
    let owner = pane.root(hwnd);
    let Some(root) = window_of(owner) else { return false };
    let preview = root.preview.get();
    // 棚の窓を動かすなどしてプレビューから一覧にフォーカスが戻っても, プレビューを操作する.
    if let Some(state) = state_of(preview) {
        return key(preview, &state, pressed, repeated);
    }
    if pressed != VK_SPACE || !(pane.pocket.get() || pane.has_visible_folder()) {
        return false;
    }
    if !repeated {
        show(hwnd, pane, owner, &root);
    }
    true
}

unsafe fn show(hwnd: HWND, pane: &Window, owner: HWND, root: &Window) {
    let is_pocket = pane.pocket.get();
    let item = if is_pocket {
        pocket::with_items(|items| {
            let selection = pane.pocket_view.borrow();
            let first = selection.selection.first_selected()?;
            let item = items.iter().find(|item| item.path == first && !item.folder)?;
            Some(Item { path: PathBuf::from(&item.path), listing: None })
        })
    } else {
        let view = pane.view.borrow();
        view.selection.first_selected().and_then(|first| {
            let entry = view.rows.iter().map(|row| row.entry())
                .find(|entry| entry.name == first && !entry.attributes.directory)?;
            Some(Item { path: view.selected_path(entry), listing: Some((entry.attributes, entry.size)) })
        })
    };
    let Some(item) = item else { return };
    if let Err(error) = create(owner, root, Source {
        hwnd, pane_id: pane.pane_id, visit: pane.visit.get(), pocket: is_pocket,
    }, item) {
        log(format!("error: preview: {error}"));
    }
}

unsafe fn bounds(owner: HWND) -> Result<RECT> {
    let mut rect = RECT::default();
    GetClientRect(owner, &mut rect)?;
    let (width, height) = (rect.right, rect.bottom);
    let dpi = GetDpiForWindow(owner);
    let w = (width - 2 * (width * 7 / 100)).max(scale(480, dpi));
    let h = (height - 2 * (height / 10)).max(scale(320, dpi));
    let mut origin = POINT { x: (width - w) / 2, y: (height - h) / 2 };
    ClientToScreen(owner, &mut origin).ok()?;
    Ok(RECT { left: origin.x, top: origin.y, right: origin.x + w, bottom: origin.y + h })
}

unsafe fn create(owner: HWND, root: &Window, source: Source, item: Item) -> Result<()> {
    let rect = bounds(owner)?;
    let state = Rc::new(RefCell::new(State {
        owner, source, item, loader: None, request: Request { generation: 0, index: 0 },
        started: None, loading: false, content: None, last_kind: None, region_size: None, opened: false,
    }));
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW, CLASS, w!("Preview"), WS_POPUP,
        rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top, Some(owner), None,
        Some(HINSTANCE(GetModuleHandleW(None)?.0)), Some(std::ptr::from_ref(&state).cast()),
    )?;
    root.preview.set(hwnd);
    state.borrow_mut().opened = true;
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetFocus(Some(hwnd));
    let mut actual = rect;
    let _ = GetWindowRect(hwnd, &mut actual);
    log(format!("preview: rect={},{},{},{}", actual.left, actual.top, actual.right, actual.bottom));
    start(hwnd, &state);
    Ok(())
}

pub(super) unsafe fn reposition(hwnd: HWND, owner: HWND) {
    if !hwnd.is_invalid() && !IsIconic(owner).as_bool() {
        if let Ok(rect) = bounds(owner) {
            let mut current = RECT::default();
            if GetWindowRect(hwnd, &mut current).is_ok() && current == rect {
                return;
            }
            let _ = SetWindowPos(hwnd, None, rect.left, rect.top, rect.right - rect.left,
                rect.bottom - rect.top, SWP_NOACTIVATE | SWP_NOZORDER);
        }
    }
}

pub(super) unsafe fn redraw_icons(hwnd: HWND, loaded: &[icons::Kind]) {
    if let Some(state) = state_of(hwnd) {
        if loaded.contains(&icons::Kind::file(state.borrow().item.name())) {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

unsafe fn start(hwnd: HWND, state: &RefCell<State>) {
    let mut state = state.borrow_mut();
    state.content = None;
    state.loader = None;
    state.last_kind = None;
    let request = state.request(0);
    match Loader::start(hwnd, state.item.clone(), request) {
        Ok(loader) => {
            state.loader = Some(loader);
            SetTimer(Some(hwnd), LOADING_TIMER, LOADING_DELAY.as_millis() as u32, None);
        }
        Err(error) => {
            drop(state);
            present(hwnd, Content::Error(error.to_string()));
        }
    }
    let _ = InvalidateRect(Some(hwnd), None, false);
}

unsafe fn present(hwnd: HWND, content: Content) {
    let Some(state) = state_of(hwnd) else { return };
    let (show, section) = {
        let mut state = state.borrow_mut();
        let kind = content.kind();
        let show = (state.last_kind.replace(kind) != Some(kind))
            .then(|| format!("preview: show {kind} {}", state.item.path.display()));
        let section = content.section_log();
        state.content = Some(content);
        state.started = None;
        state.loading = false;
        (show, section)
    };
    let _ = KillTimer(Some(hwnd), LOADING_TIMER);
    let _ = InvalidateRect(Some(hwnd), None, false);
    let _ = UpdateWindow(hwnd);
    for line in [show, section].into_iter().flatten() {
        log(line);
    }
}

unsafe fn state_of(hwnd: HWND) -> Option<Rc<RefCell<State>>> {
    if hwnd.is_invalid() {
        return None;
    }
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<State>;
    if state.is_null() {
        return None;
    }
    Rc::increment_strong_count(state);
    Some(Rc::from_raw(state))
}

unsafe fn close(hwnd: HWND, state: &RefCell<State>) {
    LATEST_PREVIEW.fetch_add(1, Ordering::AcqRel);
    let (owner, source) = {
        let state = state.borrow();
        (state.owner, state.source)
    };
    let _ = DestroyWindow(hwnd);
    let focus = if source.pane().is_some() { source.hwnd } else { owner };
    let _ = SetFocus(Some(focus));
}

unsafe fn key(hwnd: HWND, state: &RefCell<State>, key: VIRTUAL_KEY, repeated: bool) -> bool {
    match key {
        VK_ESCAPE | VK_SPACE | VK_RETURN if repeated => {}
        VK_ESCAPE | VK_SPACE => close(hwnd, state),
        VK_RETURN => {
            let path = state.borrow().item.path.clone();
            close(hwnd, state);
            open_file::open(path);
        }
        VK_UP | VK_DOWN => {
            let (source, path) = {
                let state = state.borrow();
                (state.source, state.item.path.clone())
            };
            if let Some(item) = source.next(&path, key == VK_DOWN) {
                state.borrow_mut().item = item;
                start(hwnd, state);
            }
        }
        VK_LEFT | VK_RIGHT => {
            let mut state = state.borrow_mut();
            let count = state.content.as_ref().map_or(0, Content::section_count);
            let index = state.request.index;
            let next = if key == VK_LEFT { index.checked_sub(1) } else { Some(index + 1) };
            if let Some(index) = next.filter(|&index| index < count) {
                let request = state.request(index);
                if state.loader.as_ref().is_some_and(|loader| loader.requests.send(request).is_ok()) {
                    SetTimer(Some(hwnd), LOADING_TIMER, LOADING_DELAY.as_millis() as u32, None);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                } else {
                    drop(state);
                    present(hwnd, Content::Error("The preview reader has stopped.".into()));
                }
            }
        }
        _ => return false,
    }
    true
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        window_proc_inner(hwnd, msg, wp, lp)
    })).unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wp, lp))
}

unsafe fn window_proc_inner(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = &*(lp.0 as *const CREATESTRUCTW);
        let state = &*create.lpCreateParams.cast::<Rc<RefCell<State>>>();
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(state.clone()) as isize);
    }
    let Some(state) = state_of(hwnd) else { return DefWindowProcW(hwnd, msg, wp, lp) };
    match msg {
        WM_NCDESTROY => {
            let raw = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *const RefCell<State>;
            drop(Rc::from_raw(raw));
            if let Some(owner) = window_of(state.borrow().owner) {
                if owner.preview.get() == hwnd {
                    owner.preview.set(HWND::default());
                }
            }
            if state.borrow().opened {
                log("preview: close");
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CLOSE => {
            close(hwnd, &state);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            draw::paint(hwnd, &state.borrow());
            LRESULT(0)
        }
        WM_SIZE | WM_DPICHANGED => {
            let mut rect = RECT::default();
            if GetClientRect(hwnd, &mut rect).is_ok() {
                let dpi = GetDpiForWindow(hwnd);
                let size = (rect.right, rect.bottom, dpi);
                // SetWindowRgnが窓の位置のメッセージを送る前に, 処理した大きさを記録する.
                if state.borrow_mut().region_size.replace(size) == Some(size) {
                    return LRESULT(0);
                }
                let diameter = scale(2 * CORNER, dpi);
                let region = CreateRoundRectRgn(0, 0, rect.right, rect.bottom, diameter, diameter);
                if !region.is_invalid() && SetWindowRgn(hwnd, Some(region), true) == 0 {
                    let _ = DeleteObject(region.into());
                }
            }
            LRESULT(0)
        }
        super::theme::WM_APPLY_THEME => {
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = lp.0 as i16 as i32;
            let y = (lp.0 >> 16) as i16 as i32;
            let rect = draw::close_button(hwnd);
            if x >= rect.left && y >= rect.top && x < rect.right && y < rect.bottom {
                close(hwnd, &state);
            }
            LRESULT(0)
        }
        WM_KEYDOWN if key(hwnd, &state, VIRTUAL_KEY(wp.0 as u16), lp.0 & (1 << 30) != 0) => LRESULT(0),
        WM_TIMER if wp.0 == LOADING_TIMER => {
            let mut state = state.borrow_mut();
            if state.started.is_some_and(|started| started.elapsed() >= LOADING_DELAY) {
                let _ = KillTimer(Some(hwnd), LOADING_TIMER);
                state.loading = true;
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_READY => {
            let content = {
                let state = state.borrow();
                state.loader.as_ref().and_then(|loader| loader.replies.try_iter()
                    .find_map(|(request, content)| (request.generation == state.request.generation).then_some(content)))
            };
            if let Some(content) = content {
                present(hwnd, content);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
