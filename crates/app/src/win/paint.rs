//! パス欄の枠, 列の見出し, 一覧の地, 下の帯をGDIで描く.

use super::folder_view::FolderView;
use super::theme::pal;
use super::{icons, read_folder, Window};
use super::util::rgb;
use std::path::PathBuf;
use tana_core::listing::{SortColumn, SortOrder};
use tana_core::placement::scale;
use tana_core::pocket::RowsSnapshot;
use windows::core::w;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, SM_CXVSCROLL};

pub fn font(dpi: u32) -> HFONT {
    font_sized(dpi, 13, false)
}

pub(super) fn font_sized(dpi: u32, size: i32, bold: bool) -> HFONT {
    let mut lf = LOGFONTW {
        lfHeight: -scale(size, dpi),
        lfWeight: if bold { FW_BOLD } else { FW_NORMAL }.0 as i32,
        lfCharSet: DEFAULT_CHARSET,
        lfQuality: CLEARTYPE_QUALITY,
        ..Default::default()
    };
    let face = w!("Yu Gothic UI");
    let name = unsafe { face.as_wide() };
    lf.lfFaceName[..name.len()].copy_from_slice(name);
    unsafe { CreateFontIndirectW(&lf) }
}

pub fn edit_colors(hdc: HDC, brush: HBRUSH) -> HBRUSH {
    unsafe {
        SetTextColor(hdc, rgb(pal().text));
        SetBkColor(hdc, rgb(pal().field));
    }
    brush
}

/// 左のFavoritesの欄の幅(F70). 一覧(ペイン)はこの分だけ右へ押される.
pub fn column_width(dpi: u32) -> i32 {
    scale(170, dpi)
}

/// パスの欄の左の`☆`(30×30. F70). `left`はペインの左端.
pub fn star_rect(left: i32, dpi: u32) -> RECT {
    RECT { left: left + scale(10, dpi), top: scale(7, dpi), right: left + scale(40, dpi), bottom: scale(37, dpi) }
}

pub fn path_rect(left: i32, width: i32, dpi: u32, star: bool) -> RECT {
    let margin = scale(10, dpi);
    let start = if star { star_rect(left, dpi).right + scale(6, dpi) } else { left + margin };
    RECT {
        left: start,
        top: scale(6, dpi),
        right: (width - margin).max(start),
        bottom: scale(38, dpi),
    }
}

pub fn edit_rect(left: i32, width: i32, dpi: u32, star: bool) -> RECT {
    let frame = path_rect(left, width, dpi, star);
    let padding = scale(9, dpi);
    let left = frame.left + padding;
    RECT {
        left,
        top: frame.top + scale(7, dpi),
        right: (frame.right - padding).max(left),
        bottom: frame.bottom - scale(5, dpi),
    }
}

fn filter_rect(left: i32, width: i32, dpi: u32) -> RECT {
    let margin = scale(10, dpi);
    RECT {
        left: left + margin,
        top: scale(40, dpi),
        right: (width - margin).max(left + margin),
        bottom: scale(68, dpi),
    }
}

pub fn filter_edit_rect(left: i32, width: i32, dpi: u32) -> RECT {
    let frame = filter_rect(left, width, dpi);
    let left = frame.left + scale(9, dpi);
    RECT {
        left,
        top: frame.top + scale(5, dpi),
        right: (frame.right - scale(178, dpi)).max(left),
        bottom: frame.bottom - scale(3, dpi),
    }
}

pub(super) unsafe fn fill(hdc: HDC, rc: &RECT, color: u32) {
    SetDCBrushColor(hdc, rgb(color));
    FillRect(hdc, rc, HBRUSH(GetStockObject(DC_BRUSH).0));
}

unsafe fn draw_field_frame(hdc: HDC, rc: RECT, dpi: u32, border: u32) {
    let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
    let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
    SetDCPenColor(hdc, rgb(border));
    SetDCBrushColor(hdc, rgb(pal().field));
    let corner = scale(12, dpi);
    let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, corner, corner);
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
}

pub(super) unsafe fn draw_text(hdc: HDC, text: &str, color: u32, mut rc: RECT, flags: DRAW_TEXT_FORMAT) {
    if rc.right <= rc.left {
        return;
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return;
    }
    SetTextColor(hdc, rgb(color));
    DrawTextW(hdc, &mut wide, &mut rc, flags | DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER);
}

pub struct Layout {
    /// ペイン(パスの欄から一覧まで)の左端. 左にFavoritesの欄を出しているときは, その幅.
    pub left: i32,
    header_top: i32,
    pub rows_top: i32,
    pub status_top: i32,
    pub row_height: i32,
    pub list_right: i32,
    pub page: usize,
    pub scrollbar: bool,
    name_right: i32,
    date_right: i32,
    columns_right: i32,
}

