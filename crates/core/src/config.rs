//! 設定ファイル(`%APPDATA%\Tana\config.toml`. F76)の読み書き.
//! 棚が書くときはファイル全体を書き直す. コメントは消えるが, 知らない表とキーは捨てずに書き戻す.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use toml::{Table, Value};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Theme {
    #[default]
    Auto,
    Light,
    Dark,
}

impl Theme {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
}

/// 設定の言語. `Auto`はWindowsの表示言語に合わせる.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Language {
    #[default]
    Auto,
    En,
    Ja,
}

impl Language {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::En => "en",
            Self::Ja => "ja",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "en" => Some(Self::En),
            "ja" => Some(Self::Ja),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    pub theme: Theme,
    pub language: Language,
    /// `[favorites] folders`. 足した順.
    pub favorites: Vec<String>,
    /// `[context_menu] windows`. 棚の項目の下に出すWindowsの項目の名前(前方一致).
    pub context_menu_windows: Vec<String>,
    /// `[box] folder`. 空なら自動(F52).
    pub box_folder: String,
    /// `[box] data_folder`. 空なら自動.
    pub box_data_folder: String,
    unknown: Unknown,
    /// ファイルはあるがTOMLとして読めなかった. このときは書き戻すと人の書いた中身が消えるので, `write_file`が拒む.
    unreadable: bool,
}

/// 棚が知らない表とキー. 書くときにそのまま戻す.
#[derive(Clone, Debug, Default, PartialEq)]
struct Unknown {
    root: Table,
    general: Table,
    favorites: Table,
    context_menu: Table,
    box_: Table,
}

/// 設定を読んだときの誤り. `key`はどの表のどのキーか(`general.theme`, 表そのものなら`general`).
/// TOMLとして読めないときは`None`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigError {
    key: Option<String>,
    message: String,
}

impl ConfigError {
    fn syntax(message: String) -> Self {
        Self { key: None, message }
    }

    fn at(key: String, message: String) -> Self {
        Self { key: Some(key), message }
    }

    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    /// TOMLとして読めなければエラーを返す.
    /// 知っているキーの値が誤っていれば, そのキーだけ既定にし, 理由を一覧で返す. ほかのキーと表はそのまま使う.
    pub fn parse(text: &str) -> Result<(Self, Vec<ConfigError>), ConfigError> {
        let mut root: Table = toml::from_str(text).map_err(|error| ConfigError::syntax(error.to_string()))?;
        let mut errors = Vec::new();
        let mut general = take_table(&mut root, "general", &mut errors);
        let mut favorites = take_table(&mut root, "favorites", &mut errors);
        let mut context_menu = take_table(&mut root, "context_menu", &mut errors);
        let mut box_ = take_table(&mut root, "box", &mut errors);

        let theme = take_string(&mut general, "general", "theme", &mut errors)
            .and_then(|text| {
                let theme = Theme::parse(&text);
                if theme.is_none() {
                    errors.push(ConfigError::at(
                        "general.theme".into(),
                        format!("general.theme must be \"auto\", \"light\" or \"dark\" (found \"{text}\")"),
                    ));
                }
                theme
            })
            .unwrap_or_default();
        let language = take_string(&mut general, "general", "language", &mut errors)
            .and_then(|text| {
                let language = Language::parse(&text);
                if language.is_none() {
                    errors.push(ConfigError::at(
                        "general.language".into(),
                        format!("general.language must be \"auto\", \"en\" or \"ja\" (found \"{text}\")"),
                    ));
                }
                language
            })
            .unwrap_or_default();
        let favorites_folders = take_strings(&mut favorites, "favorites", "folders", &mut errors);
        let context_menu_windows = take_strings(&mut context_menu, "context_menu", "windows", &mut errors);
        let box_folder = take_string(&mut box_, "box", "folder", &mut errors).unwrap_or_default();
        let box_data_folder = take_string(&mut box_, "box", "data_folder", &mut errors).unwrap_or_default();

        let config = Self {
            theme,
            language,
            favorites: dedup_favorites(favorites_folders),
            context_menu_windows,
            box_folder,
            box_data_folder,
            unknown: Unknown { root, general, favorites, context_menu, box_ },
            unreadable: false,
        };
        Ok((config, errors))
    }

