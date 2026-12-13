//! マニュアル(`docs\manual.html`)の場所. hikidashiと同じく, 配った`docs`だけを開き, Webは見にいかない(F109).

use std::path::{Path, PathBuf};

/// `dir`にexeがあるときのマニュアルの候補. exeの隣の`docs`, リポジトリではexe(`bin`か`out`)の1つ上の`docs`の順.
pub fn candidates(dir: &Path) -> Vec<PathBuf> {
    hikidashi_core::manual::near(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_beside_the_exe_and_one_folder_up() {
        let found = candidates(Path::new("/repo/bin"));
        assert_eq!(found, vec![PathBuf::from("/repo/bin/docs/manual.html"), PathBuf::from("/repo/docs/manual.html")]);
    }
}