impl Layout {
    pub fn new(client: RECT, dpi: u32, count: usize, filtering: bool, left: i32, status_bar: bool) -> Self {
        Self::with_row_height(client, dpi, count, filtering, left, status_bar, 28)
    }

    pub(super) fn pocket(client: RECT, dpi: u32, count: usize) -> Self {
        Self::with_row_height(client, dpi, count, false, 0, false, 40)
    }

    pub(super) fn rows_rect(&self) -> RECT {
        RECT { left: self.left, top: self.rows_top, right: self.list_right, bottom: self.status_top }
    }

    fn with_row_height(client: RECT, dpi: u32, count: usize, filtering: bool, left: i32, status_bar: bool, row_height: i32) -> Self {
        let s = |px| scale(px, dpi);
        let filter_height = if filtering { 32 } else { 0 };
        let header_top = s(40 + filter_height);
        let rows_top = s(64 + filter_height);
        let status_top = (client.bottom - if status_bar { s(28) } else { 0 }).max(0);
        let row_height = s(row_height).max(1);
        let page = ((status_top - rows_top).max(0) / row_height).max(1) as usize;
        let scrollbar = count > page && status_top > rows_top;
        let bar_width = if scrollbar {
            unsafe { GetSystemMetricsForDpi(SM_CXVSCROLL, dpi) }
        } else {
            0
        };
        let list_right = (client.right - bar_width).max(left);
        let columns_right = (list_right - s(14)).max(left);
        let available = columns_right - left;
        let date_right = columns_right - s(80).min(available / 5);
        let name_right = date_right - s(150).min(available / 3);
        Self { left, header_top, rows_top, status_top, row_height, list_right, page, scrollbar,
            name_right, date_right, columns_right }
    }

    pub fn header_column(&self, x: i32, y: i32) -> Option<SortColumn> {
        if x < self.left || y < self.header_top || y >= self.rows_top.min(self.status_top) {
            return None;
        }
        if x < self.name_right {
            Some(SortColumn::Name)
        } else if x < self.date_right {
            Some(SortColumn::Modified)
        } else {
            None
        }
    }

    pub fn hit_row(&self, x: i32, y: i32, top: usize) -> Option<usize> {
        (x >= self.left && x < self.list_right && y >= self.rows_top && y < self.status_top)
            .then(|| top + ((y - self.rows_top) / self.row_height) as usize)
    }

    pub fn rename_rect(&self, offset: usize, dpi: u32) -> RECT {
        let s = |px| scale(px, dpi);
        let top = self.rows_top + offset as i32 * self.row_height;
        RECT {
            left: self.left + s(42),
            right: (self.name_right - s(6)).max(self.left + s(43)),
            top: top + s(2),
            bottom: (top + self.row_height - s(2)).min(self.status_top),
        }
    }
}

/// 左のFavoritesの欄に描くもの.
pub struct ColumnPaint {
    /// フォルダーのパス(Favoritesの並び順).
    pub rows: Vec<String>,
    /// 今のフォルダーと同じ行.
    pub current: Option<usize>,
    /// カーソルのある行と, それが`×`の上か.
    pub hot: Option<(usize, bool)>,
}

pub fn paint(hwnd: HWND, pane: &Window) {
    unsafe { paint_buffered(hwnd, |hdc, client| draw(hdc, client, hwnd, pane)) }
}

pub(super) unsafe fn paint_buffered(hwnd: HWND, draw: impl FnOnce(HDC, RECT)) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut client = RECT::default();
    if GetClientRect(hwnd, &mut client).is_ok() && client.right > 0 && client.bottom > 0 {
        let buffer = CreateCompatibleDC(Some(hdc));
        let bitmap = CreateCompatibleBitmap(hdc, client.right, client.bottom);
        if buffer.is_invalid() || bitmap.is_invalid() {
            draw(hdc, client);
        } else {
            let old = SelectObject(buffer, bitmap.into());
            let r = ps.rcPaint;
            IntersectClipRect(buffer, r.left, r.top, r.right, r.bottom);
            draw(buffer, client);
            let _ = BitBlt(hdc, r.left, r.top, r.right - r.left, r.bottom - r.top,
                Some(buffer), r.left, r.top, SRCCOPY);
            SelectObject(buffer, old);
        }
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(buffer);
    }
    let _ = EndPaint(hwnd, &ps);
}

