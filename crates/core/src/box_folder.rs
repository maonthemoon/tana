//! Box Driveの根の判定と, 索引からの一覧作成.

use crate::address::normalize_candidates;
use crate::listing::{Attributes, Entry};
use hikidashi_core::boxdrive::{self, Connection};
use hikidashi_core::files::Excludes;
use std::path::{Path, PathBuf};

pub fn root_from_data(
    has_data_dir: bool,
    root_file: Option<&[u8]>,
    profile: Option<&Path>,
    lookup: impl Fn(&str) -> Option<String>,
) -> Option<PathBuf> {
    if let Some(bytes) = root_file {
        // hikidashiの sync_root_from_data と同様に, UTF-8とUTF-16 LEの両方を読む.
        let text = match bytes.strip_prefix(&[0xff, 0xfe]) {
            Some(utf16) => {
                let units: Vec<_> = utf16
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .collect();
                String::from_utf16_lossy(&units)
            }
            None => String::from_utf8_lossy(bytes).into_owned(),
        };
        let path = text.trim_start_matches('\u{feff}').lines().find_map(|line| {
            normalize_candidates(line, &lookup).into_iter().next()
        });
        if let Some(path) = path {
            return Some(path.into());
        }
    }
    profile.filter(|_| has_data_dir).map(|path| path.join("Box"))
}

fn normalized(path: &Path) -> String {
    let path = path.to_string_lossy().replace('/', "\\").to_lowercase();
    let path = path.trim_end_matches('\\');
    if let Some(unc) = path.strip_prefix(r"\\?\unc\") {
        format!(r"\\{unc}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
    }
}

fn relative_key<'a>(root: &str, path: &'a str) -> Option<&'a str> {
    let tail = path.strip_prefix(root)?;
    if tail.is_empty() {
        Some(tail)
    } else {
        tail.strip_prefix('\\')
    }
}

/// 根とその子だけが合う. フォルダーが存在するかは問い合わせない.
pub fn contains(root: &Path, path: &Path) -> bool {
    relative_key(&normalized(root), &normalized(path)).is_some()
}

pub fn read_snapshot(snapshot: &Path, root: &Path, folder: &Path) -> Result<Vec<Entry>, String> {
    let path = normalized(folder);
    let root_key = normalized(root);
    let Some(relative) = relative_key(&root_key, &path) else {
        return Ok(Vec::new());
    };
    let conn = Connection::open(snapshot).map_err(|error| format!("open sync.db: {error}"))?;
    let table = boxdrive::read_index(&conn, &root.to_string_lossy(), &Excludes::new(&[]), &[])?.table;
    let ids = 1..table.len() as u32;
    let mut parent = 0;
    for component in relative.split('\\').filter(|component| !component.is_empty()) {
        let Some(directory) = ids.clone().find(|&id| {
            table.parent(id) == Some(parent)
                && table.is_dir(id)
                && table.name(id).to_lowercase() == component
        }) else {
            return Ok(Vec::new());
        };
        parent = directory;
    }
    Ok(ids
        .filter(|&id| table.parent(id) == Some(parent))
        .map(|id| Entry {
            name: table.name(id).into(),
            size: 0,
            modified: None,
            attributes: Attributes { directory: table.is_dir(id), ..Attributes::default() },
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_the_root_file_and_reads_utf16() {
        let mut root_file = vec![0xff, 0xfe];
        root_file.extend("\r\n\"D:\\共有\\Box\"\r\n".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(
            root_from_data(true, Some(&root_file), Some(Path::new("profile")), |_| None),
            Some(PathBuf::from(r"D:\共有\Box")),
        );
    }

    #[test]
    fn reads_a_utf8_root_with_an_environment_variable() {
        let lookup = |name: &str| (name == "USERPROFILE").then(|| r"C:\Users\user".into());
        assert_eq!(
            root_from_data(true, Some(b"\xef\xbb\xbf%USERPROFILE%\\Box\r\n"), None, lookup),
            Some(PathBuf::from(r"C:\Users\user\Box")),
        );
    }

    #[test]
    fn falls_back_to_the_profile_when_the_root_file_has_no_path() {
        let profile = Path::new(r"C:\Users\user");
        for root_file in [None, Some(&b"\r\n  \r\n"[..])] {
            assert_eq!(
                root_from_data(true, root_file, Some(profile), |_| None),
                Some(profile.join("Box")),
            );
        }
        assert_eq!(root_from_data(false, None, Some(profile), |_| None), None);
        assert_eq!(root_from_data(true, None, None, |_| None), None);
    }

    #[test]
    fn matches_a_whole_box_path_prefix_without_case_sensitivity() {
        let root = Path::new(r"C:\Users\user\Böx\");
        assert!(contains(root, Path::new(r"c:\users\USER\BÖX")));
        assert!(contains(root, Path::new(r"\\?\C:\Users\user\Böx\共有\folder")));
        assert!(!contains(root, Path::new(r"C:\Users\user\Böx backup\folder")));
        assert!(!contains(root, Path::new(r"C:\Users\user")));
    }
}
