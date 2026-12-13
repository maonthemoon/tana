//! 設定の画面, トレイのメニュー, hikidashiから入れたときの知らせの日本語(F76, F104).
//! 棚の窓の文言は英語のまま(F39).
//! hikidashiの`crates/app/src/win/i18n.rs`と同じく, 英語の文を鍵にして日本語を引く. 表にない文は英語のまま出す.
//! `{}`を含む鍵は形で合わせ, 日本語の`{0}`, `{1}`に中身を入れる.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::config::Language;

/// 画面に出す言語.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Lang {
    En,
    Ja,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ja => "ja",
        }
    }
}

impl Language {
    /// `Auto`は, 呼び出し側が渡すWindowsの表示言語の名前(`ja-JP`など)が日本語なら日本語.
    pub fn resolve(self, windows_language: &str) -> Lang {
        match self {
            Self::En => Lang::En,
            Self::Ja => Lang::Ja,
            Self::Auto => {
                let primary = windows_language.trim().split(['-', '_']).next().unwrap_or_default();
                if primary.eq_ignore_ascii_case("ja") { Lang::Ja } else { Lang::En }
            }
        }
    }
}

/// 言語に合わせた文にする.
pub fn tr(lang: Lang, text: &str) -> String {
    if lang == Lang::En || text.is_empty() {
        return text.to_owned();
    }
    let (exact, patterns) = table();
    if let Some(ja) = exact.get(text) {
        return (*ja).to_owned();
    }
    for (en, ja) in patterns {
        if let Some(captures) = capture(en, text) {
            let mut out = (*ja).to_owned();
            for (index, captured) in captures.iter().enumerate() {
                out = out.replace(&format!("{{{index}}}"), captured);
            }
            return out;
        }
    }
    text.to_owned()
}

/// `{}`を含む形`en`に`text`が合えば, `{}`の中身を返す.
fn capture(en: &str, text: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = en.split("{}").collect();
    let mut rest = text.strip_prefix(parts[0])?;
    let mut captures = Vec::new();
    for (index, part) in parts.iter().enumerate().skip(1) {
        if index == parts.len() - 1 {
            let captured = rest.strip_suffix(part)?;
            if captured.is_empty() {
                return None;
            }
            captures.push(captured.to_owned());
        } else {
            let at = rest.find(part).filter(|&at| at > 0)?;
            captures.push(rest[..at].to_owned());
            rest = &rest[at + part.len()..];
        }
    }
    Some(captures)
}

type Table = (HashMap<&'static str, &'static str>, Vec<(&'static str, &'static str)>);

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut exact = HashMap::new();
        let mut patterns = Vec::new();
        for &(en, ja) in PAIRS {
            if en.contains("{}") {
                patterns.push((en, ja));
            } else {
                exact.insert(en, ja);
            }
        }
        (exact, patterns)
    })
}