unsafe fn draw(hdc: HDC, window_client: RECT, hwnd: HWND, pane: &Window) {
    let dpi = pane.dpi.get();
    let s = |px| scale(px, dpi);
    let colors = pal();
    let client = pane.pane_client(hwnd);
    let view = pane.view.borrow();
    let filtering = !view.navigation.filter().is_empty();
    let left = pane.pane_left();
    let is_right = pane.is_right();
    let layout = Layout::new(client, dpi, view.rows.len(), filtering, left, !is_right);
    let old_font = SelectObject(hdc, pane.font.get().into());
    SetBkMode(hdc, TRANSPARENT);
    fill(hdc, &window_client, colors.bg);
    if left > 0 {
        let area = RECT { left: 0, top: 0, right: left, bottom: layout.status_top };
        if RectVisible(hdc, &area).as_bool() {
            draw_column(hdc, &pane.paint_column(), dpi, layout.status_top);
        }
    }
    if !is_right {
        draw_star(hdc, star_rect(left, dpi), dpi, left > 0);
    }
    let border = if !is_right && pane.right_handle().is_invalid() {
        colors.border
    } else if is_right == pane.right_is_active() {
        if super::theme::is_dark() { colors.text_tertiary } else { 0xB8B4AA }
    } else {
        colors.border_faint
    };
    let frame = path_rect(left, client.right, dpi, !is_right);
    draw_field_frame(hdc, frame, dpi, border);
    if pane.pocket.get() {
        draw_text(hdc, "Pocket", colors.text, RECT { left: frame.left + s(9), ..frame }, DT_LEFT);
        draw_pocket(hdc, client, dpi, pane);
    } else if !pane.has_visible_folder() {
        pane.draw_right_content(hwnd, hdc);
    } else {
        draw_listing(hdc, client, dpi, &view, &layout, pane.show_hidden.get());
    }

    if !is_right {
        pane.draw_split(hdc, window_client);
        let status = RECT { top: layout.status_top, ..window_client };
        fill(hdc, &status, colors.bg_subtle);
        let rule = RECT { bottom: (layout.status_top + s(1).max(1)).min(client.bottom), ..status };
        fill(hdc, &rule, colors.border_faint);
        draw_text(hdc, &pane.status_line(), colors.text_tertiary,
            RECT { left: s(14), right: window_client.right - s(14), ..status },
            if pane.right_handle().is_invalid() { DT_LEFT | DT_END_ELLIPSIS } else { DT_LEFT });
    }
    SelectObject(hdc, old_font);
}

unsafe fn draw_pocket(hdc: HDC, client: RECT, dpi: u32, pane: &Window) {
    let s = |px| scale(px, dpi);
    let c = pal();
    let mut view = pane.pocket_view.borrow_mut();
    super::pocket::with_items(|items| {
        let layout = Layout::pocket(client, dpi, items.len());
        let header = RECT { left: s(44), top: layout.header_top, right: layout.list_right, bottom: layout.rows_top };
        draw_text(hdc, "Name", c.text, header, DT_LEFT);
        fill(hdc, &RECT { left: 0, top: layout.rows_top - s(1).max(1), ..header }, c.border_faint);
        let saved = SaveDC(hdc);
        IntersectClipRect(hdc, 0, layout.rows_top, layout.list_right, layout.status_top);
        if items.is_empty() {
            draw_small(hdc, dpi, || draw_text(hdc,
                "Pocket is empty. Press Ctrl+P on a file to add it.", c.text_tertiary,
                RECT { left: s(14), right: layout.list_right - s(14), top: layout.rows_top, bottom: layout.rows_top + s(40) },
                DT_LEFT | DT_END_ELLIPSIS));
        }
        for (offset, item) in items.iter().skip(view.scroll.top()).take(layout.page + 1).enumerate() {
            let top = layout.rows_top + offset as i32 * layout.row_height;
            let row = RECT { left: 0, top, right: layout.list_right, bottom: top + layout.row_height };
            if view.selection.contains(&item.path) {
                fill(hdc, &row, c.selected);
                fill(hdc, &RECT { left: s(4), right: s(7), top: top + s(6), bottom: row.bottom - s(6) }, c.accent);
            }
            let size = s(20);
            let draw_icon = |dc, x, y| {
                if item.folder {
                    icons::draw_folder(dc, x, y, size);
                } else {
                    icons::draw_file(dc, &item.path, x, y, size);
                }
            };
            let icon_x = s(14);
            let icon_y = top + (layout.row_height - size) / 2;
            if item.missing {
                dimmed_icon(hdc, icon_x, icon_y, size, draw_icon);
            } else {
                draw_icon(hdc, icon_x, icon_y);
            }
            let name = item.name();
            let mut title = RECT { left: s(44), right: row.right - s(14), top: top + s(3), bottom: top + s(22) };
            if item.missing {
                let name_width = text_width(hdc, &name);
                draw_small(hdc, dpi, || {
                    let warning = "Not found";
                    let warning_x = (title.left + name_width + s(6))
                        .min(title.right - text_width(hdc, warning));
                    let color = if super::theme::is_dark() { 0xE08E8E } else { 0xAA3333 };
                    draw_text(hdc, warning, color, RECT { left: warning_x.max(title.left), ..title }, DT_LEFT | DT_END_ELLIPSIS);
                    title.right = warning_x - s(6);
                });
            }
            draw_text(hdc, &name, if item.missing { c.text_tertiary } else { c.text }, title, DT_LEFT | DT_END_ELLIPSIS);
            draw_small(hdc, dpi, || draw_text(hdc, &item.subtitle(), c.text_tertiary,
                RECT { left: s(44), right: row.right - s(14), top: top + s(20), bottom: top + s(36) },
                DT_LEFT | DT_END_ELLIPSIS));
        }
        let _ = RestoreDC(hdc, saved);
        if pane.e2e {
            let rows = RowsSnapshot::new(items, &view.selection, view.scroll.top());
            if view.logged.as_ref() != Some(&rows) {
                let names = items.iter().map(|item| item.name()).collect::<Vec<_>>().join("|");
                let missing = items.iter().filter(|item| item.missing).map(|item| item.name()).collect::<Vec<_>>().join("|");
                let moved = items.iter().filter(|item| item.moved).map(|item| item.name()).collect::<Vec<_>>().join("|");
                super::diag::log(&format!("view: pocket rows={names} missing={missing} moved={moved}"));
                view.logged = Some(rows);
            }
        }
    });
}

