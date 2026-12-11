//! 棚(Tana)のWindowsに依存しない部分.

pub mod address;
pub mod box_folder;
pub mod context_menu;
pub mod fileops;
pub mod launch;
pub mod listing;
pub mod navigation;
pub mod network;
pub mod placement;

#[cfg(test)]
mod tests {
    #[test]
    fn hikidashi_core_is_linked() {
        // hikidashi-coreを読み込めることだけを確かめる(実装の前の土台)
        assert_eq!(hikidashi_core::pathlike::clean("  C:\\a  "), "C:\\a");
    }
}
