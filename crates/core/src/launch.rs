//! 起動引数から, 開くフォルダーと頼まれたこと(`--pocket`, `--settings`)を読む.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// 最初に見つかったフォルダーまたはファイルの親を返す. Noneなら既定のフォルダーを開く.
pub fn folder_from_args(
    args: &[OsString],
    cwd: &Path,
    ignored: impl FnMut(&OsStr),
) -> Option<PathBuf> {
    target_from_args(args, cwd, ignored).map(|target| target.folder)
}

pub struct LaunchTarget {
    pub folder: PathBuf,
    pub select: Option<OsString>,
}

pub fn target_from_args(
    args: &[OsString],
    cwd: &Path,
    ignored: impl FnMut(&OsStr),
) -> Option<LaunchTarget> {
    target_from_args_with(args, cwd, ignored, resolve)
}

pub fn target_from_args_with(
    args: &[OsString],
    cwd: &Path,
    mut ignored: impl FnMut(&OsStr),
    mut resolve: impl FnMut(&Path) -> Option<LaunchTarget>,
) -> Option<LaunchTarget> {
    let mut target = None;
    for arg in args {
        if target.is_none() && !arg.is_empty() && !arg.as_encoded_bytes().starts_with(b"-") {
            target = resolve(&cwd.join(arg));
            if target.is_some() {
                continue;
            }
        }
        ignored(arg);
    }
    target
}

/// 左にFavoritesの欄を出して始めるか(F72). 引数なしの起動だけ出す.
/// `Tana.exe <パス>`とhikidashiから開くとき(パスを渡す)は出さない. 空の引数は無いものとして扱う.
pub fn starts_with_favorites(args: &[OsString]) -> bool {
    args.iter().all(|arg| arg.is_empty())
}

/// 起動引数で頼まれたこと.
#[derive(Debug, Eq, PartialEq)]
pub enum Command {
    /// 窓を開く(今までどおり. 開く先は`target_from_args`で決める).
    Open,
    /// `--pocket <パス>...`: ポケットに入れる. 窓は開かない(F18).
    Pocket(Vec<PathBuf>),
    /// `--settings`: 設定の画面を開く. 窓は開かない.
    Settings,
}

/// `--pocket`の後の引数は, `-`で始まるものも含めて全部パスとして扱う.
/// 相対パスは起動したフォルダー(`cwd`)から解く.
pub fn command_from_args(args: &[OsString], cwd: &Path) -> Command {
    for (index, arg) in args.iter().enumerate() {
        if arg == "--pocket" {
            let paths = args[index + 1..]
                .iter()
                .filter(|path| !path.is_empty())
                .map(|path| normalize(&cwd.join(path)))
                .collect();
            return Command::Pocket(paths);
        }
        if arg == "--settings" {
            return Command::Settings;
        }
    }
    Command::Open
}

fn resolve(path: &Path) -> Option<LaunchTarget> {
    let metadata = path.metadata().ok()?;
    if metadata.is_dir() {
        Some(LaunchTarget { folder: normalize(path), select: None })
    } else if metadata.is_file() {
        Some(LaunchTarget {
            folder: normalize(path.parent()?),
            select: Some(path.file_name()?.to_os_string()),
        })
    } else {
        None
    }
}

fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !result.pop() && !result.has_root() {
                    result.push(component.as_os_str());
                }
            }
            _ => result.push(component.as_os_str()),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const CRATE_DIR: &str = env!("CARGO_MANIFEST_DIR");

    #[test]
    fn opens_the_folder_given_as_an_absolute_path() {
        let cwd = Path::new(CRATE_DIR);
        let folder = cwd.join("src");
        let args = [folder.clone().into_os_string()];
        assert_eq!(
            folder_from_args(&args, cwd, |_| unreachable!()),
            Some(folder)
        );
    }

    #[test]
    fn opens_the_parent_of_a_file_relative_to_the_launch_directory() {
        let cwd = Path::new(CRATE_DIR).parent().unwrap();
        let args = [Path::new("core").join("Cargo.toml").into_os_string()];
        assert_eq!(
            folder_from_args(&args, cwd, |_| unreachable!()),
            Some(PathBuf::from(CRATE_DIR))
        );
    }

    #[test]
    fn defaults_when_no_arguments_are_given() {
        assert_eq!(
            folder_from_args(&[], Path::new(CRATE_DIR), |_| unreachable!()),
            None
        );
    }

    #[test]
    fn reports_unknown_arguments_and_still_accepts_a_folder() {
        let cwd = Path::new(CRATE_DIR);
        let args = [OsString::from("--pocket"), OsString::from("src")];
        let mut ignored = Vec::new();
        let folder = folder_from_args(&args, cwd, |arg| ignored.push(arg.to_os_string()));
        assert_eq!(folder, Some(cwd.join("src")));
        assert_eq!(ignored, &args[..1]);
        assert_eq!(folder_from_args(&args[..1], cwd, |_| {}), None);
    }

    #[test]
    fn resolves_dot_to_the_current_directory() {
        let cwd = Path::new(CRATE_DIR);
        assert_eq!(
            folder_from_args(&[OsString::from(".")], cwd, |_| unreachable!()),
            Some(cwd.to_path_buf())
        );
    }

    #[test]
    fn pocket_takes_every_following_path() {
        let cwd = Path::new("/launch/here");
        let args = ["--pocket", "/data/q1.txt", "/data/q2.txt", "/data/sub"].map(OsString::from);
        let expected = ["/data/q1.txt", "/data/q2.txt", "/data/sub"].map(PathBuf::from);
        assert_eq!(command_from_args(&args, cwd), Command::Pocket(expected.into()));
    }

    #[test]
    fn pocket_resolves_relative_paths_from_the_launch_directory() {
        let cwd = Path::new("/launch/here");
        let args = ["--pocket", "a.txt", "./sub/b.txt", "../c.txt"].map(OsString::from);
        let expected = ["/launch/here/a.txt", "/launch/here/sub/b.txt", "/launch/c.txt"].map(PathBuf::from);
        assert_eq!(command_from_args(&args, cwd), Command::Pocket(expected.into()));
    }

    #[test]
    fn pocket_treats_names_starting_with_a_dash_as_paths() {
        let cwd = Path::new("/launch/here");
        let args = ["--pocket", "-notes.txt", "--settings", "--pocket"].map(OsString::from);
        let expected = ["/launch/here/-notes.txt", "/launch/here/--settings", "/launch/here/--pocket"].map(PathBuf::from);
        assert_eq!(command_from_args(&args, cwd), Command::Pocket(expected.into()));
        assert_eq!(command_from_args(&[OsString::from("--pocket")], cwd), Command::Pocket(Vec::new()));
    }

    #[test]
    fn settings_and_plain_launches() {
        let cwd = Path::new(CRATE_DIR);
        assert_eq!(command_from_args(&[OsString::from("--settings")], cwd), Command::Settings);
        assert_eq!(command_from_args(&[], cwd), Command::Open);
        assert_eq!(command_from_args(&[OsString::from("src"), OsString::from("--other")], cwd), Command::Open);
    }

    #[test]
    fn only_a_launch_without_arguments_starts_with_favorites() {
        assert!(starts_with_favorites(&[]));
        assert!(starts_with_favorites(&[OsString::new()]));
        assert!(!starts_with_favorites(&[OsString::from("C:\\Work")]));
        assert!(!starts_with_favorites(&[OsString::from("C:\\missing folder")]));
    }

    #[test]
    fn resolves_dot_dot_to_the_parent_directory() {
        let cwd = Path::new(CRATE_DIR);
        assert_eq!(
            folder_from_args(&[OsString::from("..")], cwd, |_| unreachable!()),
            Some(cwd.parent().unwrap().to_path_buf())
        );
    }
}
