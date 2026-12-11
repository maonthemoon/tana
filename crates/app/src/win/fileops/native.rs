//! ファイル操作用のWin32呼び出し. rustyfilesの wide.rs, drives.rs,
//! lockers.rs, fastdelete.rs, fastcopy.rs の必要な部分を使用.

use crate::win::{read_folder, util::wide_os};
use std::fs::{File, Metadata, OpenOptions};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows::core::{PCWSTR, PWSTR, Result, HRESULT};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::{IO::DeviceIoControl, Ioctl::*, RestartManager::*};
use windows::Win32::System::WindowsProgramming::{DRIVE_REMOTE, DRIVE_REMOVABLE};
use windows::Win32::UI::Shell::{
    COPYENGINE_E_ACCESS_DENIED_DEST, COPYENGINE_E_ACCESS_DENIED_SRC,
    COPYENGINE_E_DISK_FULL, COPYENGINE_E_DISK_FULL_CLEAN,
    COPYENGINE_E_PATH_NOT_FOUND_DEST, COPYENGINE_E_PATH_NOT_FOUND_SRC,
    COPYENGINE_E_SHARING_VIOLATION_DEST, COPYENGINE_E_SHARING_VIOLATION_SRC,
};

pub fn long_path(path: &Path) -> Vec<u16> {
    wide_os(read_folder::long_path(path).as_os_str())
}

pub fn drive_root(path: &Path) -> Result<PathBuf> {
    let wide = long_path(path);
    let mut buffer = vec![0; 32768];
    unsafe { GetVolumePathNameW(PCWSTR(wide.as_ptr()), &mut buffer)? };
    let len = buffer.iter().position(|&ch| ch == 0).unwrap_or(buffer.len());
    let root = std::ffi::OsString::from_wide(&buffer[..len]);
    // シェルにも渡せる形に戻す.
    use std::path::{Component, Prefix};
    let root = PathBuf::from(root);
    let mut parts = root.components();
    let plain = match parts.next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::VerbatimDisk(drive) => PathBuf::from(format!("{}:", char::from(drive))),
            Prefix::VerbatimUNC(server, share) => {
                let mut path = std::ffi::OsString::from(r"\\");
                path.push(server);
                path.push(r"\");
                path.push(share);
                PathBuf::from(path)
            }
            _ => return Ok(root),
        },
        _ => return Ok(root),
    };
    Ok(plain.join(parts.as_path()))
}

fn drive_type(root: &Path) -> u32 {
    let wide = wide_os(root.as_os_str());
    unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) }
}

pub fn is_remote(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    if matches!(path.components().next(), Some(Component::Prefix(prefix))
        if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))) {
        return true;
    }
    path.is_absolute() && path.ancestors().last().is_some_and(|root| drive_type(root) == DRIVE_REMOTE)
}

