//! 入力欄(パスの欄, 絞り込みの欄, 名前の変更の欄)で, 日本語入力の変換中の文字を欄の中に描く(hikidashi K123. 棚のF106).
//! 標準のテキストボックスは変換中の文字を日本語入力の小窓(白い地)に描くので, その小窓を出さず,
//! 変換中の文字をカーソルの位置に欄と同じ色で描き, 下線を引く. 後ろの文字は右へずらして描く.
//! hikidashiの`crates/app/src/win/ime_inline.rs`より. 棚は欄が3つあるので, 変換中の欄を覚えてその欄だけに描く.
//! 欄の地はhikidashiの`bg`ではなく, 棚の入力欄の色(`field`)にする.

use super::diag;
use super::paint;
use super::theme::pal;
use super::util::rgb;
use std::cell::RefCell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::UI::Shell::DefSubclassProc;
use windows::Win32::UI::WindowsAndMessaging::{
    WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_SETCONTEXT, WM_IME_STARTCOMPOSITION, WM_PAINT,
};
use windows::Win32::Graphics::Gdi::{
    CreatePen, DeleteObject, GetDC, GetTextExtentPoint32W, GetTextMetricsW, IntersectClipRect, InvalidateRect, LineTo, MoveToEx, ReleaseDC,
    SelectObject, SetBkColor, SetBkMode, SetTextColor, TextOutW, HFONT, OPAQUE, PS_SOLID, TEXTMETRICW,
};
use windows::Win32::UI::Controls::{EM_GETRECT, EM_GETSEL, EM_POSFROMCHAR, EM_REPLACESEL};
use windows::Win32::UI::Input::Ime::{
    ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, ImmSetCandidateWindow, CANDIDATEFORM, CFS_EXCLUDE, GCS_COMPSTR,
    GCS_CURSORPOS, GCS_RESULTSTR, HIMC, IME_COMPOSITION_STRING, ISC_SHOWUICOMPOSITIONWINDOW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextLengthW, GetWindowTextW, HideCaret, SendMessageW, SetCaretPos, ShowCaret, WM_GETFONT};

/// 変換中の欄, 変換中の文字(UTF-16)と, その中のカーソルの位置.
struct Composition {
    edit: HWND,
    text: Vec<u16>,
    cursor: usize,
}

thread_local! {
    static COMP: RefCell<Option<Composition>> = const { RefCell::new(None) };
}

/// `WM_IME_SETCONTEXT`: 変換中の文字の小窓を出さない(候補の一覧は出す).
pub fn set_context(lparam: LPARAM) -> LPARAM {
    LPARAM(lparam.0 & !(ISC_SHOWUICOMPOSITIONWINDOW as isize))
}

/// 入力欄のサブクラスから呼ぶ. 日本語入力の知らせなら処理して戻り値を返す. `None`なら既定の処理に渡す.
pub unsafe fn subclass_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_PAINT => {
            let result = DefSubclassProc(hwnd, msg, wp, lp);
            if active(hwnd) {
                paint(hwnd);
            }
            Some(result)
        }
        WM_IME_SETCONTEXT => Some(DefSubclassProc(hwnd, msg, wp, set_context(lp))),
        // 変換中の文字は棚が描く. 日本語入力の小窓を出さないよう, 変換の知らせは既定の処理に渡さず,
        // 確定した文字は自分で入れる(hikidashiのK123. ISC_SHOWUICOMPOSITIONWINDOWを外すだけでは小窓が出た).
        WM_IME_STARTCOMPOSITION => {
            log_once("ime: start composition (drawn by Tana)");
            Some(LRESULT(0))
        }
        WM_IME_COMPOSITION => {
            composition(hwnd, lp.0 as u32);
            Some(LRESULT(0))
        }
        WM_IME_ENDCOMPOSITION => {
            clear(hwnd);
            Some(LRESULT(0))
        }
        _ => None,
    }
}