unsafe fn dimmed_icon(hdc: HDC, x: i32, y: i32, size: i32, draw: impl FnOnce(HDC, i32, i32)) {
    let buffer = CreateCompatibleDC(Some(hdc));
    let bitmap = CreateCompatibleBitmap(hdc, size, size);
    if buffer.is_invalid() || bitmap.is_invalid() {
        draw(hdc, x, y);
    } else {
        let old = SelectObject(buffer, bitmap.into());
        let _ = BitBlt(buffer, 0, 0, size, size, Some(hdc), x, y, SRCCOPY);
        draw(buffer, 0, 0);
        let _ = AlphaBlend(hdc, x, y, size, size, buffer, 0, 0, size, size,
            BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 102, ..Default::default() });
        SelectObject(buffer, old);
    }
    let _ = DeleteObject(bitmap.into());
    let _ = DeleteDC(buffer);
}

unsafe fn draw_listing(hdc: HDC, client: RECT, dpi: u32, view: &FolderView, layout: &Layout, show_hidden: bool) {
    let s = |px| scale(px, dpi);
    let colors = pal();
    let left = layout.left;
    let filtering = !view.navigation.filter().is_empty();
    if filtering {
        let frame = filter_rect(left, client.right, dpi);
        draw_field_frame(hdc, frame, dpi, colors.accent);
        let edit = filter_edit_rect(left, client.right, dpi);
        let hint = format!("{} of {} · Esc clears", view.rows.len(), view.filter_total(show_hidden));
        draw_text(hdc, &hint, colors.text_tertiary,
            RECT { left: edit.right + s(4), right: frame.right - s(9), ..frame },
            DT_RIGHT | DT_END_ELLIPSIS);
    }

    let line = s(1).max(1);
    let head_bottom = layout.rows_top.min(layout.status_top);
    let head_top = layout.header_top;
    let label = |name, column| {
        if view.sort.column() != column {
            return String::from(name);
        }
        let arrow = match view.sort {
            SortOrder::NameAscending | SortOrder::ModifiedAscending => '▲',
            SortOrder::NameDescending | SortOrder::ModifiedDescending => '▼',
        };
        format!("{name} {arrow}")
    };
    if head_bottom > head_top {
        let col = |left, right| RECT { left, top: head_top, right, bottom: head_bottom };
        draw_text(hdc, &label("Name", SortColumn::Name), colors.text,
            col(left + s(44), layout.name_right), DT_LEFT | DT_END_ELLIPSIS);
        draw_text(hdc, &label("Modified", SortColumn::Modified), colors.text_secondary,
            col(layout.name_right, layout.date_right), DT_RIGHT);
        draw_text(hdc, "Size", colors.text_secondary,
            col(layout.date_right, layout.columns_right), DT_RIGHT);
        fill(hdc, &RECT { left, top: head_bottom - line, bottom: head_bottom, ..client }, colors.border_faint);
    }

    if layout.status_top > layout.rows_top {
        let saved = SaveDC(hdc);
        IntersectClipRect(hdc, left, layout.rows_top, layout.list_right, layout.status_top);
        draw_rows(hdc, layout, dpi, view);
        let _ = RestoreDC(hdc, saved);
    }

}

