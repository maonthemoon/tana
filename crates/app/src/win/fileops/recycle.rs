//! ごみ箱へ移して, 棚の元に戻す操作に必要なパスを受け取る.
//! rustyfilesの fileops.rs と recycle.rs (MIT) をもとにした実装.

use super::super::{diag, util::wide_os};
use super::native::{drive_root, error_text, is_remote, rename};
use std::collections::HashSet;
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tana_core::fileops::PathPair;
use windows::core::{implement, Ref, HRESULT, PCWSTR};
use windows::Win32::Foundation::{E_ABORT, E_FAIL};
use windows::Win32::UI::WindowsAndMessaging::GetShellWindow;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
    IShellItem, SHCreateItemFromParsingName, SHQueryRecycleBinW, COPYENGINE_E_RECYCLE_BIN_NOT_FOUND,
    FOFX_ADDUNDORECORD, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOERRORUI, FOF_NO_CONNECTED_ELEMENTS, FOF_SILENT,
    SHQUERYRBINFO, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};

const NO_RECYCLE_BIN: &str = "No Recycle Bin on this drive";

#[derive(Debug, Default)]
pub(crate) struct RecycleResult {
    pub id: usize,
    pub moved: Vec<PathPair>,
    pub failures: Vec<(PathBuf, String)>,
    pub no_recycle_bin: bool,
}

/// 完了通知も裏のスレッドで行う. 窓への通知は呼び出し側で行う.
pub(crate) fn start(
    paths: Vec<PathBuf>,
    folder: PathBuf,
    finish: impl FnOnce(RecycleResult) + Send + 'static,
) -> std::io::Result<usize> {
    let id = super::next_id();
    std::thread::Builder::new()
        .name("tana-recycle-sta".into())
        .spawn(move || finish(recycle(id, &paths, &folder)))?;
    Ok(id)
}

pub(super) fn recycle(id: usize, paths: &[PathBuf], folder: &Path) -> RecycleResult {
    let mut result = RecycleResult { id, ..RecycleResult::default() };
    if let Err(code) = recycle_on_sta(paths, &mut result) {
        result.failures.extend(paths.iter().map(|path| (path.clone(), error_text(path, code))));
    }
    if result.no_recycle_bin {
        diag::log(&format!("recycle: no recycle bin {}", folder.display()));
    }
    diag::log(&format!(
        "recycle: {} items ok={} failed={}",
        paths.len(), result.moved.len(), result.failures.len(),
    ));
    result
}

struct Apartment;

impl Apartment {
    fn enter() -> Result<Self, HRESULT> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
            .ok()
            .map_err(|error| error.code())?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn recycle_on_sta(paths: &[PathBuf], result: &mut RecycleResult) -> Result<(), HRESULT> {
    if paths.is_empty() {
        return Ok(());
    }
    let _apartment = Apartment::enter()?;
    let mut parents = HashSet::new();
    let mut roots = HashSet::new();
    for path in paths {
        let parent = path.parent().unwrap_or(path);
        let can_recycle = if under_recycle_bin(path) || is_remote(parent) {
            false
        } else if parents.insert(parent) {
            drive_root(parent).is_ok_and(|root| !roots.insert(root.clone()) || has_bin(&root))
        } else {
            true
        };
        if !can_recycle {
            // 1件でもごみ箱へ移せない場所があれば, どの項目もシェルに渡さない.
            result.no_recycle_bin = true;
            result.failures.extend(paths.iter().map(|path| (path.clone(), NO_RECYCLE_BIN.into())));
            return Ok(());
        }
    }

    // rustyfilesのengine_guardと同様に, シェルがないときは処理を開始しない.
    if unsafe { GetShellWindow() }.is_invalid() {
        result.failures.extend(paths.iter().map(|path| {
            (path.clone(), "Recycle Bin requires Windows Explorer".into())
        }));
        return Ok(());
    }

    let operation: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
        .map_err(|error| error.code())?;
    // 確認に自動で同意するフラグは使わない. ごみ箱へ移せない項目は失敗として扱う.
    let flags = FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOFX_ADDUNDORECORD
        | FOF_SILENT | FOF_NOERRORUI | FOF_NO_CONNECTED_ELEMENTS;
    unsafe { operation.SetOperationFlags(flags) }.map_err(|error| error.code())?;
    let mut queued = Vec::with_capacity(paths.len());
    for path in paths {
        let outcome = Arc::new(Mutex::new(None));
        let sink: IFileOperationProgressSink = RecycleSink { outcome: outcome.clone() }.into();
        let name = wide_os(path.as_os_str());
        let queue = unsafe {
            SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(name.as_ptr()), None)
                .and_then(|item| operation.DeleteItem(&item, &sink))
        };
        match queue {
            Ok(()) => queued.push((path, outcome)),
            Err(error) => result.failures.push((path.clone(), error_text(path, error.code()))),
        }
    }
    if queued.is_empty() {
        return Ok(());
    }
    let fallback = match unsafe { operation.PerformOperations() } {
        Err(error) => error.code(),
        Ok(()) => match unsafe { operation.GetAnyOperationsAborted() } {
            Ok(aborted) if aborted.as_bool() => E_ABORT,
            Ok(_) => E_FAIL,
            Err(error) => error.code(),
        },
    };
    for (path, outcome) in queued {
        match outcome.lock().unwrap().take().unwrap_or(Err(fallback)) {
            Ok(bin) => result.moved.push(PathPair {
                source: path.as_os_str().to_owned(),
                destination: bin.into_os_string(),
            }),
            Err(COPYENGINE_E_RECYCLE_BIN_NOT_FOUND) => {
                result.failures.push((path.clone(), NO_RECYCLE_BIN.into()));
            }
            Err(code) => result.failures.push((path.clone(), error_text(path, code))),
        }
    }
    // 設定が変わり, シェルが全件でごみ箱を使えないと返したときも同じ結果にする.
    result.no_recycle_bin = result.moved.is_empty() && result.failures.len() == paths.len()
        && result.failures.iter().all(|(_, reason)| reason == NO_RECYCLE_BIN);
    Ok(())
}