/// `edit`で変換中の文字があるか.
pub fn active(edit: HWND) -> bool {
    COMP.with(|comp| comp.borrow().as_ref().is_some_and(|comp| comp.edit == edit && !comp.text.is_empty()))
}

fn read_string(ctx: HIMC, kind: IME_COMPOSITION_STRING) -> Vec<u16> {
    unsafe {
        let bytes = ImmGetCompositionStringW(ctx, kind, None, 0);
        let mut buf = vec![0u16; (bytes.max(0) as usize) / 2];
        if !buf.is_empty() {
            ImmGetCompositionStringW(ctx, kind, Some(buf.as_mut_ptr().cast()), (buf.len() * 2) as u32);
        }
        buf
    }
}

/// 同じ文のログは1回だけ(知らせは打つたびに来るので).
pub fn log_once(line: &str) {
    thread_local! {
        static SEEN: RefCell<std::collections::HashSet<String>> = RefCell::new(std::collections::HashSet::new());
    }
    if SEEN.with(|seen| seen.borrow_mut().insert(line.to_owned())) {
        diag::log(line);
    }
}

/// `WM_IME_COMPOSITION`: 確定した文字があれば欄に入れ, 変換中の文字を読み直して描き直す.
/// 既定の処理には渡さない(渡すと日本語入力が小窓を出す).
pub fn composition(hwnd: HWND, flags: u32) {
    let (result, text, cursor) = unsafe {
        let ctx = ImmGetContext(hwnd);
        if ctx.is_invalid() {
            return;
        }
        let result = if flags & GCS_RESULTSTR.0 != 0 { read_string(ctx, GCS_RESULTSTR) } else { Vec::new() };
        let text = if flags & GCS_COMPSTR.0 != 0 { read_string(ctx, GCS_COMPSTR) } else { Vec::new() };
        let pos = if flags & GCS_CURSORPOS.0 != 0 { ImmGetCompositionStringW(ctx, GCS_CURSORPOS, None, 0) } else { text.len() as i32 };
        let _ = ImmReleaseContext(hwnd, ctx);
        let cursor = if pos >= 0 && (pos as usize) <= text.len() { pos as usize } else { text.len() };
        (result, text, cursor)
    };
    log_once(&format!("ime: composition flags {:#x}", flags & 0xFFFF));
    COMP.with(|comp| *comp.borrow_mut() = Some(Composition { edit: hwnd, text, cursor }));
    if !result.is_empty() {
        let mut text = result;
        text.push(0);
        unsafe {
            // 選んでいる文字を置き換える(元に戻せる)
            SendMessageW(hwnd, EM_REPLACESEL, Some(WPARAM(1)), Some(LPARAM(text.as_ptr() as isize)));
        }
    }
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
}

/// `WM_IME_ENDCOMPOSITION`: 変換が終わった.
pub fn clear(hwnd: HWND) {
    let was = active(hwnd);
    COMP.with(|comp| {
        let mut comp = comp.borrow_mut();
        if comp.as_ref().is_some_and(|comp| comp.edit == hwnd) {
            *comp = None;
        }
    });
    if was {
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, true);
        }
    }
}

fn text_of(hwnd: HWND) -> Vec<u16> {
    unsafe {
        let n = GetWindowTextLengthW(hwnd).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        let got = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
        buf.truncate(got);
        buf
    }
}

fn selection(hwnd: HWND) -> (usize, usize) {
    let (mut s, mut e) = (0u32, 0u32);
    unsafe {
        SendMessageW(hwnd, EM_GETSEL, Some(WPARAM(&mut s as *mut _ as usize)), Some(LPARAM(&mut e as *mut _ as isize)));
    }
    (s as usize, e as usize)
}