pub fn completion_row_height(dpi: u32) -> i32 {
    scale(25, dpi).max(1)
}

pub unsafe fn completions(hdc: HDC, bounds: RECT, font: HFONT, dpi: u32,
                          paths: &[PathBuf], selected: usize) {
    let colors = pal();
    let height = completion_row_height(dpi);
    fill(hdc, &bounds, colors.border);
    let interior = RECT {
        left: bounds.left + 1, right: bounds.right - 1,
        top: bounds.top + 1, bottom: bounds.bottom - 1,
    };
    fill(hdc, &interior, colors.field);
    let old_font = SelectObject(hdc, font.into());
    SetBkMode(hdc, TRANSPARENT);
    for (index, path) in paths.iter().enumerate() {
        let top = interior.top + height * index as i32;
        let row = RECT { top, bottom: top + height, ..interior };
        if index == selected {
            fill(hdc, &row, colors.selected);
        }
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        let pad = scale(9, dpi);
        draw_text(hdc, &name, colors.text,
            RECT { left: row.left + pad, right: row.right - pad, ..row }, DT_END_ELLIPSIS);
    }
    SelectObject(hdc, old_font);
}

/// 見出しと薄い字のパスに使う小さい字(11px).
pub fn small_font(dpi: u32) -> HFONT {
    let mut lf = LOGFONTW {
        lfHeight: -scale(11, dpi),
        lfWeight: FW_NORMAL.0 as i32,
        lfCharSet: DEFAULT_CHARSET,
        lfQuality: CLEARTYPE_QUALITY,
        ..Default::default()
    };
    let face = w!("Yu Gothic UI");
    let name = unsafe { face.as_wide() };
    lf.lfFaceName[..name.len()].copy_from_slice(name);
    unsafe { CreateFontIndirectW(&lf) }
}

/// Favoritesの見出し(`Favorites`と`Alt+↑/↓ to reorder`)を小さい字で描く.
pub(super) unsafe fn draw_small(hdc: HDC, dpi: u32, draw: impl FnOnce()) {
    let small = small_font(dpi);
    if small.is_invalid() {
        draw();
        return;
    }
    let old = SelectObject(hdc, small.into());
    draw();
    SelectObject(hdc, old);
    let _ = DeleteObject(small.into());
}

const DANGER: u32 = 0xB3261E;

fn hover_color(base: u32) -> u32 {
    let tint = if super::theme::is_dark() { 0x704334 } else { 0xF6D9CC };
    mix_color(base, tint, 0.6)
}

unsafe fn draw_star(hdc: HDC, rc: RECT, dpi: u32, on: bool) {
    let colors = pal();
    let (bg, border, text) = if on {
        (colors.accent, colors.accent, 0xFFFFFF)
    } else {
        (colors.field, colors.border_faint, colors.text_secondary)
    };
    let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
    let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
    SetDCPenColor(hdc, rgb(border));
    SetDCBrushColor(hdc, rgb(bg));
    let corner = scale(10, dpi);
    let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, corner, corner);
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
    draw_text(hdc, "☆", text, rc, DT_CENTER);
}

fn column_rows_top(dpi: u32) -> i32 {
    scale(30, dpi)
}

fn column_row(index: usize, dpi: u32) -> RECT {
    let top = column_rows_top(dpi) + scale(32, dpi) * index as i32;
    RECT { left: 0, top, right: column_width(dpi) - 1, bottom: top + scale(32, dpi) }
}

fn column_remove(row: RECT, dpi: u32) -> RECT {
    RECT {
        left: row.right - scale(30, dpi),
        top: row.top + scale(7, dpi),
        right: row.right - scale(8, dpi),
        bottom: row.bottom - scale(7, dpi),
    }
}

/// 左の欄で押した行と, `×`の上か.
pub fn column_hit(x: i32, y: i32, dpi: u32, count: usize, status_top: i32) -> Option<(usize, bool)> {
    if x < 0 || x >= column_width(dpi) || y < column_rows_top(dpi) || y >= status_top {
        return None;
    }
    let index = ((y - column_rows_top(dpi)) / scale(32, dpi).max(1)) as usize;
    if index >= count {
        return None;
    }
    let remove = column_remove(column_row(index, dpi), dpi);
    Some((index, x >= remove.left && x < remove.right))
}