    /// ファイルの中身から読む. ファイルがなければ`None`を渡す.
    /// TOMLとして読めなければ, 既定の設定に「読めなかった」印を付けて返す(`write_file`が書かない).
    /// 値の誤りは, そのキーだけ既定にして理由を返す.
    pub fn load(text: Option<&str>) -> (Self, Vec<ConfigError>) {
        match text.map(Self::parse) {
            None => (Self::default(), Vec::new()),
            Some(Ok(loaded)) => loaded,
            Some(Err(error)) => (Self { unreadable: true, ..Self::default() }, vec![error]),
        }
    }

    /// ファイルはあるがTOMLとして読めなかった. 書き戻すと人の書いた中身が消えるので, 書かない.
    pub fn is_unreadable(&self) -> bool {
        self.unreadable
    }

    /// 既に設定した前方一致に含まれる名前は飛ばし, 今回選んだ名前を選択順に足す.
    pub fn add_windows_items(&mut self, names: Vec<String>) -> Vec<String> {
        let mut added: Vec<String> = Vec::new();
        for name in names {
            if !name.trim().is_empty()
                && crate::context_menu::windows_item_priority(&name, &self.context_menu_windows).is_none()
                && !added.iter().any(|item| item == &name)
            {
                added.push(name);
            }
        }
        self.context_menu_windows.extend(added.iter().cloned());
        added
    }

    pub fn remove_windows_item(&mut self, name: &str) -> bool {
        let Some(index) = self.context_menu_windows.iter().position(|item| item == name) else {
            return false;
        };
        self.context_menu_windows.remove(index);
        true
    }

    pub fn move_windows_item(&mut self, name: &str, up: bool) -> bool {
        let Some(index) = self.context_menu_windows.iter().position(|item| item == name) else {
            return false;
        };
        let next = if up { index.checked_sub(1) } else { Some(index + 1) };
        let Some(next) = next.filter(|&next| next < self.context_menu_windows.len()) else {
            return false;
        };
        self.context_menu_windows.swap(index, next);
        true
    }

    /// ファイル全体の文字. 知らない表とキーも書き戻す.
    pub fn to_toml(&self) -> String {
        let unknown = &self.unknown;
        let mut parts = Vec::new();

        // 表の見出しより前に置く必要のある, 根のキー
        let plain: Table = unknown.root.iter().filter(|(_, value)| !value.is_table()).map(clone_entry).collect();
        if !plain.is_empty() {
            parts.push(to_string(&plain));
        }

        let mut general = Table::new();
        general.insert("theme".into(), self.theme.as_str().into());
        general.insert("language".into(), self.language.as_str().into());
        parts.push(section("general", general, &unknown.general));

        let mut favorites = Table::new();
        favorites.insert("folders".into(), strings(&self.favorites));
        parts.push(section("favorites", favorites, &unknown.favorites));

        let mut context_menu = Table::new();
        context_menu.insert("windows".into(), strings(&self.context_menu_windows));
        parts.push(section("context_menu", context_menu, &unknown.context_menu));

        let mut box_ = Table::new();
        box_.insert("folder".into(), self.box_folder.as_str().into());
        box_.insert("data_folder".into(), self.box_data_folder.as_str().into());
        parts.push(section("box", box_, &unknown.box_));

        let tables: Table = unknown.root.iter().filter(|(_, value)| value.is_table()).map(clone_entry).collect();
        if !tables.is_empty() {
            parts.push(to_string(&tables));
        }
        parts.iter().map(|part| part.trim_end()).collect::<Vec<_>>().join("\n\n") + "\n"
    }
}

