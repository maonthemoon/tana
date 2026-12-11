//! パス欄の枠, 列の見出し, 一覧の地, 下の帯をGDIで描く.

use super::folder_view::FolderView;
use super::theme::pal;
use super::{icons, read_folder, show_hidden};
use super::util::rgb;
use std::path::PathBuf;
use tana_core::listing::{SortColumn, SortOrder};
use tana_core::placement::scale;
use windows::core::w;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, SM_CXVSCROLL};

pub fn font(dpi: u32) -> HFONT {
    let mut lf = LOGFONTW {
        lfHeight: -scale(13, dpi),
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

pub fn edit_colors(hdc: HDC, brush: HBRUSH) -> HBRUSH {
    unsafe {
        SetTextColor(hdc, rgb(pal().text));
        SetBkColor(hdc, rgb(pal().field));
    }
    brush
}

pub fn path_rect(width: i32, dpi: u32) -> RECT {
    let margin = scale(10, dpi);
    RECT {
        left: margin,
        top: scale(6, dpi),
        right: (width - margin).max(margin),
        bottom: scale(38, dpi),
    }
}

pub fn edit_rect(width: i32, dpi: u32) -> RECT {
    let frame = path_rect(width, dpi);
    let padding = scale(9, dpi);
    let left = frame.left + padding;
    RECT {
        left,
        top: frame.top + scale(7, dpi),
        right: (frame.right - padding).max(left),
        bottom: frame.bottom - scale(5, dpi),
    }
}

fn filter_rect(width: i32, dpi: u32) -> RECT {
    RECT { top: scale(40, dpi), bottom: scale(68, dpi), ..path_rect(width, dpi) }
}

pub fn filter_edit_rect(width: i32, dpi: u32) -> RECT {
    let frame = filter_rect(width, dpi);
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
    pub fn new(client: RECT, dpi: u32, count: usize, filtering: bool) -> Self {
        let s = |px| scale(px, dpi);
        let filter_height = if filtering { 32 } else { 0 };
        let header_top = s(40 + filter_height);
        let rows_top = s(64 + filter_height);
        let status_top = (client.bottom - s(28)).max(0);
        let row_height = s(28).max(1);
        let page = ((status_top - rows_top).max(0) / row_height).max(1) as usize;
        let scrollbar = count > page && status_top > rows_top;
        let bar_width = if scrollbar {
            unsafe { GetSystemMetricsForDpi(SM_CXVSCROLL, dpi) }
        } else {
            0
        };
        let list_right = (client.right - bar_width).max(0);
        let columns_right = (list_right - s(14)).max(0);
        let date_right = (columns_right - s(80)).max(0);
        let name_right = (date_right - s(150)).max(0);
        Self { header_top, rows_top, status_top, row_height, list_right, page, scrollbar,
            name_right, date_right, columns_right }
    }

    pub fn header_column(&self, x: i32, y: i32) -> Option<SortColumn> {
        if y < self.header_top || y >= self.rows_top.min(self.status_top) {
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
        (x >= 0 && x < self.list_right && y >= self.rows_top && y < self.status_top)
            .then(|| top + ((y - self.rows_top) / self.row_height) as usize)
    }

    pub fn rename_rect(&self, offset: usize, dpi: u32) -> RECT {
        let s = |px| scale(px, dpi);
        let top = self.rows_top + offset as i32 * self.row_height;
        RECT {
            left: s(42),
            right: (self.name_right - s(6)).max(s(43)),
            top: top + s(2),
            bottom: (top + self.row_height - s(2)).min(self.status_top),
        }
    }
}

pub fn paint(hwnd: HWND, font: HFONT, dpi: u32, view: &FolderView) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut client = RECT::default();
        if GetClientRect(hwnd, &mut client).is_ok() && client.right > 0 && client.bottom > 0 {
            let buffer = CreateCompatibleDC(Some(hdc));
            let bitmap = CreateCompatibleBitmap(hdc, client.right, client.bottom);
            if buffer.is_invalid() || bitmap.is_invalid() {
                draw(hdc, client, font, dpi, view);
            } else {
                let old = SelectObject(buffer, bitmap.into());
                draw(buffer, client, font, dpi, view);
                let r = ps.rcPaint;
                let _ = BitBlt(hdc, r.left, r.top, r.right - r.left, r.bottom - r.top,
                    Some(buffer), r.left, r.top, SRCCOPY);
                SelectObject(buffer, old);
            }
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(buffer);
        }
        let _ = EndPaint(hwnd, &ps);
    }
}

unsafe fn draw(hdc: HDC, client: RECT, font: HFONT, dpi: u32, view: &FolderView) {
    let s = |px| scale(px, dpi);
    let colors = pal();
    let filtering = !view.navigation.filter().is_empty();
    let layout = Layout::new(client, dpi, view.rows.len(), filtering);
    let old_font = SelectObject(hdc, font.into());
    SetBkMode(hdc, TRANSPARENT);
    fill(hdc, &client, colors.bg);
    draw_field_frame(hdc, path_rect(client.right, dpi), dpi, colors.border);
    if filtering {
        let frame = filter_rect(client.right, dpi);
        draw_field_frame(hdc, frame, dpi, colors.accent);
        let edit = filter_edit_rect(client.right, dpi);
        let hint = format!("{} of {} · Esc clears", view.rows.len(), view.filter_total(show_hidden()));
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
            col(s(44), layout.name_right), DT_LEFT | DT_END_ELLIPSIS);
        draw_text(hdc, &label("Modified", SortColumn::Modified), colors.text_secondary,
            col(layout.name_right, layout.date_right), DT_RIGHT);
        draw_text(hdc, "Size", colors.text_secondary,
            col(layout.date_right, layout.columns_right), DT_RIGHT);
        fill(hdc, &RECT { top: head_bottom - line, bottom: head_bottom, ..client }, colors.border_faint);
    }

    if layout.status_top > layout.rows_top {
        let saved = SaveDC(hdc);
        IntersectClipRect(hdc, 0, layout.rows_top, layout.list_right, layout.status_top);
        draw_rows(hdc, &layout, dpi, view);
        let _ = RestoreDC(hdc, saved);
    }

    let status = RECT { top: layout.status_top, ..client };
    fill(hdc, &status, colors.bg_subtle);
    let rule = RECT { bottom: (layout.status_top + line).min(client.bottom), ..status };
    fill(hdc, &rule, colors.border_faint);
    draw_text(hdc, &view.status(), colors.text_tertiary,
        RECT { left: s(14), right: client.right - s(14), ..status }, DT_LEFT | DT_END_ELLIPSIS);
    SelectObject(hdc, old_font);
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
        if view.selection.contains(&entry.name) {
            fill(hdc, &column(0, layout.list_right), colors.selected);
            fill(hdc, &RECT {
                left: s(4), right: s(7), top: top + s(6), bottom: bottom - s(6),
            }, colors.accent);
        } else if highlight > 0.0 {
            let new_row = if super::theme::is_dark() { 0x704334 } else { 0xF6D9CC };
            fill(hdc, &column(0, layout.list_right), mix_color(colors.bg, new_row, highlight));
        }
        let name_color = if entry.dimmed() { colors.text_tertiary } else { colors.text };
        let icon_size = s(20);
        icons::draw(hdc, entry, s(14), top + (layout.row_height - icon_size) / 2, icon_size);
        draw_text(hdc, &entry.name.to_string_lossy(), name_color,
            column(s(44), layout.name_right - s(8)), DT_LEFT | DT_END_ELLIPSIS);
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