pub fn lanes(root: &Path, cores: usize) -> usize {
    if is_remote(root) || drive_type(root) == DRIVE_REMOVABLE {
        return 2;
    }
    let mut volume = wide_os(root.as_os_str());
    // マウントポイントの末尾を除くと, ストレージのプロパティを問い合わせられる.
    if volume.len() == 4 && volume[1] == b':' as u16 {
        volume = format!(r"\\.\{}:", char::from_u32(u32::from(volume[0])).unwrap_or('?'))
            .encode_utf16().chain(Some(0)).collect();
    } else if volume.get(volume.len().saturating_sub(2)) == Some(&(b'\\' as u16)) {
        volume.remove(volume.len() - 2);
    }
    let Ok(handle) = (unsafe {
        CreateFileW(PCWSTR(volume.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None,
            OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
    }) else {
        return 2;
    };
    let handle = OwnedHandle(handle);
    let mut seek = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    if !query(handle.0, StorageDeviceSeekPenaltyProperty, std::slice::from_mut(&mut seek)) {
        return 2;
    }
    if seek.IncursSeekPenalty {
        return 1;
    }
    // STORAGE_DEVICE_DESCRIPTORの末尾に可変長のプロパティが続く.
    let mut device = [STORAGE_DEVICE_DESCRIPTOR::default(); 32];
    if query(handle.0, StorageDeviceProperty, &mut device) && device[0].BusType == BusTypeNvme {
        cores.clamp(4, 16)
    } else {
        cores.clamp(4, 8)
    }
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn query<T>(handle: HANDLE, property: STORAGE_PROPERTY_ID, data: &mut [T]) -> bool {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: property,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut written = 0;
    unsafe {
        DeviceIoControl(handle, IOCTL_STORAGE_QUERY_PROPERTY, Some(std::ptr::from_ref(&query).cast()),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32, Some(data.as_mut_ptr().cast()),
            std::mem::size_of_val(data) as u32, Some(&mut written), None)
    }.is_ok() && written as usize >= size_of::<T>()
}

pub fn move_path(source: &Path, target: &Path, replace: bool) -> Result<()> {
    let (source, target) = (long_path(source), long_path(target));
    let flags = if replace { MOVEFILE_REPLACE_EXISTING } else { MOVE_FILE_FLAGS(0) };
    unsafe { MoveFileExW(PCWSTR(source.as_ptr()), PCWSTR(target.as_ptr()), flags) }
}

/// ファイル操作のワーカーから呼ぶ.
pub fn rename(source: &Path, target: &Path) -> std::result::Result<(), NameError> {
    move_path(source, target, false).map_err(|error| {
        // フォルダーの同名衝突をアクセス拒否として返すドライバーもある.
        if error.code() == ERROR_ACCESS_DENIED.to_hresult()
            && target.symlink_metadata().is_ok()
            && !same_file(source, target)
        {
            NameError::Exists
        } else {
            name_error(source, error)
        }
    })
}

/// ファイル操作のワーカーから呼ぶ.
pub fn new_folder(path: &Path) -> std::result::Result<(), NameError> {
    create_directory(path).map_err(|error| name_error(path, error))
}

pub enum NameError {
    Exists,
    Failed(String),
}

fn name_error(path: &Path, error: windows::core::Error) -> NameError {
    let code = error.code();
    if [ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS].iter().any(|error| error.to_hresult() == code) {
        NameError::Exists
    } else {
        NameError::Failed(error_text(path, code))
    }
}

pub fn create_directory(path: &Path) -> Result<()> {
    let wide = long_path(path);
    unsafe { CreateDirectoryW(PCWSTR(wide.as_ptr()), None) }
}

pub fn io_code(error: std::io::Error) -> HRESULT {
    error.raw_os_error().map_or(E_FAIL, |code| HRESULT::from_win32(code as u32))
}

pub fn error_text(path: &Path, code: HRESULT) -> String {
    let code = match code {
        COPYENGINE_E_ACCESS_DENIED_DEST | COPYENGINE_E_ACCESS_DENIED_SRC => ERROR_ACCESS_DENIED.to_hresult(),
        COPYENGINE_E_DISK_FULL | COPYENGINE_E_DISK_FULL_CLEAN => ERROR_DISK_FULL.to_hresult(),
        COPYENGINE_E_PATH_NOT_FOUND_DEST | COPYENGINE_E_PATH_NOT_FOUND_SRC => ERROR_PATH_NOT_FOUND.to_hresult(),
        COPYENGINE_E_SHARING_VIOLATION_DEST | COPYENGINE_E_SHARING_VIOLATION_SRC => ERROR_SHARING_VIOLATION.to_hresult(),
        code => code,
    };
    match code {
        c if c == ERROR_ACCESS_DENIED.to_hresult() => "Access denied".into(),
        c if [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_BAD_NETPATH, ERROR_BAD_NET_NAME]
            .iter().any(|error| c == error.to_hresult()) => "Not found".into(),
        c if [ERROR_DISK_FULL, ERROR_HANDLE_DISK_FULL]
            .iter().any(|error| c == error.to_hresult()) => "Disk is full".into(),
        c if is_in_use(c) => {
            let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
            match locker_name(path) {
                Some(process) => format!("{name} is open in {process}"),
                None => format!("{name} is in use"),
            }
        }
        c if (c.0 as u32) >> 16 == 0x8007 => format!("Error {}", c.0 as u32 & 0xffff),
        c => format!("Error 0x{:08X}", c.0 as u32),
    }
}

pub fn is_in_use(code: HRESULT) -> bool {
    [ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION, ERROR_USER_MAPPED_FILE]
        .iter().any(|error| code == error.to_hresult())
}

// Restart Managerにはファイル名を渡す. ディレクトリそのものを照会できない場合は呼び出し元で文言を補う.
pub fn locker_name(path: &Path) -> Option<String> {
    let mut session = 0;
    let mut key = [0; CCH_RM_SESSION_KEY as usize + 1];
    if unsafe { RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())) } != ERROR_SUCCESS {
        return None;
    }
    let result = (|| {
        let wide = wide_os(path.as_os_str());
        if unsafe { RmRegisterResources(session, Some(&[PCWSTR(wide.as_ptr())]), None, None) } != ERROR_SUCCESS {
            return None;
        }
        let mut infos: Vec<RM_PROCESS_INFO> = Vec::new();
        for _ in 0..4 {
            let (mut needed, mut count, mut reasons) = (0, infos.len() as u32, 0);
            let ptr = (!infos.is_empty()).then(|| infos.as_mut_ptr());
            match unsafe { RmGetList(session, &mut needed, &mut count, ptr, &mut reasons) } {
                ERROR_SUCCESS if count > 0 => {
                    let name = &infos[0].strAppName;
                    let len = name.iter().position(|&ch| ch == 0).unwrap_or(name.len());
                    return (len > 0).then(|| String::from_utf16_lossy(&name[..len]));
                }
                ERROR_MORE_DATA => infos.resize(needed as usize + 4, RM_PROCESS_INFO::default()),
                _ => return None,
            }
        }
        None
    })();
    let _ = unsafe { RmEndSession(session) };
    result
}

pub fn is_link(path: &Path, metadata: &Metadata) -> Result<bool> {
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
        return Ok(false);
    }
    let wide = long_path(path);
    let mut info = WIN32_FIND_DATAW::default();
    let handle = unsafe { FindFirstFileW(PCWSTR(wide.as_ptr()), &mut info)? };
    let _ = unsafe { FindClose(handle) };
    // 名前を別の場所へ解決するタグ(シンボリックリンク, ジャンクションなど).
    const NAME_SURROGATE: u32 = 0x2000_0000;
    Ok(info.dwReserved0 & NAME_SURROGATE != 0)
}