unsafe fn draw_column(hdc: HDC, column: &ColumnPaint, dpi: u32, status_top: i32) {
    let s = |px| scale(px, dpi);
    let colors = pal();
    let width = column_width(dpi);
    let bg = if super::theme::is_dark() { colors.bg_subtle } else { 0xF6F4EE };
    fill(hdc, &RECT { left: 0, top: 0, right: width - 1, bottom: status_top }, bg);
    fill(hdc, &RECT { left: width - 1, top: 0, right: width, bottom: status_top }, colors.border);
    draw_small(hdc, dpi, || {
        draw_text(hdc, "Favorites", colors.text_tertiary,
            RECT { left: s(14), top: s(6), right: width - s(10), bottom: s(28) }, DT_LEFT | DT_END_ELLIPSIS);
    });
    let saved = SaveDC(hdc);
    IntersectClipRect(hdc, 0, column_rows_top(dpi), width - 1, status_top);
    if column.rows.is_empty() {
        let mut text: Vec<u16> = super::favorites_ui::EMPTY_MESSAGE.encode_utf16().collect();
        let mut rc = RECT { left: s(14), top: column_rows_top(dpi) + s(6), right: width - s(10), bottom: status_top };
        SetTextColor(hdc, rgb(colors.text_tertiary));
        DrawTextW(hdc, &mut text, &mut rc, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
    }
    for (index, path) in column.rows.iter().enumerate() {
        let row = column_row(index, dpi);
        if row.top >= status_top {
            break;
        }
        let hot = column.hot.filter(|(hot, _)| *hot == index).is_some();
        if hot {
            fill(hdc, &row, hover_color(bg));
        } else if column.current == Some(index) {
            fill(hdc, &row, colors.selected);
        }
        if column.current == Some(index) {
            fill(hdc, &RECT { left: s(4), right: s(7), top: row.top + s(8), bottom: row.bottom - s(8) }, colors.accent);
        }
        let icon = s(16);
        icons::draw_folder(hdc, s(14), row.top + (row.bottom - row.top - icon) / 2, icon);
        let remove = column_remove(row, dpi);
        let name_right = if hot { remove.left - s(4) } else { row.right - s(10) };
        draw_text(hdc, &tana_core::favorites::display_name(path), colors.text,
            RECT { left: s(38), right: name_right, ..row }, DT_LEFT | DT_END_ELLIPSIS);
        if hot {
            let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
            let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
            SetDCPenColor(hdc, rgb(DANGER));
            SetDCBrushColor(hdc, rgb(DANGER));
            let corner = s(6);
            let _ = RoundRect(hdc, remove.left, remove.top, remove.right, remove.bottom, corner, corner);
            SelectObject(hdc, old_brush);
            SelectObject(hdc, old_pen);
            draw_text(hdc, "×", 0xFFFFFF, remove, DT_CENTER);
        }
    }
    let _ = RestoreDC(hdc, saved);
}

/// パスの欄の下のFavoritesの一覧の, 見出し(上の余白を含む)と行の高さ.
pub fn dropdown_header_height(dpi: u32) -> i32 {
    scale(28, dpi)
}

pub fn dropdown_row_height(dpi: u32) -> i32 {
    scale(30, dpi).max(1)
}

/// 行を`visible`行出すときの高さ(枠を含む). Favoritesが空のときは案内の1行.
pub fn dropdown_height(visible: usize, dpi: u32) -> i32 {
    dropdown_header_height(dpi) + dropdown_row_height(dpi) * visible.max(1) as i32 + scale(6, dpi) + 2
}

/// 高さ`height`(枠を含む)に入る行の数. 少なくとも1行.
pub fn dropdown_fit(height: i32, dpi: u32) -> usize {
    ((height - dropdown_header_height(dpi) - scale(6, dpi) - 2) / dropdown_row_height(dpi)).max(1) as usize
}

/// 一覧の窓の中の`y`にある行(`rows`の中の位置).
pub fn dropdown_hit(y: i32, dpi: u32, top: usize, visible: usize, count: usize) -> Option<usize> {
    let offset = y - 1 - dropdown_header_height(dpi);
    if offset < 0 {
        return None;
    }
    let index = (offset / dropdown_row_height(dpi)) as usize;
    (index < visible && top + index < count).then_some(top + index)
}

pub struct DropdownPaint<'a> {
    pub rows: &'a [String],
    pub top: usize,
    pub visible: usize,
    pub selected: Option<usize>,
}

pub unsafe fn dropdown(hdc: HDC, bounds: RECT, font: HFONT, dpi: u32, list: &DropdownPaint) {
    favorite_rows(hdc, bounds, font, dpi, list, false);
}

