//! プレビューの枠, 画像, Excelの表をGDIで描く.

use super::{Bitmap, Content, State, CORNER};
use crate::win::{icons, paint::{draw_text, fill, font_sized, paint_buffered}, theme, util::rgb};
use tana_core::placement::scale;
use tana_core::preview::{Cell, Sheet};
use windows::Win32::Foundation::{HWND, RECT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT { left, top, right, bottom }
}

pub(super) unsafe fn close_button(hwnd: HWND) -> RECT {
    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let size = scale(34, GetDpiForWindow(hwnd));
    rect(client.right - size, 0, client.right, size)
}

pub(super) unsafe fn paint(hwnd: HWND, state: &State) {
    paint_buffered(hwnd, |hdc, client| {
        let dpi = GetDpiForWindow(hwnd);
        let fonts = Fonts::new(dpi);
        let old = SelectObject(hdc, fonts.normal.into());
        SetBkMode(hdc, TRANSPARENT);
        draw(hwnd, hdc, client, state, &fonts, dpi);
        SelectObject(hdc, old);
    });
}

struct Fonts {
    normal: HFONT,
    bold: HFONT,
    small: HFONT,
    small_bold: HFONT,
}

impl Fonts {
    fn new(dpi: u32) -> Self {
        Self {
            normal: font_sized(dpi, 13, false),
            bold: font_sized(dpi, 13, true),
            small: font_sized(dpi, 11, false),
            small_bold: font_sized(dpi, 11, true),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for font in [self.normal, self.bold, self.small, self.small_bold] {
            unsafe { let _ = DeleteObject(font.into()); }
        }
    }
}

unsafe fn draw(hwnd: HWND, hdc: HDC, client: RECT, state: &State, fonts: &Fonts, dpi: u32) {
    let p = |px| scale(px, dpi);
    let color = theme::pal();
    let body_top = p(34);
    let body_bottom = client.bottom - p(30);
    let body = rect(1, body_top + 1, client.right - 1, body_bottom);
    fill(hdc, &client, color.bg);
    fill(hdc, &body, if theme::is_dark() { color.field } else { 0xECEBE6 });
    fill(hdc, &rect(1, body_bottom + 1, client.right - 1, client.bottom), color.bg_subtle);
    for y in [body_top, body_bottom] {
        fill(hdc, &rect(1, y, client.right - 1, y + 1), color.border_faint);
    }
    let name = state.item.name();
    let icon = p(16);
    icons::draw_file(hdc, name, p(12), (body_top - icon) / 2, icon);
    let button = close_button(hwnd);
    draw_text(hdc, &name.to_string_lossy(), color.text,
        rect(p(36), 0, button.left, body_top), DT_END_ELLIPSIS);
    draw_text(hdc, "✕", color.text_tertiary, button, DT_CENTER);

    SelectObject(hdc, fonts.small.into());
    let navigation = match state.content {
        Some(Content::Excel { .. }) => " · ← → sheet",
        Some(Content::Pdf { .. }) => " · ← → page",
        _ => "",
    };
    draw_text(hdc, &format!("↑ ↓ previous / next{navigation} · Enter opens · Space or Esc closes"),
        color.text_tertiary, rect(p(12), body_bottom + 1, client.right - p(12), client.bottom - 1),
        DT_END_ELLIPSIS);

    let saved = SaveDC(hdc);
    IntersectClipRect(hdc, body.left, body.top, body.right, body.bottom);
    if state.loading {
        SelectObject(hdc, fonts.normal.into());
        draw_text(hdc, "Loading…", color.text_secondary, body, DT_CENTER);
    } else if let Some(content) = &state.content {
        match content {
            Content::Image(bitmap) | Content::PowerPoint(Some(bitmap)) => draw_bitmap(hdc, body, bitmap),
            Content::Pdf { part, image: Ok(bitmap) } => {
                draw_bitmap(hdc, body, bitmap);
                let text = format!("Page {} of {}", part.index + 1, part.count);
                let right = body.right - p(12);
                let bottom = body.bottom - p(8);
                let badge = rect(right - text_width(hdc, &text) - p(16), bottom - p(18), right, bottom);
                let clear = SelectObject(hdc, GetStockObject(NULL_PEN));
                let brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
                SetDCBrushColor(hdc, rgb(color.bg));
                let _ = RoundRect(hdc, badge.left, badge.top, badge.right, badge.bottom, p(20), p(20));
                SelectObject(hdc, brush);
                SelectObject(hdc, clear);
                draw_text(hdc, &text, color.text_secondary, badge, DT_CENTER);
            }
            Content::Excel { names, index, sheet } => {
                let tab_top = body.bottom - p(26);
                let table = rect(body.left, body.top, body.right, tab_top);
                match sheet {
                    Ok(Sheet::Cells(rows)) => draw_cells(hdc, table, rows, dpi),
                    Ok(Sheet::TooLarge) => {
                        SelectObject(hdc, fonts.normal.into());
                        draw_text(hdc, "This sheet is too large to preview.", color.text_secondary, table, DT_CENTER);
                    }
                    Err(error) => draw_error(hdc, table, fonts, dpi, error),
                }
                draw_tabs(hdc, rect(body.left, tab_top, body.right, body.bottom), names, *index, fonts, dpi);
            }
            Content::Label(app) => {
                let hint = format!("Enter opens it in {} · Space closes", app.name());
                draw_notice(hdc, body, fonts, dpi, Some(name), &[
                    "This file is protected by a sensitivity label.",
                    "Tana can't read inside it, so there is no preview.", &hint,
                ]);
            }
            Content::Online { in_box, size } => {
                let place = if *in_box { " in Box" } else { "" };
                let message = format!("Online-only file{place} ({size}).");
                draw_notice(hdc, body, fonts, dpi, Some(name), &[
                    &message, "A preview would download it, so Tana doesn't read it.",
                    "Enter opens it (downloads) · Space closes",
                ]);
            }
            Content::PowerPoint(None) => draw_notice(hdc, body, fonts, dpi, Some(name), &[
                "No preview inside this file", "Enter opens it · Space closes",
            ]),
            Content::Unsupported => draw_notice(hdc, body, fonts, dpi, Some(name), &[
                "No preview for this file type", "Enter opens it · Space closes",
            ]),
            Content::Error(error) | Content::Pdf { image: Err(error), .. } => {
                draw_error(hdc, body, fonts, dpi, error);
            }
        }
    }
    let _ = RestoreDC(hdc, saved);
    let region = CreateRoundRectRgn(0, 0, client.right, client.bottom, p(2 * CORNER), p(2 * CORNER));
    if !region.is_invalid() {
        SetDCBrushColor(hdc, rgb(color.border));
        let _ = FrameRgn(hdc, region, HBRUSH(GetStockObject(DC_BRUSH).0), 1, 1);
        let _ = DeleteObject(region.into());
    }
}

unsafe fn draw_error(hdc: HDC, body: RECT, fonts: &Fonts, dpi: u32, error: &str) {
    draw_notice(hdc, body, fonts, dpi, None, &[
        &format!("Can't read this file: {error}"), "Enter opens it · Space closes",
    ]);
}

unsafe fn draw_notice(hdc: HDC, body: RECT, fonts: &Fonts, dpi: u32, icon: Option<&std::ffi::OsStr>, lines: &[&str]) {
    let p = |px| scale(px, dpi);
    let color = theme::pal();
    let icon_height = if icon.is_some() { p(56) + p(12) } else { 0 };
    let line_height = p(22);
    let mut top = (body.top + body.bottom - icon_height - lines.len() as i32 * line_height) / 2;
    if let Some(name) = icon {
        icons::draw_file(hdc, name, (body.left + body.right - p(56)) / 2, top, p(56));
        top += icon_height;
    }
    for (i, text) in lines.iter().enumerate() {
        let (font, color) = if i == 0 {
            (fonts.bold, color.text)
        } else if i + 1 == lines.len() {
            (fonts.small, color.text_tertiary)
        } else {
            (fonts.normal, color.text_secondary)
        };
        SelectObject(hdc, font.into());
        draw_text(hdc, text, color, rect(body.left + p(12), top, body.right - p(12), top + line_height),
            DT_CENTER | DT_END_ELLIPSIS);
        top += line_height;
    }
}

unsafe fn draw_bitmap(hdc: HDC, body: RECT, bitmap: &Bitmap) {
    let w = body.right - body.left;
    let h = body.bottom - body.top;
    if w <= 0 || h <= 0 {
        return;
    }
    let (bw, bh) = (bitmap.width, bitmap.height);
    let ratio = f64::min(w as f64 / bw as f64, h as f64 / bh as f64).min(1.);
    let width = ((bw as f64 * ratio).round() as i32).max(1);
    let height = ((bh as f64 * ratio).round() as i32).max(1);
    let source = CreateCompatibleDC(Some(hdc));
    if source.is_invalid() {
        return;
    }
    let old = SelectObject(source, HBITMAP(bitmap.handle as *mut _).into());
    let _ = AlphaBlend(hdc, body.left + (w - width) / 2, body.top + (h - height) / 2, width, height,
        source, 0, 0, bw, bh, BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8,
        });
    SelectObject(source, old);
    let _ = DeleteDC(source);
}