pub fn same_file(a: &Path, b: &Path) -> bool {
    let identity = |path: &Path| {
        let file = OpenOptions::new().access_mode(0)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0).open(path).ok()?;
        file_id(&file).ok()
    };
    matches!((identity(a), identity(b)), (Some(a), Some(b)) if a == b)
}

pub fn file_id(file: &File) -> Result<(u32, u64)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info)? };
    Ok((info.dwVolumeSerialNumber, u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow)))
}

pub fn hold_source(path: &Path) -> std::io::Result<File> {
    // コピー中の書き込みを防ぐ. 削除用のハンドルは検証時に別途開く.
    OpenOptions::new().read(true).share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0).open(path)
}

pub fn open_for_removal(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().access_mode(DELETE.0).share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0).open(path)
}

pub fn remove_verified(file: File) -> Result<()> {
    // 検証時のハンドルで削除する. パスが別のファイルに使い直されても削除対象は変わらない.
    let handle = HANDLE(file.as_raw_handle());
    let info = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_INFO_EX_FLAGS(
            FILE_DISPOSITION_FLAG_DELETE.0 | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE.0,
        ),
    };
    let result = unsafe { SetFileInformationByHandle(handle, FileDispositionInfoEx,
        std::ptr::from_ref(&info).cast(), size_of::<FILE_DISPOSITION_INFO_EX>() as u32) };
    if result.as_ref().is_err_and(|error| {
        [ERROR_INVALID_PARAMETER, ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED]
            .iter().any(|code| error.code() == code.to_hresult())
    }) {
        let info = FILE_DISPOSITION_INFO { DeleteFile: true.into() };
        return unsafe { SetFileInformationByHandle(handle, FileDispositionInfo,
            std::ptr::from_ref(&info).cast(), size_of::<FILE_DISPOSITION_INFO>() as u32) };
    }
    result
}

pub fn set_directory_time(path: &Path, metadata: &Metadata) -> Result<()> {
    let dir = OpenOptions::new().access_mode(FILE_WRITE_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(path)
        .map_err(|error| windows::core::Error::from_hresult(io_code(error)))?;
    let change = FILETIME {
        dwLowDateTime: metadata.last_write_time() as u32,
        dwHighDateTime: (metadata.last_write_time() >> 32) as u32,
    };
    unsafe { SetFileTime(HANDLE(dir.as_raw_handle()), None, None, Some(&change)) }
}
