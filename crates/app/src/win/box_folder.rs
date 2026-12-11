//! Box Driveの根の確認と, ローカルの索引の読み取り.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;
use tana_core::{box_folder, listing::Entry};

#[derive(Default, Clone)]
struct Overrides {
    folder: Option<PathBuf>,
    data: Option<PathBuf>,
}

static OVERRIDES: RwLock<Overrides> = RwLock::new(Overrides { folder: None, data: None });

/// 設定を読み書きした後に更新し, フォルダーを調べる各スレッドから同じ値を使う.
pub fn configure(folder: &str, data_folder: &str) {
    let overrides = Overrides { folder: configured_path(folder), data: configured_path(data_folder) };
    *OVERRIDES.write().unwrap_or_else(|error| error.into_inner()) = overrides;
}

fn configured_path(value: &str) -> Option<PathBuf> {
    tana_core::address::normalize_candidates(value, |name| std::env::var(name).ok())
        .into_iter().next().map(PathBuf::from)
}

fn default_data() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Box\Box\data"))
}

fn automatic_root(data: &Path) -> Option<PathBuf> {
    let has_data_dir = data.is_dir();
    let root_file = has_data_dir.then(|| find_shallow(data, "sync_root_folder.txt", 2))
        .flatten().and_then(|path| fs::read(path).ok());
    let profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
    box_folder::root_from_data(
        has_data_dir, root_file.as_deref(), profile.as_deref(), |name| std::env::var(name).ok(),
    )
}

/// 設定の欄が空のときに薄い字で出す場所. ディスクを調べるので裏のスレッドで呼ぶ.
pub fn cues(data_folder: &str) -> [String; 2] {
    let default = default_data();
    let root = configured_path(data_folder).or_else(|| default.clone()).as_deref().and_then(automatic_root);
    [root, default].map(|path| path.map(|path| path.to_string_lossy().into_owned()).unwrap_or_default())
}

#[derive(Clone)]
pub struct BoxDrive {
    data: Option<PathBuf>,
    root: PathBuf,
}

impl BoxDrive {
    pub fn discover() -> Option<Self> {
        let overrides = OVERRIDES.read().unwrap_or_else(|error| error.into_inner()).clone();
        let data = overrides.data.or_else(default_data);
        let root = overrides.folder.or_else(|| data.as_deref().and_then(automatic_root))?;
        Some(Self { data, root })
    }

    pub fn contains(&self, path: &Path) -> bool {
        box_folder::contains(&self.root, path)
    }

    pub fn is_online(&self) -> bool {
        fs::read_dir(&self.root)
            .ok()
            .and_then(|mut entries| entries.next())
            .is_some_and(|entry| entry.is_ok())
    }

    pub fn index_entries(&self, folder: &Path) -> Result<Vec<Entry>, String> {
        let db = self.data.as_deref().and_then(|data| find_shallow(data, "sync.db", 2))
            .ok_or("sync.db not found")?;
        let snapshot = Snapshot::create().map_err(|error| format!("temp: {error}"))?;
        let copy = snapshot.0.join("sync.db");
        fs::copy(&db, &copy).map_err(|error| format!("copy sync.db: {error}"))?;
        let mut wal = db.into_os_string();
        wal.push("-wal");
        // Box Driveが書いたWALも写し, SQLiteに写しの上で取り込ませる.
        match fs::copy(PathBuf::from(wal), snapshot.0.join("sync.db-wal")) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("copy sync.db-wal: {error}")),
        }
        box_folder::read_snapshot(&copy, &self.root, folder)
    }
}

// hikidashiの find_shallow と同じ深さでBox Driveの設定と索引を探す.
fn find_shallow(dir: &Path, name: &str, depth: usize) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    if depth == 0 {
        return None;
    }
    fs::read_dir(dir).ok()?.flatten()
        .filter(|entry| entry.file_type().is_ok_and(|file_type| file_type.is_dir()))
        .find_map(|entry| find_shallow(&entry.path(), name, depth - 1))
}

struct Snapshot(PathBuf);

impl Snapshot {
    fn create() -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("Tana-box-{}-{number}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
