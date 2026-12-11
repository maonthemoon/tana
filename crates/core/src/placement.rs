//! 新しい窓の大きさと位置(F74).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// 96 DPIを基準とする長さを物理ピクセルに換算する.
pub fn scale(logical_px: i32, dpi: u32) -> i32 {
    ((i64::from(logical_px) * i64::from(dpi) + 48) / 96) as i32
}

/// カーソルがあるモニターの作業領域に, 窓の外枠を収めて中央に置く.
pub fn initial_window_rect(work_area: Rect, dpi: u32) -> Rect {
    let work_width = work_area.right - work_area.left;
    let work_height = work_area.bottom - work_area.top;
    let width = scale(900, dpi).min(work_width);
    let height = scale(600, dpi).min(work_height);
    let left = work_area.left + (work_width - width) / 2;
    let top = work_area.top + (work_height - height) / 2;
    Rect {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn centers_the_outer_window_in_the_work_area() {
        assert_eq!(
            initial_window_rect(rect(0, 40, 1024, 768), 96),
            rect(62, 104, 962, 704)
        );
    }

    #[test]
    fn scales_on_the_cursor_monitor_left_of_the_primary() {
        assert_eq!(
            initial_window_rect(rect(-1920, -120, -40, 960), 144),
            rect(-1655, -30, -305, 870)
        );
    }

    #[test]
    fn fits_when_both_dimensions_exceed_the_work_area() {
        let work = rect(-800, 24, 0, 564);
        assert_eq!(initial_window_rect(work, 96), work);
    }

    #[test]
    fn clamps_each_dimension_independently_after_scaling() {
        assert_eq!(
            initial_window_rect(rect(1200, 30, 2200, 1060), 120),
            rect(1200, 170, 2200, 920)
        );
    }
}
