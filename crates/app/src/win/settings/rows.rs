//! Favoritesと右クリックの項目に共通の一覧.

use super::{add_control, control, rect, send, Section, Settings, ROWS};
use crate::win::{fav_dialog, favorites, icons, log_open_result, paint, theme, util, WM_MOUSELEAVE};
use tana_core::config::Config;
use tana_core::favorites::display_name;
use windows::core::{w, Error, Result};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, TrackMouseEvent, TRACKMOUSEEVENT, TME_LEAVE};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

pub(super) const STRIDE: i32 = 38;

pub(super) unsafe fn create(owner: HWND, instance: HINSTANCE) -> Result<()> {
    let list = add_control(
        owner, instance, ROWS, w!("LISTBOX"),
        LBS_OWNERDRAWFIXED as u32 | LBS_NODATA as u32 | LBS_NOINTEGRALHEIGHT as u32 | WS_VSCROLL.0,
        WINDOW_EX_STYLE(0),
    )?;
    if !SetWindowSubclass(list, Some(list_proc), ROWS, owner.0 as usize).as_bool() {
        return Err(Error::from_thread());
    }
    Ok(())
}

pub(super) unsafe fn sync(owner: HWND, state: &Settings, config: &Config) {
    let new = match state.section.get() {
        Section::Favorites => &config.favorites[..],
        Section::RightClick => &config.context_menu_windows[..],
        _ => &[],
    };
    let Some(list) = control(owner, ROWS) else { return };
    let mut rows = state.rows.borrow_mut();
    if *rows == new {
        return;
    }
    let index = send(list, LB_GETCURSEL, 0, 0) as usize;
    let selected = rows.get(index).and_then(|item| new.iter().position(|candidate| candidate == item))
        .or_else(|| (index != usize::MAX && !new.is_empty()).then(|| index.min(new.len() - 1)));
    let top = send(list, LB_GETTOPINDEX, 0, 0).max(0) as usize;
    rows.clear();
    rows.extend_from_slice(new);
    drop(rows);
    state.hot.set(None);
    send(list, LB_SETCOUNT, new.len(), 0);
    send(list, LB_SETTOPINDEX, top.min(new.len().saturating_sub(1)), 0);
    if let Some(selected) = selected {
        send(list, LB_SETCURSEL, selected, 0);
    }
    let was_focused = GetFocus() == list;
    state.layout(owner);
    if new.is_empty() && was_focused {
        state.focus_section(owner);
    }
    let _ = InvalidateRect(Some(list), None, false);
}

pub(super) unsafe fn reorder(list: HWND, state: &Settings, up: bool) {
    let index = send(list, LB_GETCURSEL, 0, 0) as usize;
    let rows = state.rows.borrow();
    let Some(item) = rows.get(index) else { return };
    if state.section.get() == Section::Favorites {
        favorites::move_favorite(item, up);
    } else {
        favorites::move_window_item(item, up);
    }
}

unsafe fn remove(owner: HWND, state: &Settings, index: usize) {
    let Some(item) = state.rows.borrow().get(index).cloned() else { return };
    let favorite = state.section.get() == Section::Favorites;
    let name = if favorite { display_name(&item) } else { item.clone() };
    log_open_result(fav_dialog::show_settings(owner, &name, favorite, move |remove| {
        if remove {
            if favorite {
                favorites::remove(&item);
            } else {
                favorites::remove_window_item(&item);
            }
        }
    }));
}

unsafe fn hit(list: HWND, state: &Settings, lp: LPARAM) -> Option<(usize, POINT, RECT)> {
    let hit = send(list, LB_ITEMFROMPOINT, 0, lp.0) as usize;
    let index = util::loword(hit) as usize;
    if hit >> 16 != 0 || index >= state.rows.borrow().len() {
        return None;
    }
    let mut bounds = RECT::default();
    if send(list, LB_GETITEMRECT, index, std::ptr::from_mut(&mut bounds) as isize) < 0 {
        return None;
    }
    bounds.bottom = bounds.top + state.s(32);
    let point = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
    PtInRect(&bounds, point).as_bool().then_some((index, point, bounds))
}