const PAIRS: &[(&str, &str)] = &[
    // トレイのメニュー
    ("New window", "新しい窓"),
    ("Settings", "設定"),
    ("Manual", "マニュアル"),
    ("The manual was not found. The docs folder (docs\\manual.html) that comes with Tana.exe is needed.", "マニュアルが見つかりません. Tana.exeと一緒に配ったdocsフォルダー(docs\\manual.html)が要ります."),
    ("Exit", "終了"),
    // 設定の画面
    ("Tana settings", "棚の設定"),
    ("General", "全般"),
    ("Favorites", "お気に入り"),
    ("Right-click", "右クリック"),
    ("Box", "Box"),
    ("Theme", "テーマ"),
    ("Same as Windows", "Windowsに合わせる"),
    ("Light", "ライト"),
    ("Dark", "ダーク"),
    ("Language", "言語"),
    ("Settings window and tray menu", "設定の画面とトレイのメニュー"),
    ("English", "English"),
    ("日本語", "日本語"),
    ("Start with Windows", "Windowsの起動時に始める"),
    ("Open config file", "設定ファイルを開く"),
    ("Close", "閉じる"),
    ("Applied", "反映しました"),
    ("Add…", "追加…"),
    ("Browse…", "参照…"),
    ("Cancel", "キャンセル"),
    ("Add", "追加"),
    ("Remove", "外す"),
    ("Tana", "棚"),
    ("Alt+↑/↓ to reorder", "Alt+↑/↓で並べ替え"),
    ("No favorites yet. Press Ctrl+D to add this folder.", "お気に入りはまだない. 棚の窓でCtrl+Dを押すと今のフォルダーを足せる."),
    ("Remove {} from Favorites?", "{0}をお気に入りから外す?"),
    ("The folder itself is not deleted.", "フォルダー自体は消えない."),
    ("Windows items to show under Tana's own items.", "棚の項目の下に出すWindowsの項目."),
    ("Remove {} from the right-click menu?", "{0}を右クリックのメニューから外す?"),
    ("Tana stops showing this item. Windows keeps it.", "棚のメニューに出さなくなるだけで, Windowsの項目は残る."),
    ("Add Windows items", "Windowsの項目を足す"),
    ("Pick a sample file. Its right-click items are listed below.", "見本のファイルを選ぶと, その右クリックの項目を下に並べる."),
    ("Sample file", "見本のファイル"),
    ("added", "追加済み"),
    ("Loading…", "読み込み中…"),
    ("Couldn't read the right-click menu of this file.", "このファイルの右クリックのメニューを読めなかった."),
    ("Box folder", "Boxのフォルダー"),
    ("Box Drive data folder", "Box Driveのデータのフォルダー"),
    ("Empty = found automatically", "空なら自動で見つける"),
    // hikidashiから入れたときの知らせの題. 下の行は名前に` and `を含むことがあるので`messages`で組む
    ("Added 1 item to Tana's Pocket", "棚のポケットに入れました(1件)"),
    ("Added {} items to Tana's Pocket", "棚のポケットに入れました({0}件)"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn japanese_comes_from_the_table() {
        assert_eq!(tr(Lang::Ja, "Settings"), "設定");
        assert_eq!(tr(Lang::Ja, "Same as Windows"), "Windowsに合わせる");
        assert_eq!(tr(Lang::Ja, "Add…"), "追加…");
        assert_eq!(tr(Lang::Ja, "Remove Work from Favorites?"), "Workをお気に入りから外す?");
        assert_eq!(tr(Lang::Ja, "Remove Open with from the right-click menu?"), "Open withを右クリックのメニューから外す?");
    }

    #[test]
    fn text_not_in_the_table_stays_english() {
        assert_eq!(tr(Lang::Ja, "Something new"), "Something new");
        assert_eq!(tr(Lang::Ja, "Remove  from Favorites?"), "Remove  from Favorites?");
        assert_eq!(tr(Lang::Ja, ""), "");
        assert_eq!(tr(Lang::En, "Settings"), "Settings");
    }

    #[test]
    fn every_pattern_key_has_its_placeholders_in_japanese() {
        let (_, patterns) = table();
        for (en, ja) in patterns {
            for index in 0..en.matches("{}").count() {
                assert!(ja.contains(&format!("{{{index}}}")), "{en}");
            }
        }
    }

    #[test]
    fn language_setting_decides_the_language() {
        assert_eq!(Language::En.resolve("ja-JP"), Lang::En);
        assert_eq!(Language::Ja.resolve("en-US"), Lang::Ja);
        assert_eq!(Language::Auto.resolve("ja-JP"), Lang::Ja);
        assert_eq!(Language::Auto.resolve("ja"), Lang::Ja);
        assert_eq!(Language::Auto.resolve("en-US"), Lang::En);
        assert_eq!(Language::Auto.resolve("jam-JM"), Lang::En);
        assert_eq!(Language::Auto.resolve(""), Lang::En);
    }
}
