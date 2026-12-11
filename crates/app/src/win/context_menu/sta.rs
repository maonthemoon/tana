//! rustyfilesのsta.rsを基に, シェル拡張をメッセージループのあるSTAで呼ぶ.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::{mpsc, Mutex, OnceLock};
use windows::core::{w, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::WindowsAndMessaging::*;

type Job = Box<dyn FnOnce(HWND) + Send>;
const WM_RUN: u32 = WM_APP + 1;
static QUEUE: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
static OWNER: OnceLock<Option<usize>> = OnceLock::new();

thread_local! {
    static RUNNING: Cell<bool> = const { Cell::new(false) };
}

pub fn run(job: impl FnOnce(HWND) + Send + 'static) {
    let Some(owner) = *OWNER.get_or_init(start) else { return };
    QUEUE.lock().unwrap().push_back(Box::new(job));
    let _ = unsafe { PostMessageW(Some(HWND(owner as *mut _)), WM_RUN, WPARAM(0), LPARAM(0)) };
}

/// 期限付きの見本読み込みなど, 通常の右クリック処理から隔離して1回だけ実行する.
pub fn run_isolated(job: impl FnOnce(HWND) + Send + 'static) {
    let _ = std::thread::Builder::new().name("tana-shell-sample".into()).spawn(move || unsafe {
        if OleInitialize(None).is_ok() {
            if let Ok(hwnd) = create_owner() {
                job(hwnd);
                let _ = DestroyWindow(hwnd);
            }
            OleUninitialize();
        }
    });
}

fn start() -> Option<usize> {
    // 初回にこの答えを待つのは設定を読むスレッドだけ.
    let (ready, result) = mpsc::channel();
    std::thread::Builder::new().name("tana-shell".into()).spawn(move || unsafe {
        if OleInitialize(None).is_ok() {
            if let Ok(hwnd) = create_owner() {
                let _ = ready.send(hwnd.0 as usize);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = DestroyWindow(hwnd);
            }
            OleUninitialize();
        }
    }).ok()?;
    result.recv().ok()
}

unsafe fn create_owner() -> Result<HWND> {
    let instance = GetModuleHandleW(None)?.into();
    let class = w!("TanaShellOwner");
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: class,
        ..Default::default()
    });
    CreateWindowExW(WS_EX_TOOLWINDOW, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None)
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg != WM_RUN {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    // COMが途中でメッセージを処理しても, 同時に別の拡張を呼ばない.
    if !RUNNING.replace(true) {
        loop {
            let job = QUEUE.lock().unwrap().pop_front();
            let Some(job) = job else { break };
            job(hwnd);
        }
        RUNNING.set(false);
    }
    LRESULT(0)
}
