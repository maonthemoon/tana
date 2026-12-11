//! パス欄に入力された文字を, ファイルやフォルダーのパスに整える.

use hikidashi_core::pathlike::{clean, detect, Pasted};
use std::ffi::OsString;

use crate::listing::{natural_cmp, Attributes};

pub fn normalize(input: &str, lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    normalize_candidates(input, lookup).into_iter().last()
}

pub fn normalize_candidates(input: &str, lookup: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let Some(input) = input.lines().find(|line| !line.trim().is_empty()) else {
        return Vec::new();
    };
    let exact = input.trim();
    let exact = if exact.len() >= 2 && exact.starts_with('"') && exact.ends_with('"') {
        &exact[1..exact.len() - 1]
    } else {
        exact
    };
    let exact = expand_vars(exact, &lookup).replace('/', "\\");
    let mut candidates = Vec::new();
    if !exact.is_empty() && !exact.contains('\0') {
        candidates.push(exact);
    }
    let cleaned = clean(input);
    // pathlikeのfile URLデコードには, %の後ろに16進数2桁があるものだけを渡す.
    if cleaned.starts_with("file://")
        && cleaned.split('%').skip(1).any(|tail| {
            !tail.as_bytes().get(..2).is_some_and(|pair| pair.iter().all(u8::is_ascii_hexdigit))
        })
    {
        return candidates;
    }
    // cleanが句読点として落とす末尾の . と .. は, パスの構成要素なら残す.
    let dotted = input.trim().trim_matches('"').trim();
    let tail = dotted.rsplit(['\\', '/']).next().unwrap_or_default();
    let path = if matches!(tail, "." | "..") && !dotted.contains("://") {
        dotted.to_owned()
    } else {
        match detect(input) {
            Some(Pasted::WinPath(path)) => path,
            Some(_) => return candidates,
            None if cleaned.contains("://") => return candidates,
            None => cleaned.to_owned(),
        }
    };
    let mut path = expand_vars(&path, &lookup).replace('/', "\\");
    if path.is_empty() || path.contains('\0') {
        return candidates;
    }
    if matches!(path.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic()) {
        path.push('\\');
    }
    if !candidates.contains(&path) {
        candidates.push(path);
    }
    candidates
}

// rustyfilesの rf-core/src/addrcmd.rs より. 未定義の変数は入力どおりに残す.
fn expand_vars(mut rest: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else { break };
        out.push_str(&rest[..start]);
        let name = &after[..end];
        match lookup(name).filter(|_| !name.is_empty()) {
            Some(value) => out.push_str(&value),
            None => out.push_str(&rest[start..start + end + 2]),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

// rustyfilesの rf-win/src/complete.rs より. 最後の区切りまでを列挙先に使う.
pub fn completion_parts(path: &str) -> (&str, &str) {
    let cut = path.rfind('\\').map_or(0, |index| index + 1);
    path.split_at(cut)
}

pub fn completion_names(
    prefix: &str,
    include_hidden: bool,
    entries: impl IntoIterator<Item = (OsString, Attributes)>,
) -> Vec<OsString> {
    let prefix = prefix.to_lowercase();
    let mut names: Vec<_> = entries
        .into_iter()
        .filter_map(|(name, attrs)| {
            if !attrs.directory || (!include_hidden && (attrs.hidden || attrs.system)) {
                return None;
            }
            let folded = name.to_string_lossy().to_lowercase();
            folded.starts_with(&prefix).then_some((folded, name))
        })
        .take(8)
        .collect();
    names.sort_by(|(a, _), (b, _)| natural_cmp(a, b));
    names.into_iter().map(|(_, name)| name).collect()
}

#[cfg(test)]
mod tests {
    use super::{normalize, normalize_candidates};

    #[test]
    fn converts_slashes_in_a_windows_path() {
        assert_eq!(normalize("C:/a/b", |_| None).as_deref(), Some(r"C:\a\b"));
    }

    #[test]
    fn removes_outer_whitespace_and_quotes() {
        assert_eq!(normalize("  \" C:/a folder/b \"  ", |_| None).as_deref(), Some(r"C:\a folder\b"));
    }

    #[test]
    fn expands_userprofile_before_converting_slashes() {
        let lookup = |name: &str| (name == "USERPROFILE").then(|| "C:/Users/test".into());
        assert_eq!(normalize("%USERPROFILE%/Downloads", lookup).as_deref(), Some(r"C:\Users\test\Downloads"));
    }

    #[test]
    fn prefers_the_unmodified_path_before_cleaned_punctuation() {
        let paths = normalize_candidates(r#"  "C:\work\資料(確定)"  "#, |_| None);
        assert_eq!(paths.first().map(String::as_str), Some(r"C:\work\資料(確定)"));
        assert!(paths.iter().any(|path| path == r"C:\work\資料(確定"));
    }
}