/// 欄が描いたあと: カーソルの位置から右を, 変換中の文字(下線付き)と, その後ろの文字で描き直す.
pub fn paint(hwnd: HWND) {
    let Some((comp, cursor)) = COMP.with(|comp| {
        comp.borrow().as_ref().filter(|comp| comp.edit == hwnd && !comp.text.is_empty()).map(|comp| (comp.text.clone(), comp.cursor))
    }) else {
        return;
    };
    let text = text_of(hwnd);
    let (start, end) = selection(hwnd);
    let (start, end) = (start.min(text.len()), end.min(text.len()).max(start.min(text.len())));
    unsafe {
        let hdc = GetDC(Some(hwnd));
        let font = HFONT(SendMessageW(hwnd, WM_GETFONT, None, None).0 as *mut _);
        let old = SelectObject(hdc, font.into());
        let mut tm = TEXTMETRICW::default();
        let _ = GetTextMetricsW(hdc, &mut tm);
        let extent = |s: &[u16]| -> i32 {
            if s.is_empty() {
                return 0;
            }
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(hdc, s, &mut size);
            size.cx
        };
        let mut rc = RECT::default();
        SendMessageW(hwnd, EM_GETRECT, None, Some(LPARAM(&mut rc as *mut _ as isize)));
        // 変換中の文字を差し込む位置(選んでいる文字があれば, その頭. 選んだ文字は変換で置き換わる)
        let (x0, y) = if start < text.len() {
            let p = SendMessageW(hwnd, EM_POSFROMCHAR, Some(WPARAM(start)), None).0 as u32;
            ((p & 0xFFFF) as u16 as i16 as i32, (p >> 16) as u16 as i16 as i32)
        } else if !text.is_empty() {
            let p = SendMessageW(hwnd, EM_POSFROMCHAR, Some(WPARAM(text.len() - 1)), None).0 as u32;
            ((p & 0xFFFF) as u16 as i16 as i32 + extent(&text[text.len() - 1..]), (p >> 16) as u16 as i16 as i32)
        } else {
            (rc.left, rc.top)
        };
        let _ = HideCaret(Some(hwnd));
        let _ = IntersectClipRect(hdc, rc.left, rc.top, rc.right, rc.bottom);
        let colors = pal();
        paint::fill(hdc, &RECT { left: x0, top: rc.top, right: rc.right, bottom: rc.bottom }, colors.field);
        SetBkMode(hdc, OPAQUE);
        SetBkColor(hdc, rgb(colors.field));
        SetTextColor(hdc, rgb(colors.text));
        let mut line: Vec<u16> = comp.clone();
        line.extend_from_slice(&text[end..]);
        let _ = TextOutW(hdc, x0, y, &line);
        // 変換中の文字の下線(字の色で1px)
        let w = extent(&comp);
        let uy = y + tm.tmAscent + 2;
        let pen = CreatePen(PS_SOLID, 1, rgb(colors.text));
        let old_pen = SelectObject(hdc, pen.into());
        let _ = MoveToEx(hdc, x0, uy, None);
        let _ = LineTo(hdc, x0 + w, uy);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(pen.into());
        // カーソルの位置は, 字の幅を測れる間(DCを返す前)に決める
        let cx = x0 + extent(&comp[..cursor.min(comp.len())]);
        SelectObject(hdc, old);
        ReleaseDC(Some(hwnd), hdc);
        // カーソルを変換中の文字の中の位置へ動かし, 候補の一覧をその下に出す
        let moved = SetCaretPos(cx, y).is_ok();
        log_once(&format!("ime: drawn at x {x0}, caret {cursor}/{} at x {cx} (moved {moved})", comp.len()));
        let _ = ShowCaret(Some(hwnd));
        let ctx = ImmGetContext(hwnd);
        if !ctx.is_invalid() {
            let bottom = y + tm.tmHeight;
            let form = CANDIDATEFORM {
                dwIndex: 0,
                dwStyle: CFS_EXCLUDE,
                ptCurrentPos: POINT { x: cx, y: bottom },
                rcArea: RECT { left: cx, top: y, right: cx + 1, bottom },
            };
            let _ = ImmSetCandidateWindow(ctx, &form);
            let _ = ImmReleaseContext(hwnd, ctx);
        }
    }
}
