//! 帯(棚の窓. 英語. F39)と, hikidashiから入れたときの知らせ(設定の言語. F20, F104)の文言.

use crate::i18n::{tr, Lang};
use crate::pocket::AddResult;

/// ポケットに入れたときの帯. 何も渡されなかった(選んでいない)ときは出さない.
pub fn pocket_added(result: &AddResult, total: usize) -> Option<String> {
    let AddResult { added, already, .. } = *result;
    match (added, already) {
        (0, 0) => None,
        (0, _) => Some("Already in Pocket".into()),
        (1, 0) => Some(format!("Added {} to Pocket ({total})", result.first_added.as_deref().unwrap_or_default())),
        (_, 0) => Some(format!("Added {added} items to Pocket ({total})")),
        (_, _) => Some(format!("Added {} to Pocket · {already} already there", items(added))),
    }
}

pub fn pocket_removed(count: usize) -> String {
    format!("Removed {} from Pocket", items(count))
}

pub fn pocket_cleared() -> String {
    "Pocket is empty".into()
}

pub fn nothing_to_paste() -> String {
    "Nothing to paste from Pocket".into()
}

pub fn favorite_added(name: &str) -> String {
    format!("Added {name} to Favorites")
}

pub fn favorite_already() -> String {
    "Already in Favorites".into()
}

pub fn favorite_removed(name: &str) -> String {
    format!("Removed {name} from Favorites")
}

/// hikidashiから入れたときの知らせの(題, 下の行). `names`は入れた項目の名前.
pub fn pocket_toast(lang: Lang, names: &[String]) -> (String, String) {
    let count = names.len();
    let title = if count == 1 {
        "Added 1 item to Tana's Pocket".to_owned()
    } else {
        format!("Added {count} items to Tana's Pocket")
    };
    let first = names.first().map(String::as_str).unwrap_or_default();
    let body = match (count, lang) {
        (0 | 1, _) => first.to_owned(),
        (_, Lang::En) => format!("{first} and {} more", count - 1),
        (_, Lang::Ja) => format!("{first} ほか{}件", count - 1),
    };
    (tr(lang, &title), body)
}

fn items(count: usize) -> String {
    if count == 1 { "1 item".into() } else { format!("{count} items") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(added: usize, already: usize, first: &str) -> AddResult {
        AddResult { added, already, first_added: Some(first.into()).filter(|_| added > 0) }
    }

    #[test]
    fn pocket_banner_for_one_many_and_some_already_there() {
        assert_eq!(pocket_added(&result(1, 0, "x.txt"), 1).as_deref(), Some("Added x.txt to Pocket (1)"));
        assert_eq!(pocket_added(&result(3, 0, "x.txt"), 5).as_deref(), Some("Added 3 items to Pocket (5)"));
        assert_eq!(pocket_added(&result(0, 2, ""), 5).as_deref(), Some("Already in Pocket"));
        assert_eq!(pocket_added(&result(2, 1, "x.txt"), 5).as_deref(), Some("Added 2 items to Pocket · 1 already there"));
        assert_eq!(pocket_added(&result(1, 3, "x.txt"), 5).as_deref(), Some("Added 1 item to Pocket · 3 already there"));
        assert_eq!(pocket_added(&result(0, 0, ""), 5), None);
    }

    #[test]
    fn pocket_and_favorites_banners() {
        assert_eq!(pocket_removed(1), "Removed 1 item from Pocket");
        assert_eq!(pocket_removed(4), "Removed 4 items from Pocket");
        assert_eq!(favorite_added("Downloads"), "Added Downloads to Favorites");
        assert_eq!(favorite_removed("share"), "Removed share from Favorites");
    }

    #[test]
    fn toast_in_english() {
        let one = ["q1.txt".to_owned()];
        let three = ["q1.txt", "q2.txt", "q3.txt"].map(str::to_owned);
        assert_eq!(pocket_toast(Lang::En, &one), ("Added 1 item to Tana's Pocket".into(), "q1.txt".into()));
        assert_eq!(pocket_toast(Lang::En, &three), ("Added 3 items to Tana's Pocket".into(), "q1.txt and 2 more".into()));
    }

    #[test]
    fn toast_in_japanese() {
        let one = ["q4.txt".to_owned()];
        let two = ["Tom and Jerry.txt", "q5.txt"].map(str::to_owned);
        assert_eq!(pocket_toast(Lang::Ja, &one), ("棚のポケットに入れました(1件)".into(), "q4.txt".into()));
        assert_eq!(pocket_toast(Lang::Ja, &two), ("棚のポケットに入れました(2件)".into(), "Tom and Jerry.txt ほか1件".into()));
    }
}