fn has_bin(root: &Path) -> bool {
    if is_remote(root) {
        return false;
    }
    let name = wide_os(root.as_os_str());
    let mut info = SHQUERYRBINFO {
        cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    unsafe { SHQueryRecycleBinW(PCWSTR(name.as_ptr()), &mut info) }.is_ok()
}

fn under_recycle_bin(path: &Path) -> bool {
    path.components().any(|part| part.as_os_str().eq_ignore_ascii_case("$Recycle.Bin"))
}

fn bin_path(item: Ref<IShellItem>) -> Option<PathBuf> {
    let item = item.as_ref()?;
    for kind in [SIGDN_FILESYSPATH, SIGDN_DESKTOPABSOLUTEPARSING] {
        let Ok(name) = (unsafe { item.GetDisplayName(kind) }) else {
            continue;
        };
        if name.is_null() {
            continue;
        }
        let path = unsafe {
            let path = PathBuf::from(OsString::from_wide(name.as_wide()));
            CoTaskMemFree(Some(name.0.cast()));
            path
        };
        if path.is_absolute() && under_recycle_bin(&path) {
            return Some(path);
        }
    }
    None
}

#[implement(IFileOperationProgressSink)]
struct RecycleSink {
    outcome: Arc<Mutex<Option<Result<PathBuf, HRESULT>>>>,
}

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for RecycleSink_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            // シェルがごみ箱を使わない削除に切り替えた場合は, 実行前に中止する.
            let mut recorded = self.outcome.lock().unwrap();
            if recorded.is_none() {
                *recorded = Some(Err(COPYENGINE_E_RECYCLE_BIN_NOT_FOUND));
            }
            return Err(E_ABORT.into());
        }
        Ok(())
    }

    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        code: HRESULT,
        item: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        let outcome = if code.is_err() { Err(code) } else { bin_path(item).ok_or(E_FAIL) };
        let mut recorded = self.outcome.lock().unwrap();
        if recorded.is_none() {
            *recorded = Some(outcome);
        }
        Ok(())
    }

    fn StartOperations(&self) -> windows::core::Result<()> { Ok(()) }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> { Ok(()) }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> { Ok(()) }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> { Ok(()) }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> { Ok(()) }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> { Ok(()) }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> { Ok(()) }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> { Ok(()) }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> { Ok(()) }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> { Ok(()) }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> { Ok(()) }
    fn ResetTimer(&self) -> windows::core::Result<()> { Ok(()) }
    fn PauseTimer(&self) -> windows::core::Result<()> { Ok(()) }
    fn ResumeTimer(&self) -> windows::core::Result<()> { Ok(()) }
}

#[derive(Debug, Default)]
pub(crate) struct RestoreResult {
    pub done: usize,
    pub skipped: usize,
}

/// 裏のスレッドで呼ぶ. 元の場所にできた別の項目は上書きしない.
pub(crate) fn restore_moved(pairs: &[PathPair]) -> RestoreResult {
    let mut result = RestoreResult::default();
    for pair in pairs {
        if restore_one(pair) {
            result.done += 1;
        } else {
            result.skipped += 1;
        }
    }
    if result.done > 0 {
        notify_bin();
    }
    diag::log(&format!(
        "restore: {} items ok={} skipped={}", pairs.len(), result.done, result.skipped,
    ));
    result
}

fn restore_one(pair: &PathPair) -> bool {
    let original = Path::new(&pair.source);
    let bin = Path::new(&pair.destination);
    let Some(name) = bin.file_name() else {
        return false;
    };
    let mut name = name.encode_wide();
    if !name.by_ref().take(2).eq("$R".encode_utf16()) {
        return false;
    }
    if !under_recycle_bin(bin) || bin.symlink_metadata().is_err() {
        return false;
    }
    if let Some(parent) = original.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    if rename(bin, original).is_err() {
        return false;
    }
    // 中身を無事に戻したあと, シェルが作った対応する管理情報だけを片付ける.
    let metadata_name: Vec<u16> = "$I".encode_utf16().chain(name).collect();
    let metadata = bin.with_file_name(OsString::from_wide(&metadata_name));
    let _ = std::fs::remove_file(metadata);
    true
}

fn notify_bin() {
    use windows::Win32::UI::Shell::{
        FOLDERID_RecycleBinFolder, SHChangeNotify, SHGetKnownFolderIDList, SHCNE_UPDATEDIR,
        SHCNE_UPDATEITEM, SHCNF_IDLIST,
    };
    unsafe {
        if let Ok(pidl) = SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, 0, None) {
            SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_IDLIST, Some(pidl.cast()), None);
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_IDLIST, Some(pidl.cast()), None);
            CoTaskMemFree(Some(pidl.cast()));
        }
    }
}
