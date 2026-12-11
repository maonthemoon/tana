//! 右の窓の間の帯の矢印を使えるか(F28, F30, F41, F100).

use crate::favorites::path_key;

/// 右の窓に出ているもの.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RightContent<'a> {
    /// Favoritesから選ぶ前.
    ChooseFolder,
    Folder(&'a str),
    Pocket,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Arrows {
    /// `→`: 左で選んだものを右へ.
    pub send: bool,
    /// `←`: 右で選んだものを左へ.
    pub take: bool,
}

/// `pocket_count`はポケットの件数. ポケットで選んだ数は件数を超えないものとして扱う.
pub fn arrows(left_folder: &str, right: RightContent<'_>, left_selected: usize, right_selected: usize, pocket_count: usize) -> Arrows {
    match right {
        RightContent::ChooseFolder => Arrows::default(),
        RightContent::Folder(folder) => {
            let different = path_key(folder) != path_key(left_folder);
            Arrows { send: different && left_selected > 0, take: different && right_selected > 0 }
        }
        RightContent::Pocket => Arrows { send: left_selected > 0, take: right_selected.min(pocket_count) > 0 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: &str = "C:\\Work\\left";

    #[test]
    fn nothing_works_before_choosing_a_folder() {
        assert_eq!(arrows(LEFT, RightContent::ChooseFolder, 3, 3, 3), Arrows { send: false, take: false });
    }

    #[test]
    fn folders_need_a_selection_and_a_different_folder() {
        let right = RightContent::Folder("C:\\Work\\right");
        assert_eq!(arrows(LEFT, right, 1, 0, 0), Arrows { send: true, take: false });
        assert_eq!(arrows(LEFT, right, 0, 2, 0), Arrows { send: false, take: true });
        assert_eq!(arrows(LEFT, right, 2, 1, 0), Arrows { send: true, take: true });
        assert_eq!(arrows(LEFT, right, 0, 0, 5), Arrows { send: false, take: false });
        for same in ["C:\\Work\\left", "c:\\WORK\\Left\\"] {
            assert_eq!(arrows(LEFT, RightContent::Folder(same), 3, 3, 0), Arrows { send: false, take: false }, "{same}");
        }
    }

    #[test]
    fn pocket_takes_selected_items_and_receives_the_left_selection() {
        assert_eq!(arrows(LEFT, RightContent::Pocket, 1, 0, 0), Arrows { send: true, take: false });
        assert_eq!(arrows(LEFT, RightContent::Pocket, 0, 1, 2), Arrows { send: false, take: true });
        assert_eq!(arrows(LEFT, RightContent::Pocket, 0, 0, 2), Arrows { send: false, take: false });
        assert_eq!(arrows(LEFT, RightContent::Pocket, 0, 1, 0), Arrows { send: false, take: false });
    }
}
