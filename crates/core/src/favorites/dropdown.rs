//! パスの欄の下に出すFavoritesの一覧(F38). 出している行と選んだ行, キーの分岐.
//! 行を選んでいる間だけ`↑`/`↓`/`Enter`/`Alt+↑`/`Alt+↓`/`Del`を一覧で使い, ほかはパスの欄の今までの動きに渡す.

use super::{path_key, Favorites};
use crate::listing::Dict;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Dropdown {
    /// パスの欄で打った文字. 一覧を出した直後は空(全部出す).
    query: String,
    /// 出している行のパス(Favoritesの並び順).
    rows: Vec<String>,
    /// 選んだ行(`rows`の中の位置). 選んでいなければパスの欄の文字を使う.
    selected: Option<usize>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DropdownKey {
    Down,
    Up,
    Enter,
    AltUp,
    AltDown,
    Delete,
    Escape,
    Tab,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DropdownAction {
    /// 一覧で受けた. 選んだ行が変わったかもしれないので描き直す.
    Handled,
    /// 一覧では使わない. パスの欄の今までの動きにする.
    PassThrough,
    /// 行を選んでいない`Enter`. パスの欄の文字で移る.
    Submit,
    /// 選んだ行のフォルダーへ移る.
    Open(String),
    /// 並べ替えた. 位置は0から.
    Moved { path: String, from: usize, to: usize },
    /// 外すかを確かめる画面を出す.
    ConfirmRemove(String),
    /// 一覧を閉じ, パスの欄を元のパスに戻す.
    Cancel,
    /// 一覧を閉じて補完する.
    Complete,
}

impl Dropdown {
    /// 出した直後. 全部の行を出し, どれも選ばない.
    pub fn new(favorites: &Favorites) -> Self {
        let mut dropdown = Self::default();
        dropdown.refresh(favorites, None);
        dropdown
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn rows(&self) -> &[String] {
        &self.rows
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected_path(&self) -> Option<&str> {
        self.rows.get(self.selected?).map(String::as_str)
    }

    /// パスの欄で打った文字で絞り直す. 選んだ行は外す.
    pub fn set_query(&mut self, favorites: &Favorites, query: &str, dict: Option<&Dict>) {
        self.query = query.to_owned();
        self.selected = None;
        self.refresh(favorites, dict);
    }

    /// Favoritesが変わったときに作り直す. 選んだフォルダーが残っていれば, 選んだままにする.
    pub fn refresh(&mut self, favorites: &Favorites, dict: Option<&Dict>) {
        let keep = self.selected_path().map(path_key);
        self.rows = favorites
            .filter(&self.query, dict)
            .into_iter()
            .map(|index| favorites.folders()[index].clone())
            .collect();
        self.selected = keep.and_then(|key| self.rows.iter().position(|row| path_key(row) == key));
    }

    /// 打った文字に合う行がないときは一覧を隠す.
    pub fn is_hidden(&self) -> bool {
        self.rows.is_empty() && !self.query.trim().is_empty()
    }

    /// Favoritesが空で, まだ何も打っていない. 見出しと案内の1行を出す.
    pub fn shows_empty_message(&self) -> bool {
        self.rows.is_empty() && self.query.trim().is_empty()
    }

    /// 並べ替えたときは`favorites`を書き換える. 外すのは確かめた後に呼ぶ側で行う.
    pub fn key(&mut self, favorites: &mut Favorites, key: DropdownKey, dict: Option<&Dict>) -> DropdownAction {
        use DropdownAction::*;
        match key {
            DropdownKey::Escape => return Cancel,
            DropdownKey::Tab => return Complete,
            _ => {}
        }
        let Some(row) = self.selected.filter(|&row| row < self.rows.len()) else {
            return match key {
                DropdownKey::Down if !self.rows.is_empty() => {
                    self.selected = Some(0);
                    Handled
                }
                DropdownKey::Enter => Submit,
                _ => PassThrough,
            };
        };
        let path = self.rows[row].clone();
        match key {
            DropdownKey::Down => {
                self.selected = Some((row + 1).min(self.rows.len() - 1));
                Handled
            }
            // 先頭の行で`↑`を押すと, 行を選ぶ前(パスの欄の文字)に戻る.
            DropdownKey::Up => {
                self.selected = row.checked_sub(1);
                Handled
            }
            DropdownKey::Enter => Open(path),
            DropdownKey::Delete => ConfirmRemove(path),
            DropdownKey::AltUp | DropdownKey::AltDown => {
                let Some(from) = favorites.position(&path) else { return Handled };
                let to = if key == DropdownKey::AltUp { favorites.move_up(from) } else { favorites.move_down(from) };
                self.refresh(favorites, dict);
                match to {
                    Some(to) => Moved { path, from, to },
                    None => Handled,
                }
            }
            DropdownKey::Escape | DropdownKey::Tab => unreachable!(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DropdownAction::*;
    use DropdownKey::*;

    const FAV1: &str = "C:\\Temp\\tana-e2e\\fav1";
    const FAV2: &str = "C:\\Temp\\tana-e2e\\fav2";
    const FAV3: &str = "C:\\Temp\\tana-e2e\\fav3";

    fn three() -> Favorites {
        Favorites::new([FAV1, FAV2, FAV3].map(String::from))
    }

    #[test]
    fn arrows_choose_a_row_and_stop_at_the_ends() {
        let mut favorites = three();
        let mut list = Dropdown::new(&favorites);
        assert_eq!(list.rows(), [FAV1, FAV2, FAV3]);
        assert_eq!(list.selected(), None);
        // 選ぶ前の↑はパスの欄に渡す
        assert_eq!(list.key(&mut favorites, Up, None), PassThrough);
        assert_eq!(list.key(&mut favorites, Down, None), Handled);
        assert_eq!(list.selected_path(), Some(FAV1));
        for _ in 0..4 {
            list.key(&mut favorites, Down, None);
        }
        assert_eq!(list.selected_path(), Some(FAV3));
        assert_eq!(list.key(&mut favorites, Up, None), Handled);
        assert_eq!(list.key(&mut favorites, Up, None), Handled);
        assert_eq!(list.selected_path(), Some(FAV1));
        // 先頭で↑を押すと行を選ぶ前に戻る
        assert_eq!(list.key(&mut favorites, Up, None), Handled);
        assert_eq!(list.selected(), None);
        assert_eq!(favorites, three());
    }

    #[test]
    fn enter_opens_the_chosen_row_or_uses_the_typed_path() {
        let mut favorites = three();
        let mut list = Dropdown::new(&favorites);
        assert_eq!(list.key(&mut favorites, Enter, None), Submit);
        list.key(&mut favorites, Down, None);
        list.key(&mut favorites, Down, None);
        assert_eq!(list.key(&mut favorites, Enter, None), Open(FAV2.into()));
    }

    #[test]
    fn alt_arrows_reorder_the_chosen_row_and_keep_it_chosen() {
        let mut favorites = three();
        let mut list = Dropdown::new(&favorites);
        // 選ぶ前のAlt+↑/↓はパスの欄に渡す(上のフォルダーへ移る)
        assert_eq!(list.key(&mut favorites, AltDown, None), PassThrough);
        assert_eq!(favorites, three());
        list.key(&mut favorites, Down, None);
        assert_eq!(list.key(&mut favorites, AltDown, None), Moved { path: FAV1.into(), from: 0, to: 1 });
        assert_eq!(favorites.folders(), [FAV2, FAV1, FAV3]);
        assert_eq!(list.rows(), [FAV2, FAV1, FAV3]);
        assert_eq!(list.selected_path(), Some(FAV1));
        assert_eq!(list.key(&mut favorites, AltDown, None), Moved { path: FAV1.into(), from: 1, to: 2 });
        // 末尾では動かない
        assert_eq!(list.key(&mut favorites, AltDown, None), Handled);
        assert_eq!(favorites.folders(), [FAV2, FAV3, FAV1]);
        assert_eq!(list.key(&mut favorites, AltUp, None), Moved { path: FAV1.into(), from: 2, to: 1 });
        assert_eq!(list.key(&mut favorites, AltUp, None), Moved { path: FAV1.into(), from: 1, to: 0 });
        assert_eq!(list.key(&mut favorites, AltUp, None), Handled);
        assert_eq!(favorites.folders(), [FAV1, FAV2, FAV3]);
        assert_eq!(list.selected(), Some(0));
    }

    #[test]
    fn delete_asks_about_the_chosen_row_only() {
        let mut favorites = three();
        let mut list = Dropdown::new(&favorites);
        assert_eq!(list.key(&mut favorites, Delete, None), PassThrough);
        list.key(&mut favorites, Down, None);
        list.key(&mut favorites, Down, None);
        assert_eq!(list.key(&mut favorites, Delete, None), ConfirmRemove(FAV2.into()));
        // 確かめるまでは外さない
        assert_eq!(favorites, three());
        favorites.remove(FAV2);
        list.refresh(&favorites, None);
        assert_eq!(list.rows(), [FAV1, FAV3]);
        assert_eq!(list.selected(), None);
    }

    #[test]
    fn escape_and_tab_close_the_list_whatever_is_chosen() {
        let mut favorites = three();
        let mut list = Dropdown::new(&favorites);
        assert_eq!(list.key(&mut favorites, Escape, None), Cancel);
        assert_eq!(list.key(&mut favorites, Tab, None), Complete);
        list.key(&mut favorites, Down, None);
        assert_eq!(list.key(&mut favorites, Escape, None), Cancel);
        assert_eq!(list.key(&mut favorites, Tab, None), Complete);
        assert_eq!(favorites, three());
    }

    #[test]
    fn typing_narrows_the_rows_and_hides_the_list_when_nothing_matches() {
        let mut favorites = three();
        let mut list = Dropdown::new(&favorites);
        list.key(&mut favorites, Down, None);
        list.set_query(&favorites, "fav2", None);
        assert_eq!(list.rows(), [FAV2]);
        assert_eq!(list.selected(), None);
        assert!(!list.is_hidden() && !list.shows_empty_message());
        list.set_query(&favorites, "nothing", None);
        assert!(list.is_hidden());
        assert_eq!(list.key(&mut favorites, Down, None), PassThrough);
        assert_eq!(list.key(&mut favorites, Enter, None), Submit);
        list.set_query(&favorites, "", None);
        assert_eq!(list.rows().len(), 3);
    }

    #[test]
    fn no_favorites_shows_the_message_until_something_is_typed() {
        let mut favorites = Favorites::default();
        let mut list = Dropdown::new(&favorites);
        assert!(list.shows_empty_message() && !list.is_hidden());
        assert_eq!(list.key(&mut favorites, Down, None), PassThrough);
        assert_eq!(list.key(&mut favorites, Enter, None), Submit);
        list.set_query(&favorites, "C:\\", None);
        assert!(list.is_hidden() && !list.shows_empty_message());
    }

    #[test]
    fn the_chosen_folder_stays_chosen_when_another_window_changes_the_list() {
        let mut favorites = three();
        let mut list = Dropdown::new(&favorites);
        list.key(&mut favorites, Down, None);
        list.key(&mut favorites, Down, None);
        let changed = Favorites::new([FAV3, FAV2.to_ascii_lowercase().as_str()].map(String::from));
        list.refresh(&changed, None);
        assert_eq!(list.selected(), Some(1));
        list.refresh(&Favorites::new([FAV3.to_owned()]), None);
        assert_eq!(list.selected(), None);
    }

    #[test]
    fn reordering_a_narrowed_list_swaps_with_the_next_folder_in_favorites() {
        let apple = "D:\\apple";
        let banana = "D:\\banana";
        let apricot = "D:\\apricot";
        let mut favorites = Favorites::new([apple, banana, apricot].map(String::from));
        let mut list = Dropdown::new(&favorites);
        list.set_query(&favorites, "ap", None);
        assert_eq!(list.rows(), [apple, apricot]);
        list.key(&mut favorites, Down, None);
        list.key(&mut favorites, Down, None);
        assert_eq!(list.key(&mut favorites, AltUp, None), Moved { path: apricot.into(), from: 2, to: 1 });
        assert_eq!(favorites.folders(), [apple, apricot, banana]);
        assert_eq!(list.rows(), [apple, apricot]);
        assert_eq!(list.selected_path(), Some(apricot));
    }
}
