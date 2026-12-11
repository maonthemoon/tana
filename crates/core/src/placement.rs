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

/// 右の窓を出すために広げる外枠. 基準の幅はクライアント領域で測る.
pub fn expanded_window_rect(window: Rect, client_width: i32, work: Rect, dpi: u32) -> Option<Rect> {
    let original = window.right - window.left;
    if client_width >= scale(900, dpi) {
        return None;
    }
    let frame = (original - client_width).max(0);
    let width = (scale(960, dpi) + frame).min(work.right - work.left);
    if width <= original {
        return None;
    }
    let left = window.left.clamp(work.left, work.right - width);
    Some(Rect { left, right: left + width, ..window })
}

/// 右の窓を出している間に窓の大きさがどう変わったかを覚える.
#[derive(Clone, Copy, Debug)]
pub struct SplitResize {
    size: (i32, i32),
    original_width: Option<i32>,
    user_resized: bool,
}

impl SplitResize {
    pub fn new(bounds: Rect) -> Self {
        Self { size: Self::size_of(bounds), original_width: None, user_resized: false }
    }

    pub fn remember_expansion(&mut self, before: Rect) {
        self.original_width = Some(Self::size_of(before).0);
    }

    pub fn resized(&mut self, bounds: Rect, automatic: bool) {
        let size = Self::size_of(bounds);
        self.user_resized |= !automatic && size != self.size;
        self.size = size;
    }

    /// 自動で広げたときにだけ幅を元に戻す. その間に人が大きさを変えたら戻さない.
    pub fn restore_size(&self) -> Option<(i32, i32)> {
        self.original_width.filter(|_| !self.user_resized).map(|width| (width, self.size.1))
    }

    fn size_of(bounds: Rect) -> (i32, i32) {
        (bounds.right - bounds.left, bounds.bottom - bounds.top)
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

    #[test]
    fn split_expands_the_client_area_only_below_the_scaled_threshold() {
        let work = rect(0, 0, 1920, 1080);
        let window = rect(40, 80, 1409, 750);
        assert_eq!(expanded_window_rect(window, 1349, work, 144), Some(rect(40, 80, 1500, 750)));
        assert_eq!(expanded_window_rect(window, 1350, work, 144), None);
    }

    #[test]
    fn split_shifts_left_or_limits_width_to_the_work_area() {
        let window = rect(-900, 60, -100, 660);
        assert_eq!(expanded_window_rect(window, 784, rect(-1280, 0, 0, 720), 96),
            Some(rect(-976, 60, 0, 660)));
        assert_eq!(expanded_window_rect(window, 784, rect(-900, 0, 0, 720), 96),
            Some(rect(-900, 60, 0, 660)));
        assert_eq!(expanded_window_rect(window, 784, rect(-900, 0, -100, 720), 96), None);
    }

    #[test]
    fn closing_the_split_restores_only_the_width_of_an_automatic_expansion() {
        let original = rect(50, 50, 950, 650);
        let mut resize = SplitResize::new(original);
        assert_eq!(resize.restore_size(), None);

        let expanded = rect(40, 50, 1016, 650);
        resize.resized(expanded, true);
        resize.remember_expansion(original);
        // 窓の位置だけを動かしても幅は元に戻せる.
        resize.resized(rect(40, 60, 1016, 660), false);
        assert_eq!(resize.restore_size(), Some((900, 600)));
    }

    #[test]
    fn closing_the_split_keeps_the_size_after_a_manual_height_change() {
        let original = rect(50, 50, 950, 650);
        let expanded = rect(40, 50, 1016, 650);
        let mut resize = SplitResize::new(original);
        resize.resized(expanded, true);
        resize.remember_expansion(original);

        resize.resized(rect(40, 50, 1016, 720), false);
        assert_eq!(resize.restore_size(), None);
        resize.resized(expanded, false);
        assert_eq!(resize.restore_size(), None);
    }
}