pub(super) unsafe fn favorite_rows(hdc: HDC, bounds: RECT, font: HFONT, dpi: u32, list: &DropdownPaint, chooser: bool) {
    let s = |px| scale(px, dpi);
    let colors = pal();
    if !chooser {
        fill(hdc, &bounds, colors.border);
    }
    let interior = RECT {
        left: bounds.left + 1, right: bounds.right - 1,
        top: bounds.top + 1, bottom: bounds.bottom - 1,
    };
    fill(hdc, &interior, colors.bg);
    let old_font = SelectObject(hdc, font.into());
    SetBkMode(hdc, TRANSPARENT);
    let head = RECT { top: interior.top + s(6), bottom: interior.top + dropdown_header_height(dpi), ..interior };
    draw_small(hdc, dpi, || {
        draw_text(hdc, "Favorites", colors.text_tertiary,
            RECT { left: head.left + s(14), right: head.right - s(14), ..head }, DT_LEFT);
        if !chooser {
            draw_text(hdc, "Alt+↑/↓ to reorder", colors.text_tertiary,
                RECT { left: head.left + s(90), right: head.right - s(14), ..head }, DT_RIGHT | DT_END_ELLIPSIS);
        }
    });
    let rows_top = interior.top + dropdown_header_height(dpi);
    let height = dropdown_row_height(dpi);
    if chooser {
        fill(hdc, &RECT { top: rows_top - 1, bottom: rows_top, ..interior }, colors.border_faint);
    }
    if list.rows.is_empty() {
        let row = RECT { top: rows_top, bottom: rows_top + height, ..interior };
        let empty = if chooser { "No favorites yet. Type a path." } else { super::favorites_ui::EMPTY_MESSAGE };
        draw_text(hdc, empty, colors.text_tertiary,
            RECT { left: row.left + s(14), right: row.right - s(14), ..row }, DT_LEFT | DT_END_ELLIPSIS);
    }
    for (offset, path) in list.rows.iter().enumerate().skip(list.top).take(list.visible) {
        let top = rows_top + height * (offset - list.top) as i32;
        let row = RECT { top, bottom: top + height, ..interior };
        if list.selected == Some(offset) {
            fill(hdc, &row, colors.selected);
            fill(hdc, &RECT { left: row.left + s(4), right: row.left + s(7), top: top + s(7), bottom: row.bottom - s(7) },
                colors.accent);
        }
        let icon = s(16);
        icons::draw_folder(hdc, row.left + s(14), top + (height - icon) / 2, icon);
        let name = tana_core::favorites::display_name(path);
        let name_left = row.left + s(38);
        let name_limit = name_left + (row.right - name_left) * 3 / 5;
        let name_right = (name_left + text_width(hdc, &name)).min(name_limit);
        draw_text(hdc, &name, colors.text, RECT { left: name_left, right: name_right, ..row }, DT_LEFT | DT_END_ELLIPSIS);
        draw_small(hdc, dpi, || {
            draw_text(hdc, path, colors.text_tertiary,
                RECT { left: name_right + s(8), right: row.right - s(14), ..row }, DT_LEFT | DT_PATH_ELLIPSIS);
        });
    }
    SelectObject(hdc, old_font);
}

unsafe fn text_width(hdc: HDC, text: &str) -> i32 {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return 0;
    }
    let mut size = windows::Win32::Foundation::SIZE::default();
    let _ = GetTextExtentPoint32W(hdc, &wide, &mut size);
    size.cx
}

unsafe fn draw_rows(hdc: HDC, layout: &Layout, dpi: u32, view: &FolderView) {
    let s = |px| scale(px, dpi);
    let colors = pal();
    let year = i32::from(GetLocalTime().wYear);
    for (offset, row) in view.rows.iter().skip(view.scroll.top()).take(layout.page + 1).enumerate() {
        let top = layout.rows_top + offset as i32 * layout.row_height;
        if top >= layout.status_top {
            break;
        }
        let entry = row.entry();
        let bottom = top + layout.row_height;
        let column = |left, right| RECT { left, top, right, bottom };
        let highlight = view.highlight_amount(&entry.name);
        let x = layout.left;
        if view.selection.contains(&entry.name) {
            fill(hdc, &column(x, layout.list_right), colors.selected);
            fill(hdc, &RECT {
                left: x + s(4), right: x + s(7), top: top + s(6), bottom: bottom - s(6),
            }, colors.accent);
        } else if highlight > 0.0 {
            let new_row = if super::theme::is_dark() { 0x704334 } else { 0xF6D9CC };
            fill(hdc, &column(x, layout.list_right), mix_color(colors.bg, new_row, highlight));
        }
        let name_color = if entry.dimmed() { colors.text_tertiary } else { colors.text };
        let icon_size = s(20);
        icons::draw(hdc, entry, x + s(14), top + (layout.row_height - icon_size) / 2, icon_size);
        draw_text(hdc, &entry.name.to_string_lossy(), name_color,
            column(x + s(44), layout.name_right - s(8)), DT_LEFT | DT_END_ELLIPSIS);
        if let Some(date) = entry.modified.and_then(read_folder::local_date) {
            draw_text(hdc, &date.format(year), colors.text_tertiary,
                column(layout.name_right, layout.date_right), DT_RIGHT);
        }
        if view.has_metadata(&entry.name) {
            draw_text(hdc, &entry.size_text(), colors.text_tertiary,
                column(layout.date_right, layout.columns_right), DT_RIGHT);
        }
    }
}