fn cell_text(cell: &Cell) -> &str {
    match cell {
        Cell::Empty => "",
        Cell::Text(text) | Cell::Number(text) => text,
        Cell::Bool(true) => "TRUE",
        Cell::Bool(false) => "FALSE",
    }
}

fn visible_text(text: &str) -> &str {
    // 列幅の上限より十分長い文字列は, 幅の計算と描画に必要な先頭部分だけを渡す.
    let end = text.char_indices().nth(256).map_or(text.len(), |(index, _)| index);
    &text[..end]
}

unsafe fn text_width(hdc: HDC, text: &str) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let mut size = SIZE::default();
    let wide: Vec<u16> = visible_text(text).encode_utf16().collect();
    let _ = GetTextExtentPoint32W(hdc, &wide, &mut size);
    size.cx
}

unsafe fn draw_cells(hdc: HDC, body: RECT, rows: &[Vec<Cell>], dpi: u32) {
    let p = |px| scale(px, dpi);
    let colors = theme::pal();
    let (grid, heading, text) = if theme::is_dark() {
        (colors.border, colors.bg_subtle, colors.text_tertiary)
    } else {
        (0xE2DFD7, 0xF3F1EC, 0x77756F)
    };
    let number_width = p(36);
    let row_height = p(22);
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let mut widths = vec![p(32); columns];
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(text_width(hdc, cell_text(cell)) + p(16)).min(p(200));
        }
    }
    let width = number_width + widths.iter().sum::<i32>();
    let row_count = rows.len().max(1);
    let height = (row_count as i32 + 1) * row_height;
    let left = body.left + p(8).max((body.right - body.left - width) / 2);
    let top = body.top + p(8).max((body.bottom - body.top - height) / 2);
    let saved = SaveDC(hdc);
    IntersectClipRect(hdc, body.left, body.top, body.right, body.bottom);
    for i in 0..=row_count {
        let y = top + i as i32 * row_height;
        if y >= body.bottom {
            break;
        }
        let row = rect(left, y, left + width, y + row_height);
        fill(hdc, &row, if i == 0 { heading } else { colors.field });
        fill(hdc, &rect(left, y, left + number_width, row.bottom), heading);
        fill(hdc, &rect(left, y, row.right, y + 1), grid);
        fill(hdc, &rect(left, y, left + 1, row.bottom + 1), grid);
        if i != 0 {
            draw_text(hdc, &i.to_string(), text, rect(left, y, left + number_width, row.bottom), DT_CENTER);
        }
        let mut x = left + number_width;
        for (j, width) in widths.iter().enumerate() {
            if x >= body.right {
                break;
            }
            fill(hdc, &rect(x, y, x + 1, row.bottom + 1), grid);
            if i == 0 {
                let heading = (b'A' + j as u8) as char;
                draw_text(hdc, &heading.to_string(), text, rect(x, y, x + width, row.bottom), DT_CENTER);
            } else if let Some(cell) = rows.get(i - 1).and_then(|row| row.get(j)) {
                let align = if matches!(cell, Cell::Number(_)) { DT_RIGHT } else { DT_LEFT };
                let range = rect(x + p(8), y, x + width - p(8), row.bottom);
                draw_text(hdc, visible_text(cell_text(cell)), colors.text, range, align);
            }
            x += width;
        }
        fill(hdc, &rect(row.right, y, row.right + 1, row.bottom + 1), grid);
    }
    fill(hdc, &rect(left, top + height, left + width, top + height + 1), grid);
    let _ = RestoreDC(hdc, saved);
}

