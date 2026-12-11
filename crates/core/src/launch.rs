//! 起動引数から開くフォルダーを選ぶ.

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
    fn resolves_dot_dot_to_the_parent_directory() {
        let cwd = Path::new(CRATE_DIR);
        assert_eq!(
            folder_from_args(&[OsString::from("..")], cwd, |_| unreachable!()),
            Some(cwd.parent().unwrap().to_path_buf())
        );
    }
}
