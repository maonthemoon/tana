//! 起動引数を名前付きパイプで渡し, 窓を開けたことを送り元に返す.
//! rustyfilesの single_instance.rs と handover.rs のパイプ処理を流用.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{Error, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, PostMessageW, WM_APP};

use super::single_instance::{handle, owned, wide, Primary};

pub const WM_HANDOVER: u32 = WM_APP + 1;
// Windowsのコマンドラインと作業フォルダーを合わせたUTF-16の最大長を収める.
const MAX_MESSAGE: usize = 256 * 1024;
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(3);

pub struct Launch {
    pub cwd: PathBuf,
    pub args: Vec<OsString>,
}

impl Launch {
    pub fn current() -> std::io::Result<Self> {
        Ok(Self {
            cwd: std::env::current_dir()?,
            args: std::env::args_os().skip(1).collect(),
        })
    }
}

pub struct Request {
    pub target: Result<tana_core::launch::LaunchTarget>,
    pub reply: Sender<bool>,
}

pub fn forward(pipe_name: &[u16], launch: &Launch) -> Result<bool> {
    let pipe = match unsafe {
        CreateFileW(
            PCWSTR(pipe_name.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
            None,
        )
    } {
        Ok(pipe) => unsafe { owned(pipe) },
        Err(error) if is_retryable(&error) => return Ok(false),
        Err(error) => return Err(error),
    };
    let pipe_handle = handle(&pipe);
    let mut pid = 0;
    if unsafe { GetNamedPipeServerProcessId(pipe_handle, &mut pid) }.is_ok() && pid != 0 {
        let _ = unsafe { AllowSetForegroundWindow(pid) };
    }

    let mut bytes = Vec::new();
    let fields = std::iter::once(launch.cwd.as_os_str())
        .chain(launch.args.iter().map(OsString::as_os_str));
    for field in fields {
        bytes.extend(
            field
                .encode_wide()
                .chain(std::iter::once(0))
                .flat_map(u16::to_le_bytes),
        );
    }
    if bytes.len() > MAX_MESSAGE {
        return Err(Error::from_hresult(ERROR_INVALID_DATA.to_hresult()));
    }
    let reply = (|| {
        write_message(pipe_handle, &bytes)?;
        read_message(pipe_handle, RESPONSE_TIMEOUT, 1)
    })();
    match reply {
        Ok(bytes) if bytes == b"1" => Ok(true),
        Ok(_) => Err(Error::from_hresult(ERROR_OPEN_FAILED.to_hresult())),
        Err(error) if is_retryable(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

pub fn serve(primary: &Primary, hwnd: HWND, requests: Sender<Request>) -> Result<()> {
    let pipe = unsafe {
        let sddl = wide(&format!("D:P(A;;GA;;;{})", primary.sid));
        let mut security = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &mut security,
            None,
        )?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: security.0,
            bInheritHandle: false.into(),
        };
        let pipe = CreateNamedPipeW(
            PCWSTR(primary.pipe_name.as_ptr()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            1,
            MAX_MESSAGE as u32,
            0,
            Some(&attributes),
        );
        let error = pipe.is_invalid().then(Error::from_thread);
        let _ = LocalFree(Some(HLOCAL(security.0)));
        if let Some(error) = error {
            return Err(error);
        }
        owned(pipe)
    };

    let hwnd = hwnd.0 as isize;
    thread::Builder::new()
        .name("tana-handover".into())
        .spawn(move || {
            let pipe_handle = handle(&pipe);
            let hwnd = HWND(hwnd as *mut _);
            loop {
                match unsafe { ConnectNamedPipe(pipe_handle, None) } {
                    Ok(()) => {}
                    Err(error) if error.code() == ERROR_PIPE_CONNECTED.to_hresult() => {}
                    Err(error) if is_retryable(&error) => {
                        let _ = unsafe { DisconnectNamedPipe(pipe_handle) };
                        continue;
                    }
                    Err(error) => {
                        super::diag::log(&format!("error: handover: {error}"));
                        return;
                    }
                }
                serve_client(pipe_handle, hwnd, &requests);
                let _ = unsafe { DisconnectNamedPipe(pipe_handle) };
            }
        })
        .map_err(Error::from)?;
    Ok(())
}

fn serve_client(pipe: HANDLE, hwnd: HWND, requests: &Sender<Request>) {
    let Ok(bytes) = read_message(pipe, RESPONSE_TIMEOUT, MAX_MESSAGE) else {
        return;
    };
    let Some(launch) = decode(&bytes) else {
        return;
    };

    // ネットワーク上のパスを調べている間も窓の操作を止めない.
    let target = super::forwarded_target(launch);
    let (reply, result) = mpsc::channel();
    // 処理の結果はUIスレッドから受け取る. 終了中は結果を返さずにパイプを閉じる.
    if requests.send(Request { target, reply }).is_err()
        || unsafe { PostMessageW(Some(hwnd), WM_HANDOVER, WPARAM(0), LPARAM(0)) }.is_err()
    {
        return;
    }
    if let Ok(opened) = result.recv() {
        if write_message(pipe, if opened { b"1" } else { b"0" }).is_ok() {
            // 切断すると未読の応答が消えるので, 送り元が読み終えて閉じるまで待つ.
            let _ = read_message(pipe, RESPONSE_TIMEOUT, 1);
        }
    }
}

fn decode(bytes: &[u8]) -> Option<Launch> {
    if bytes.len() % 2 != 0 {
        return None;
    }
    let fields: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let fields = fields.strip_suffix(&[0])?;
    let mut fields = fields.split(|unit| *unit == 0).map(OsString::from_wide);
    let cwd = PathBuf::from(fields.next()?);
    if !cwd.is_absolute() {
        return None;
    }
    Some(Launch {
        cwd,
        args: fields.collect(),
    })
}

fn read_message(pipe: HANDLE, timeout: Duration, max: usize) -> Result<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    loop {
        let mut available = 0;
        unsafe { PeekNamedPipe(pipe, None, 0, None, Some(&mut available), None)? };
        if available as usize > max {
            return Err(Error::from_hresult(ERROR_INVALID_DATA.to_hresult()));
        }
        if available > 0 {
            let mut bytes = vec![0; available as usize];
            let mut count = 0;
            unsafe { ReadFile(pipe, Some(&mut bytes), Some(&mut count), None)? };
            bytes.truncate(count as usize);
            return Ok(bytes);
        }
        if Instant::now() >= deadline {
            return Err(Error::from_hresult(ERROR_TIMEOUT.to_hresult()));
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn write_message(pipe: HANDLE, bytes: &[u8]) -> Result<()> {
    let mut written = 0;
    unsafe { WriteFile(pipe, Some(bytes), Some(&mut written), None)? };
    if written as usize != bytes.len() {
        return Err(Error::from_hresult(ERROR_WRITE_FAULT.to_hresult()));
    }
    Ok(())
}

fn is_retryable(error: &Error) -> bool {
    [
        ERROR_FILE_NOT_FOUND,
        ERROR_PIPE_BUSY,
        ERROR_BROKEN_PIPE,
        ERROR_NO_DATA,
        ERROR_PIPE_NOT_CONNECTED,
    ]
    .iter()
    .any(|code| error.code() == code.to_hresult())
}
