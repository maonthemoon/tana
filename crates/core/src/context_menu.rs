//! 右クリックの設定と, メニューの項目を決める.

use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Config {
    context_menu: ContextMenu,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ContextMenu {
    windows: Vec<String>,
}

pub fn windows_items(text: Option<&str>) -> Result<Vec<String>, toml::de::Error> {
    let config: Config = toml::from_str(text.unwrap_or_default())?;
    Ok(config.context_menu.windows)
}

/// アクセスキーと, タブで区切られたキーの表示と, 末尾の省略記号を外す.
pub fn display_name(label: &str) -> String {
    let (name, _) = label.split_once('\t').unwrap_or((label, ""));
    let name = name.replace('&', "");
    let name = name.trim();
    name.strip_suffix('…')
        .or_else(|| name.strip_suffix("..."))
        .unwrap_or(name)
        .trim_end()
        .to_owned()
}

/// 最初に一致した設定の位置. 空の名前ではどの項目にも一致させない.
pub fn windows_item_priority(name: &str, prefixes: &[String]) -> Option<usize> {
    let name = name.to_lowercase();
    prefixes.iter().position(|prefix| {
        let prefix = prefix.trim();
        !prefix.is_empty() && name.starts_with(&prefix.to_lowercase())
    })
}

#[derive(Clone, Copy)]
pub enum Target {
    File,
    Folder,
    Multiple,
    Background,
}

#[derive(Clone, Copy)]
pub enum Action {
    Open,
    OpenNewWindow,
    Copy,
    Cut,
    CopyPath,
    Rename,
    Delete,
    Paste,
    NewFolder,
}

impl Action {
    pub fn label(self) -> &'static str {
        self.text().0
    }

    pub fn text(self) -> (&'static str, &'static str) {
        match self {
            Self::Open => ("Open", "Enter"),
            Self::OpenNewWindow => ("Open in new window", ""),
            Self::Copy => ("Copy", "Ctrl+C"),
            Self::Cut => ("Cut", "Ctrl+X"),
            Self::CopyPath => ("Copy path", "Ctrl+Shift+C"),
            Self::Rename => ("Rename", "F2"),
            Self::Delete => ("Delete", "Del"),
            Self::Paste => ("Paste", "Ctrl+V"),
            Self::NewFolder => ("New folder", "Ctrl+Shift+N"),
        }
    }
}

pub fn own_items(target: Target) -> &'static [Action] {
    use Action::*;
    match target {
        Target::File => &[Open, Copy, Cut, CopyPath, Rename, Delete],
        Target::Folder => &[Open, OpenNewWindow, Copy, Cut, CopyPath, Rename, Delete],
        Target::Multiple => &[Copy, Cut, CopyPath, Delete],
        Target::Background => &[Paste, NewFolder],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_empty_allowlist() {
        for input in [None, Some(""), Some("[context_menu]"), Some("[context_menu]\nwindows = []")] {
            assert!(windows_items(input).unwrap().is_empty());
        }
    }

    #[test]
    fn malformed_allowlist() {
        for input in ["[context_menu\nwindows = []", "[context_menu]\nwindows = 'Edit'", "[context_menu]\nwindows = [1]"] {
            assert!(windows_items(Some(input)).is_err(), "{input}");
        }
    }

    #[test]
    fn reads_names_in_config_order() {
        let input = "[general]\nother = true\n[context_menu]\nwindows = [\n 'Open with', # comment\n 'Edit',\n]";
        assert_eq!(windows_items(Some(input)).unwrap(), ["Open with", "Edit"]);
    }

    #[test]
    fn cleans_windows_labels() {
        assert_eq!(display_name("  Open &with…\tCtrl+O"), "Open with");
        assert_eq!(display_name("&Edit ... "), "Edit");
        assert_eq!(display_name("Convert... to PDF"), "Convert... to PDF");
    }

    #[test]
    fn matches_at_the_start_ignoring_case_in_config_order() {
        let prefixes = [" ", " edit with ", "EDIT", "Open With"].map(str::to_owned);
        assert_eq!(windows_item_priority(&display_name("&Edit With Paint..."), &prefixes), Some(1));
        assert_eq!(windows_item_priority("edit", &prefixes), Some(2));
        assert_eq!(windows_item_priority("Open with Notepad", &prefixes), Some(3));
        assert_eq!(windows_item_priority("Quick Edit", &prefixes), None);
    }

    #[test]
    fn own_items_follow_each_target_order() {
        let labels = |target| own_items(target).iter().map(|item| item.label()).collect::<Vec<_>>();
        assert_eq!(labels(Target::File), ["Open", "Copy", "Cut", "Copy path", "Rename", "Delete"]);
        assert_eq!(labels(Target::Folder), ["Open", "Open in new window", "Copy", "Cut", "Copy path", "Rename", "Delete"]);
        assert_eq!(labels(Target::Multiple), ["Copy", "Cut", "Copy path", "Delete"]);
        assert_eq!(labels(Target::Background), ["Paste", "New folder"]);
    }
}