unsafe extern "system" fn list_proc(list: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, owner: usize) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let owner = HWND(owner as *mut _);
        if let Some(state) = super::window_state::<Settings>(owner) {
            match msg {
                WM_MOUSEMOVE => {
                    let hot = hit(list, &state, lp).map(|(i, _, _)| i);
                    if state.hot.replace(hot) != hot {
                        let _ = InvalidateRect(Some(list), None, false);
                    }
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: list,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut track);
                }
                WM_MOUSELEAVE => {
                    state.hot.set(None);
                    let _ = InvalidateRect(Some(list), None, false);
                }
                WM_LBUTTONDOWN => {
                    if let Some((i, point, bounds)) = hit(list, &state, lp) {
                        if state.hot.get() == Some(i) && point.x >= bounds.right - state.s(30) {
                            send(list, LB_SETCURSEL, i, 0);
                            remove(owner, &state, i);
                            return LRESULT(0);
                        }
                    }
                }
                WM_VSCROLL | WM_MOUSEWHEEL => {
                    state.hot.set(None);
                    let _ = InvalidateRect(Some(list), None, false);
                }
                WM_NCDESTROY => { let _ = RemoveWindowSubclass(list, Some(list_proc), id); }
                _ => {}
            }
        }
        DefSubclassProc(list, msg, wp, lp)
    })).unwrap_or_else(|_| DefSubclassProc(list, msg, wp, lp))
}

pub(super) unsafe fn draw(state: &Settings, item: &DRAWITEMSTRUCT) {
    let colors = theme::pal();
    let hdc = item.hDC;
    let bounds = item.rcItem;
    paint::fill(hdc, &bounds, colors.bg);
    let rows = state.rows.borrow();
    let index = item.itemID as usize;
    let Some(name) = rows.get(index) else { return };
    let s = |value| state.s(value);
    let row = rect(bounds.left, bounds.top, bounds.right, bounds.top + s(32));
    let back = if item.itemState.0 & ODS_SELECTED.0 != 0 { colors.selected } else { colors.field };
    let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
    let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
    SetDCPenColor(hdc, util::rgb(colors.border_faint));
    SetDCBrushColor(hdc, util::rgb(back));
    let _ = RoundRect(hdc, row.left, row.top, row.right, row.bottom, s(14), s(14));
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);

    let old_font = SelectObject(hdc, state.font.get().into());
    let _ = SetBkMode(hdc, TRANSPARENT);
    let mut body = rect(row.left + s(10), row.top, row.right - s(30), row.bottom);
    if state.section.get() == Section::Favorites {
        icons::draw_folder(hdc, body.left, row.top + s(8), s(16));
        body.left += s(26);
        let path_start = body.left + (body.right - body.left) * 2 / 5;
        paint::draw_text(hdc, &display_name(name), colors.text,
            rect(body.left, body.top, path_start - s(10), body.bottom), DT_END_ELLIPSIS);
        body.left = path_start;
        paint::draw_text(hdc, name, colors.text_tertiary, body, DT_END_ELLIPSIS);
    } else {
        paint::draw_text(hdc, name, colors.text, body, DT_END_ELLIPSIS);
    }
    if state.hot.get() == Some(index) {
        paint::draw_text(hdc, "×", colors.text_tertiary,
            rect(row.right - s(30), row.top, row.right, row.bottom), DT_CENTER);
    }
    if item.itemState.0 & ODS_FOCUS.0 != 0 {
        let _ = DrawFocusRect(hdc, &rect(row.left + s(3), row.top + s(3), row.right - s(3), row.bottom - s(3)));
    }
    SelectObject(hdc, old_font);
}