fn mix_color(base: u32, tint: u32, amount: f32) -> u32 {
    let channel = |shift: u32| {
        let base = ((base >> shift) & 0xff) as f32;
        let tint = ((tint >> shift) & 0xff) as f32;
        ((base + (tint - base) * amount).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

pub(super) unsafe fn draw_lane(hdc: HDC, lane: RECT, send: RECT, take: RECT, enabled: tana_core::panes::Arrows, dpi: u32) {
    let colors = pal();
    let s = |px| scale(px, dpi);
    fill(hdc, &lane, colors.bg_subtle);
    fill(hdc, &RECT { right: lane.left + 1, ..lane }, colors.border);
    fill(hdc, &RECT { left: lane.right - 1, ..lane }, colors.border);
    let saved = SaveDC(hdc);
    IntersectClipRect(hdc, lane.left, lane.top, lane.right, lane.bottom);
    let mut lf = LOGFONTW {
        lfHeight: -s(20), lfCharSet: DEFAULT_CHARSET, lfQuality: CLEARTYPE_QUALITY,
        ..Default::default()
    };
    let face = w!("Segoe UI");
    lf.lfFaceName[..face.len()].copy_from_slice(face.as_wide());
    let font = CreateFontIndirectW(&lf);
    let old_font = SelectObject(hdc, font.into());
    for (button, label, enabled) in [(send, "→", enabled.send), (take, "←", enabled.take)] {
        let tint = |color| if enabled { color } else { mix_color(colors.bg_subtle, color, 0.35) };
        rounded(hdc, button, s(24), tint(colors.bg), tint(colors.border));
        draw_text(hdc, label, tint(colors.text_secondary), button, DT_CENTER);
    }
    SelectObject(hdc, old_font);
    let _ = DeleteObject(font.into());
    let _ = RestoreDC(hdc, saved);
}

pub(super) unsafe fn draw_tabs(hdc: HDC, [folder, pocket, clear, close]: [RECT; 4], name: &str, in_pocket: bool, count: usize, dpi: u32) {
    let colors = pal();
    let s = |px| scale(px, dpi);
    for (rect, text, active, badge) in [(folder, name, !in_pocket, 0), (pocket, "Pocket", in_pocket, count)] {
        if rect.right <= rect.left || rect.bottom <= rect.top {
            continue;
        }
        let (bg, border, fg) = if active {
            (colors.bg, colors.border, colors.text)
        } else {
            (colors.bg_subtle, colors.border_faint, colors.text_secondary)
        };
        rounded(hdc, rect, s(14), bg, border);
        draw_small(hdc, dpi, || {
            let mut text_bounds = RECT { left: rect.left + s(8), right: rect.right - s(8), ..rect };
            if badge > 0 {
                let count = badge.to_string();
                let width = (text_width(hdc, &count) + s(8)).max(s(16));
                let height = s(16);
                let top = rect.top + (rect.bottom - rect.top - height) / 2;
                let badge = RECT { left: text_bounds.right - width, right: text_bounds.right, top, bottom: top + height };
                if badge.left > text_bounds.left {
                    rounded(hdc, badge, height, colors.accent, colors.accent);
                    draw_text(hdc, &count, 0xFFFFFF, badge, DT_CENTER);
                    text_bounds.right = badge.left - s(4);
                }
            }
            draw_text(hdc, text, fg, text_bounds, DT_CENTER | DT_END_ELLIPSIS);
        });
    }
    if clear.right > clear.left {
        let button = RECT { right: clear.right - s(4), ..clear };
        rounded(hdc, button, s(12), colors.field, colors.border);
        draw_small(hdc, dpi, || draw_text(hdc, "Clear", colors.text_secondary, button, DT_CENTER));
    }
    draw_text(hdc, "×", colors.text_tertiary, close, DT_CENTER);
}

pub(super) unsafe fn rounded(hdc: HDC, rect: RECT, corner: i32, bg: u32, border: u32) {
    let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
    let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
    SetDCPenColor(hdc, rgb(border));
    SetDCBrushColor(hdc, rgb(bg));
    let _ = RoundRect(hdc, rect.left, rect.top, rect.right, rect.bottom, corner, corner);
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
}
