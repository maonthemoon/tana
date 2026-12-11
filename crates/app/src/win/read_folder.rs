//! フォルダーを別スレッドで読み, まとまりごとに窓へ知らせる. rustyfilesの listing.rs を流用.

use super::{box_folder::BoxDrive, diag, netprobe, watch_folder, within::within};
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc::{self, Receiver}, Arc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tana_core::listing::{Attributes, Entry, LocalDateTime, ReadTicket};
use windows::core::{Error, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::Debug::{
    FormatMessageW, FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS,
};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_FOLDER_READ: u32 = WM_APP + 3;
pub const IO_TIMEOUT: Duration = Duration::from_secs(5);
const BATCH_SIZE: usize = 512;
const WINDOWS_EPOCH: u64 = 116_444_736_000_000_000;

pub enum ReadEvent {
    Watch(watch_folder::Watch),
    Indexed(Vec<Entry>),
    Entries(Vec<Entry>),
    Finished { result: Result<usize, ReadError>, elapsed: Duration },
}

pub enum ReadError {
    Unavailable(String),
    Timeout,
    Windows(Error),
}

impl ReadError {
    pub fn text(&self) -> String {
        match self {
            Self::Unavailable(message) => message.clone(),
            Self::Timeout => "Folder read timed out".into(),
            Self::Windows(error) => error_text(error),
        }
    }
}

pub fn start(hwnd: HWND, pane: usize, folder: PathBuf, ticket: ReadTicket) -> std::io::Result<Receiver<ReadEvent>> {
    let (send, receive) = mpsc::sync_channel(2);
    let window = hwnd.0 as usize;
    thread::Builder::new().name("tana-list".into()).spawn(move || {
        let started = Instant::now();
        let send_event = |event| {
            !ticket.cancelled()
                && send.send(event).is_ok()
                && unsafe {
                    PostMessageW(
                        Some(HWND(window as *mut _)),
                        WM_FOLDER_READ,
                        WPARAM(ticket.number()),
                        LPARAM(pane as isize),
                    )
                    .is_ok()
                }
        };
        let result = read(window, pane, folder, &ticket, &send_event);
        send_event(ReadEvent::Finished { result, elapsed: started.elapsed() });
    })?;
    Ok(receive)
}

pub fn ready_box(folder: &Path) -> Result<Option<BoxDrive>, ReadError> {
    let folder = folder.to_path_buf();
    let Some(drive) = within(IO_TIMEOUT, move || BoxDrive::discover().filter(|drive| drive.contains(&folder)))
        .ok_or(ReadError::Timeout)? else { return Ok(None) };
    let online = within(IO_TIMEOUT, {
        let drive = drive.clone();
        move || drive.is_online()
    });
    if online != Some(true) {
        return Err(ReadError::Unavailable("Box is offline".into()));
    }
    Ok(Some(drive))
}

fn read(
    window: usize,
    pane: usize,
    folder: PathBuf,
    ticket: &ReadTicket,
    send: &impl Fn(ReadEvent) -> bool,
) -> Result<usize, ReadError> {
    let network = netprobe::check(&folder)
        .map_err(|server| ReadError::Unavailable(format!("Can't reach {server}")))?;
    if ticket.cancelled() {
        return Ok(0);
    }
    let drive = ready_box(&folder)?;
    if let Some(drive) = drive.filter(|_| !ticket.cancelled()) {
        let path = folder.clone();
        match within(IO_TIMEOUT, move || drive.index_entries(&path)) {
            Some(Ok(entries)) => {
                for entries in entries.chunks(BATCH_SIZE) {
                    if !send(ReadEvent::Indexed(entries.to_vec())) {
                        return Ok(0);
                    }
                }
            }
            Some(Err(error)) => diag::log(&format!("error: Box index: {error}")),
            None => diag::log("error: Box index timed out"),
        }
    }
    if !network && !ticket.cancelled() {
        if let Some(watch) = watch_folder::start(window, pane, folder.clone(), ticket.clone()) {
            if !send(ReadEvent::Watch(watch)) {
                return Ok(0);
            }
        }
    }
    list_with_timeout(folder, ticket, |batch| send(ReadEvent::Entries(batch)))
}

fn list_with_timeout(
    folder: PathBuf,
    ticket: &ReadTicket,
    mut on_batch: impl FnMut(Vec<Entry>) -> bool,
) -> Result<usize, ReadError> {
    if ticket.cancelled() {
        return Ok(0);
    }
    // 列挙の最中にも結果を出す. 途中で応答が途絶えたら受信を閉じ, OSの呼び出しが戻り次第スレッドを終える.
    let (send, receive) = mpsc::sync_channel(2);
    let cancelled = Arc::new(AtomicBool::new(false));
    let worker_cancelled = cancelled.clone();
    let worker_ticket = ticket.clone();
    thread::Builder::new().name("tana-enumerate".into()).spawn(move || {
        let result = list_dir(
            &folder,
            || worker_ticket.cancelled() || worker_cancelled.load(Ordering::Relaxed),
            |batch| send.send(Ok(batch)).is_ok(),
        );
        let _ = send.send(Err(result));
    }).map_err(|_| ReadError::Windows(Error::new(E_FAIL, "Cannot start reading folder")))?;
    let result = loop {
        match receive.recv_timeout(IO_TIMEOUT) {
            Ok(Ok(batch)) => {
                if !on_batch(batch) {
                    break Ok(0);
                }
            }
            Ok(Err(result)) => break result.map_err(ReadError::Windows),
            Err(_) => break Err(ReadError::Timeout),
        }
    };
    cancelled.store(true, Ordering::Relaxed);
    result
}

struct FindHandle(HANDLE);

impl Drop for FindHandle {
    fn drop(&mut self) {
        let _ = unsafe { FindClose(self.0) };
    }
}

fn list_dir(
    dir: &Path,
    cancelled: impl Fn() -> bool,
    mut on_batch: impl FnMut(Vec<Entry>) -> bool,
) -> Result<usize, Error> {
    if cancelled() {
        return Ok(0);
    }
    let search = search_pattern(dir);
    let mut data = WIN32_FIND_DATAW::default();
    let handle = unsafe {
        FindFirstFileExW(
            PCWSTR(search.as_ptr()),
            FindExInfoBasic,
            std::ptr::from_mut(&mut data).cast(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    let handle = match handle {
        Ok(handle) => FindHandle(handle),
        Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => return Ok(0),
        Err(error) => return Err(error),
    };
    let mut total = 0;
    let mut batch = Vec::with_capacity(BATCH_SIZE);
    let result = loop {
        if cancelled() {
            return Ok(total);
        }
        if let Some(entry) = to_entry(&data) {
            batch.push(entry);
            total += 1;
            if batch.len() == BATCH_SIZE
                && !on_batch(std::mem::replace(&mut batch, Vec::with_capacity(BATCH_SIZE)))
            {
                return Ok(total);
            }
        }
        if let Err(error) = unsafe { FindNextFileW(handle.0, &mut data) } {
            break if error.code() == ERROR_NO_MORE_FILES.to_hresult() {
                Ok(total)
            } else {
                Err(error)
            };
        }
    };
    if !batch.is_empty() {
        on_batch(batch);
    }
    result
}

pub fn long_path(dir: &Path) -> PathBuf {
    use std::path::{Component, Prefix};
    let mut path = Vec::new();
    let skip = match dir.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(_) => {
                path.extend(OsStr::new(r"\\?\").encode_wide());
                0
            }
            Prefix::UNC(_, _) => {
                path.extend(OsStr::new(r"\\?\UNC\").encode_wide());
                2
            }
            _ => 0,
        },
        _ => 0,
    };
    path.extend(dir.as_os_str().encode_wide().skip(skip));
    PathBuf::from(OsString::from_wide(&path))
}

fn search_pattern(dir: &Path) -> Vec<u16> {
    let long = long_path(dir);
    let mut search: Vec<_> = long.as_os_str().encode_wide().collect();
    if search.last() != Some(&(b'\\' as u16)) {
        search.push(b'\\' as u16);
    }
    search.extend([b'*' as u16, 0]);
    search
}

pub fn stat_entry(dir: &Path, name: &OsStr) -> Result<Option<Entry>, Error> {
    let path = long_path(&dir.join(name));
    let wide = super::util::wide_os(path.as_os_str());
    let mut data = WIN32_FIND_DATAW::default();
    match unsafe { FindFirstFileExW(
        PCWSTR(wide.as_ptr()), FindExInfoBasic, std::ptr::from_mut(&mut data).cast(),
        FindExSearchNameMatch, None, FIND_FIRST_EX_FLAGS(0),
    ) } {
        Ok(handle) => {
            let _handle = FindHandle(handle);
            Ok(to_entry(&data))
        }
        Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(None),
        Err(error) => Err(error),
    }
}

fn to_entry(data: &WIN32_FIND_DATAW) -> Option<Entry> {
    let end = data.cFileName.iter().position(|&ch| ch == 0).unwrap_or(data.cFileName.len());
    let name = OsString::from_wide(&data.cFileName[..end]);
    if name == "." || name == ".." {
        return None;
    }
    let filetime = (u64::from(data.ftLastWriteTime.dwHighDateTime) << 32)
        | u64::from(data.ftLastWriteTime.dwLowDateTime);
    let modified = match filetime {
        0 => None,
        t if t >= WINDOWS_EPOCH => UNIX_EPOCH.checked_add(tick_duration(t - WINDOWS_EPOCH)),
        t => UNIX_EPOCH.checked_sub(tick_duration(WINDOWS_EPOCH - t)),
    };
    Some(Entry {
        name,
        modified,
        size: (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow),
        attributes: Attributes::from_windows_bits(data.dwFileAttributes),
    })
}

fn tick_duration(ticks: u64) -> Duration {
    Duration::new(ticks / 10_000_000, (ticks % 10_000_000) as u32 * 100)
}

pub fn local_date(time: SystemTime) -> Option<LocalDateTime> {
    let ticks = match time.duration_since(UNIX_EPOCH) {
        Ok(elapsed) => WINDOWS_EPOCH.checked_add((elapsed.as_nanos() / 100).try_into().ok()?)?,
        Err(before) => WINDOWS_EPOCH.checked_sub((before.duration().as_nanos() / 100).try_into().ok()?)?,
    };
    let time = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    unsafe {
        FileTimeToSystemTime(&time, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some(LocalDateTime {
        year: local.wYear.into(),
        month: local.wMonth as u8,
        day: local.wDay as u8,
        hour: local.wHour as u8,
        minute: local.wMinute as u8,
    })
}

pub fn error_text(error: &Error) -> String {
    let code = error.code();
    match [
        (ERROR_ACCESS_DENIED, "Access denied"),
        (ERROR_PATH_NOT_FOUND, "Folder not found"),
        (ERROR_DIRECTORY, "Not a folder"),
        (ERROR_INVALID_NAME, "Invalid folder name"),
        (ERROR_NOT_READY, "Drive not ready"),
        (ERROR_BAD_NETPATH, "Network path not found"),
        (ERROR_BAD_NET_NAME, "Network share not found"),
    ].iter().find(|(win32, _)| win32.to_hresult() == code) {
        Some((_, text)) => (*text).into(),
        None => {
            let mut buffer = [0u16; 512];
            let written = unsafe {
                FormatMessageW(
                    FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
                    None,
                    (code.0 as u32) & 0xffff,
                    0x0409, // 英語(米国)
                    PWSTR(buffer.as_mut_ptr()),
                    buffer.len() as u32,
                    None,
                )
            };
            if written == 0 {
                format!("Cannot read folder ({code})")
            } else {
                String::from_utf16_lossy(&buffer[..written as usize]).trim().into()
            }
        }
    }
}