unsafe fn draw_tabs(hdc: HDC, area: RECT, names: &[String], active: usize, fonts: &Fonts, dpi: u32) {
    let p = |px| scale(px, dpi);
    let colors = theme::pal();
    let (bg, border) = if theme::is_dark() { (colors.bg_subtle, colors.border) } else { (0xE4E2DC, 0xD5D2CA) };
    fill(hdc, &area, bg);
    fill(hdc, &rect(area.left, area.top, area.right, area.top + 1), border);

    let saved = SaveDC(hdc);
    IntersectClipRect(hdc, area.left, area.top, area.right, area.bottom);
    let gap = p(2);
    let left = area.left + p(10);
    let max_width = area.right - left - p(10);
    let widths: Vec<_> = names.iter().enumerate().map(|(i, name)| {
        SelectObject(hdc, if i == active { fonts.small_bold.into() } else { fonts.small.into() });
        (text_width(hdc, name) + p(24)).min(max_width)
    }).collect();
    let mut start = active;
    let mut width = widths[active];
    while start > 0 && width + gap + widths[start - 1] <= max_width {
        start -= 1;
        width += gap + widths[start];
    }
    let mut x = left;
    for i in start..names.len() {
        if x >= area.right {
            break;
        }
        let tab = rect(x, area.top + 1, x + widths[i], area.bottom);
        let (font, text) = if i == active {
            fill(hdc, &tab, theme::LIGHT.field);
            fill(hdc, &rect(x, area.bottom - p(2), tab.right, area.bottom), 0x1D7044);
            (fonts.small_bold, theme::LIGHT.text)
        } else {
            (fonts.small, colors.text_secondary)
        };
        SelectObject(hdc, font.into());
        draw_text(hdc, &names[i], text,
            rect(tab.left + p(12), tab.top, tab.right - p(12), tab.bottom - p(2)), DT_END_ELLIPSIS);
        x = tab.right + gap;
    }
    let _ = RestoreDC(hdc, saved);
}
