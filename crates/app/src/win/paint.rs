//! パス欄の枠, 列の見出し, 一覧の地, 下の帯をGDIで描く.

use super::theme::pal;
use super::util::rgb;
use tana_core::placement::scale;
use windows::core::w;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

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

fn path_rect(width: i32, dpi: u32) -> RECT {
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

unsafe fn fill(hdc: HDC, rc: &RECT, color: u32) {
    SetDCBrushColor(hdc, rgb(color));
    FillRect(hdc, rc, HBRUSH(GetStockObject(DC_BRUSH).0));
}

unsafe fn draw_path_frame(hdc: HDC, rc: RECT, dpi: u32) {
    let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
    let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
    SetDCPenColor(hdc, rgb(pal().border));
    SetDCBrushColor(hdc, rgb(pal().field));
    let corner = scale(12, dpi);
    let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, corner, corner);
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
}

unsafe fn draw_text(hdc: HDC, text: &str, color: u32, mut rc: RECT, flags: DRAW_TEXT_FORMAT) {
    if rc.right <= rc.left {
        return;
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    SetTextColor(hdc, rgb(color));
    DrawTextW(hdc, &mut wide, &mut rc, flags | DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER);
}

pub fn paint(hwnd: HWND, font: HFONT, dpi: u32) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut client = RECT::default();
        if GetClientRect(hwnd, &mut client).is_ok() && client.right > 0 && client.bottom > 0 {
            let s = |px| scale(px, dpi);
            let colors = pal();
            let old_font = SelectObject(hdc, font.into());
            SetBkMode(hdc, TRANSPARENT);
            fill(hdc, &client, colors.bg);
            draw_path_frame(hdc, path_rect(client.right, dpi), dpi);

            let pad = s(14);
            let right = (client.right - pad).max(pad);
            let size_left = (right - s(80)).max(pad);
            let date_left = (size_left - s(150)).max(pad);
            let status_top = (client.bottom - s(28)).max(0);
            let head_bottom = s(64).min(status_top);
            let head_top = s(40);
            let line = s(1).max(1);
            if head_bottom > head_top {
                let col = |left, right| RECT { left, top: head_top, right, bottom: head_bottom };
                draw_text(hdc, "Name", colors.text, col(s(44).min(date_left), date_left), DT_LEFT);
                draw_text(hdc, "Modified", colors.text_secondary, col(date_left, size_left), DT_RIGHT);
                draw_text(hdc, "Size", colors.text_secondary, col(size_left, right), DT_RIGHT);
                let rule = RECT { top: head_bottom - line, bottom: head_bottom, ..client };
                fill(hdc, &rule, colors.border_faint);
            }

            let status = RECT { top: status_top, ..client };
            fill(hdc, &status, colors.bg_subtle);
            let rule = RECT { bottom: (status_top + line).min(client.bottom), ..status };
            fill(hdc, &rule, colors.border_faint);
            draw_text(
                hdc,
                "Ready",
                colors.text_tertiary,
                RECT { left: pad, right, ..status },
                DT_LEFT,
            );
            SelectObject(hdc, old_font);
        }
        let _ = EndPaint(hwnd, &ps);
    }
}