/// 一時ファイルに書いてから置き換える. 途中で落ちても元のファイルが半端に残らない.
/// 読めなかったファイルから作った設定(`is_unreadable`)は書かずにエラーを返す.
pub fn write_file(path: &Path, config: &Config) -> io::Result<()> {
    if config.unreadable {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "config file could not be read; not overwriting it",
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut temporary = path.as_os_str().to_os_string();
    temporary.push(".tmp");
    fs::write(&temporary, config.to_toml())?;
    fs::rename(&temporary, path).inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

/// 2つ目の計画からの読み口. `[context_menu] windows`だけを返す.
/// TOMLとして読めないときと, `[context_menu]`か`windows`の値が誤っているときだけエラーにする.
/// ほかの表の誤りは右クリックの項目に関係しないので無視する.
pub fn windows_items(text: Option<&str>) -> Result<Vec<String>, ConfigError> {
    let (config, errors) = Config::parse(text.unwrap_or_default())?;
    match errors.into_iter().find(|error| matches!(error.key(), Some("context_menu" | "context_menu.windows"))) {
        Some(error) => Err(error),
        None => Ok(config.context_menu_windows),
    }
}

fn dedup_favorites(folders: Vec<String>) -> Vec<String> {
    crate::favorites::Favorites::new(folders).into_folders()
}

/// 表でなければ, その表を空(既定)にして理由を足す.
fn take_table(root: &mut Table, name: &str, errors: &mut Vec<ConfigError>) -> Table {
    match root.remove(name) {
        None => Table::new(),
        Some(Value::Table(table)) => table,
        Some(_) => {
            errors.push(ConfigError::at(name.into(), format!("{name} must be a table ([{name}])")));
            Table::new()
        }
    }
}

/// 文字でなければ`None`(既定)にして理由を足す.
fn take_string(table: &mut Table, section: &str, key: &str, errors: &mut Vec<ConfigError>) -> Option<String> {
    match table.remove(key) {
        None => None,
        Some(Value::String(text)) => Some(text),
        Some(_) => {
            errors.push(ConfigError::at(format!("{section}.{key}"), format!("{section}.{key} must be a string")));
            None
        }
    }
}

/// 文字の配列でなければ空(既定)にして理由を足す. 1つでも文字でない要素があれば一覧ごと既定にする.
fn take_strings(table: &mut Table, section: &str, key: &str, errors: &mut Vec<ConfigError>) -> Vec<String> {
    let strings = match table.remove(key) {
        None => return Vec::new(),
        Some(Value::Array(values)) => values
            .into_iter()
            .map(|value| match value {
                Value::String(text) => Some(text),
                _ => None,
            })
            .collect::<Option<Vec<_>>>(),
        Some(_) => None,
    };
    strings.unwrap_or_else(|| {
        errors.push(ConfigError::at(format!("{section}.{key}"), format!("{section}.{key} must be a list of strings")));
        Vec::new()
    })
}

fn clone_entry((key, value): (&String, &Value)) -> (String, Value) {
    (key.clone(), value.clone())
}

fn strings(items: &[String]) -> Value {
    Value::Array(items.iter().map(|item| item.as_str().into()).collect())
}

fn section(name: &str, mut known: Table, unknown: &Table) -> String {
    for (key, value) in unknown {
        known.entry(key.clone()).or_insert_with(|| value.clone());
    }
    let mut document = Table::new();
    document.insert(name.into(), Value::Table(known));
    to_string(&document)
}

fn to_string(table: &Table) -> String {
    toml::to_string(table).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = r#"
[general]
theme = "dark"     # auto / light / dark
language = "ja"

[favorites]
folders = ['C:\Users\you\Downloads', 'C:\Users\you\Box\共有\定例']

[context_menu]
windows = ["Sensitivity", "PicoConvert"]

[box]
folder = 'D:\Box'
data_folder = ""
"#;

    /// 誤りのないファイルとして読む.
    fn ok(text: &str) -> Config {
        let (config, errors) = Config::parse(text).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        config
    }

    #[test]
    fn missing_empty_and_partial_files_use_defaults() {
        let (config, errors) = Config::load(None);
        assert_eq!((config.theme, config.language), (Theme::Auto, Language::Auto));
        assert!(errors.is_empty() && !config.is_unreadable());
        for text in ["", "[general]\n", "[favorites]\nfolders = []\n"] {
            let (config, errors) = Config::load(Some(text));
            assert!(errors.is_empty(), "{text}");
            assert_eq!(config, Config::default(), "{text}");
        }
        let (config, errors) = Config::load(Some("[box]\nfolder = 'E:\\Box'\n"));
        assert!(errors.is_empty());
        assert_eq!(config.box_folder, "E:\\Box");
        assert_eq!((config.theme, config.language, config.box_data_folder.as_str()), (Theme::Auto, Language::Auto, ""));
        assert!(config.favorites.is_empty() && config.context_menu_windows.is_empty());
    }

    #[test]
    fn reads_every_table() {
        let config = ok(FULL);
        assert_eq!(config.theme, Theme::Dark);
        assert_eq!(config.language, Language::Ja);
        assert_eq!(config.favorites, ["C:\\Users\\you\\Downloads", "C:\\Users\\you\\Box\\共有\\定例"]);
        assert_eq!(config.context_menu_windows, ["Sensitivity", "PicoConvert"]);
        assert_eq!((config.box_folder.as_str(), config.box_data_folder.as_str()), ("D:\\Box", ""));
    }

    #[test]
    fn unreadable_files_fall_back_to_defaults_and_are_not_overwritten() {
        let (config, errors) = Config::load(Some("[general\ntheme = \"dark\"\n[favorites]\nfolders = ['C:\\a']"));
        assert!(config.is_unreadable());
        assert_eq!((config.theme, config.favorites.len()), (Theme::Auto, 0));
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].key(), None);
        assert!(!errors[0].to_string().is_empty());

        let folder = std::env::temp_dir().join(format!("tana-config-unreadable-{}", std::process::id()));
        let path = folder.join("config.toml");
        fs::create_dir_all(&folder).unwrap();
        fs::write(&path, "[general\n").unwrap();
        assert!(write_file(&path, &config).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "[general\n");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_wrong_value_resets_only_that_key() {
        let cases: [(&str, &str); 7] = [
            ("[general]\ntheme = \"blue\"\nlanguage = \"ja\"", "general.theme"),
            ("[general]\nlanguage = 1\ntheme = \"dark\"", "general.language"),
            ("[favorites]\nfolders = 'C:\\a'", "favorites.folders"),
            ("[favorites]\nfolders = ['C:\\a', 2]", "favorites.folders"),
            ("general = 1", "general"),
            ("[box]\nfolder = []\ndata_folder = 'D:\\data'", "box.folder"),
            ("[context_menu]\nwindows = [1]", "context_menu.windows"),
        ];
        for (text, key) in cases {
            let (config, errors) = Config::load(Some(text));
            assert!(!config.is_unreadable(), "{text}");
            assert_eq!(errors.len(), 1, "{text}");
            assert_eq!(errors[0].key(), Some(key), "{text}");
            assert!(errors[0].to_string().contains(key), "{text}");
        }
        let (config, _) = Config::load(Some("[general]\ntheme = \"blue\"\nlanguage = \"ja\""));
        assert_eq!((config.theme, config.language), (Theme::Auto, Language::Ja));
        let (config, _) = Config::load(Some("[box]\nfolder = []\ndata_folder = 'D:\\data'"));
        assert_eq!((config.box_folder.as_str(), config.box_data_folder.as_str()), ("", "D:\\data"));
    }

    #[test]
    fn a_wrong_theme_keeps_favorites_and_context_menu() {
        let text = FULL.replace("theme = \"dark\"", "theme = \"blue\"");
        let (config, errors) = Config::load(Some(&text));
        assert_eq!(errors.len(), 1);
        assert_eq!(config.theme, Theme::Auto);
        assert_eq!(config.language, Language::Ja);
        assert_eq!(config.favorites, ["C:\\Users\\you\\Downloads", "C:\\Users\\you\\Box\\共有\\定例"]);
        assert_eq!(config.context_menu_windows, ["Sensitivity", "PicoConvert"]);
        assert_eq!(config.box_folder, "D:\\Box");
        assert_eq!(windows_items(Some(&text)).unwrap(), ["Sensitivity", "PicoConvert"]);
    }

    #[test]
    fn a_wrong_box_folder_keeps_the_rest() {
        let text = FULL.replace("folder = 'D:\\Box'", "folder = []");
        let (config, errors) = Config::load(Some(&text));
        assert_eq!(errors.iter().filter_map(ConfigError::key).collect::<Vec<_>>(), ["box.folder"]);
        assert_eq!((config.theme, config.language), (Theme::Dark, Language::Ja));
        assert_eq!(config.favorites.len(), 2);
        assert_eq!(config.context_menu_windows, ["Sensitivity", "PicoConvert"]);
        assert_eq!(config.box_folder, "");
        // 値の誤りでは書いてよい. 誤ったキーは既定で書き直され, ほかは残る.
        let (written, errors) = Config::parse(&config.to_toml()).unwrap();
        assert!(errors.is_empty());
        assert_eq!(written, config);
    }

    #[test]
    fn writing_and_reading_back_keeps_the_settings() {
        let mut config = ok(FULL);
        config.theme = Theme::Light;
        config.favorites.push("\\\\server\\share's".into());
        config.box_data_folder = "C:\\Box data \"x\"".into();
        let written = config.to_toml();
        assert_eq!(ok(&written), config);
        assert!(!written.contains("# auto"), "comments are not kept");
    }

    #[test]
    fn defaults_are_written_in_full() {
        let written = Config::default().to_toml();
        let root: Table = toml::from_str(&written).unwrap();
        assert_eq!(root["general"]["theme"].as_str(), Some("auto"));
        assert_eq!(root["general"]["language"].as_str(), Some("auto"));
        assert_eq!(root["favorites"]["folders"].as_array().map(Vec::len), Some(0));
        assert_eq!(root["context_menu"]["windows"].as_array().map(Vec::len), Some(0));
        assert_eq!(root["box"]["folder"].as_str(), Some(""));
        assert_eq!(root["box"]["data_folder"].as_str(), Some(""));
    }

    #[test]
    fn unknown_tables_and_keys_are_written_back() {
        let text = "top = 1\n[general]\ntheme = 'auto'\nfont = 'Meiryo'\n[favorites]\nfolders = []\nnote = { a = 1 }\n[later]\nx = [1, 2]\n[later.inner]\ny = true\n[[plugins]]\nname = 'a'\n[[plugins]]\nname = 'b'\n";
        let mut config = ok(text);
        config.favorites.push("C:\\a".into());
        let written = config.to_toml();
        let root: Table = toml::from_str(&written).unwrap();
        assert_eq!(root["top"].as_integer(), Some(1));
        assert_eq!(root["general"]["font"].as_str(), Some("Meiryo"));
        assert_eq!(root["favorites"]["note"]["a"].as_integer(), Some(1));
        assert_eq!(root["later"]["x"].as_array().map(Vec::len), Some(2));
        assert_eq!(root["later"]["inner"]["y"].as_bool(), Some(true));
        assert_eq!(root["plugins"].as_array().map(Vec::len), Some(2));
        assert_eq!(ok(&written), config);
    }

    #[test]
    fn duplicate_favorites_in_the_file_are_read_once() {
        let config = ok("[favorites]\nfolders = ['C:\\A', 'c:\\a\\', 'C:\\B']");
        assert_eq!(config.favorites, ["C:\\A", "C:\\B"]);
    }

    #[test]
    fn editing_windows_items_preserves_selected_names_and_configured_order() {
        let mut config = ok("[context_menu]\nwindows = ['Sensitivity', 'Share']");
        assert_eq!(
            config.add_windows_items(vec![
                "sensitivity label".into(), "Open".into(), "Open with".into(), "Open with".into(),
            ]),
            ["Open", "Open with"],
        );
        assert!(config.move_windows_item("Open with", true));
        assert!(!config.move_windows_item("Sensitivity", true));
        assert!(config.remove_windows_item("Share"));
        assert_eq!(ok(&config.to_toml()).context_menu_windows, ["Sensitivity", "Open with", "Open"]);
    }

    #[test]
    fn writes_through_a_temporary_file() {
        let folder = std::env::temp_dir().join(format!("tana-config-{}", std::process::id()));
        let path = folder.join("Tana").join("config.toml");
        let mut config = ok(FULL);
        write_file(&path, &config).unwrap();
        config.language = Language::En;
        write_file(&path, &config).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(ok(&text), config);
        assert!(!path.with_extension("toml.tmp").exists());
        fs::remove_dir_all(&folder).unwrap();
    }
}
