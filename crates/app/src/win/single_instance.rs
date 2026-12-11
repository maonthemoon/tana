//! ユーザーとWindowsセッションごとに, 棚を1つだけ動かす.
//! rustyfilesの single_instance.rs と handover.rs の名前付きミューテックスを流用.

use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{Error, Result, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    LocalFree, ERROR_INSUFFICIENT_BUFFER, ERROR_TIMEOUT, HANDLE, HLOCAL, WAIT_ABANDONED,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, OpenProcessToken, WaitForSingleObject,
};

use super::handover::{self, Launch};

pub struct Primary {
    // プロセスの終了まで, UIスレッドがミューテックスを持つ.
    _lock: OwnedHandle,
    pub pipe_name: Vec<u16>,
    pub sid: String,
}

/// 最初の起動ならミューテックスを取る. 起動中または終了中の棚には少し待ってから渡す.
pub fn acquire(launch: &Launch) -> Result<Option<Primary>> {
    let sid = user_sid()?;
    let mut session = 0;
    unsafe { ProcessIdToSessionId(std::process::id(), &mut session)? };
    let name = format!("Tana-{sid}-{session}");
    let lock_name = wide(&format!(r"Local\{name}"));
    let pipe_name = wide(&format!(r"\\.\pipe\{name}"));
    let lock = unsafe { owned(CreateMutexW(None, false, PCWSTR(lock_name.as_ptr()))?) };
    let deadline = Instant::now() + Duration::from_secs(5);

    loop {
        match unsafe { WaitForSingleObject(handle(&lock), 0) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => {
                return Ok(Some(Primary {
                    _lock: lock,
                    pipe_name,
                    sid,
                }));
            }
            WAIT_TIMEOUT => {}
            _ => return Err(Error::from_thread()),
        }
        if handover::forward(&pipe_name, launch)? {
            return Ok(None);
        }
        if Instant::now() >= deadline {
            return Err(Error::from_hresult(ERROR_TIMEOUT.to_hresult()));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn user_sid() -> Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = owned(token);
        let mut bytes = 0;
        match GetTokenInformation(handle(&token), TokenUser, None, 0, &mut bytes) {
            Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {}
            result => result?,
        }
        // TOKEN_USERに必要な配置境界を満たすバッファーを用意する.
        let mut data = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
        GetTokenInformation(
            handle(&token),
            TokenUser,
            Some(data.as_mut_ptr().cast()),
            bytes,
            &mut bytes,
        )?;
        let user = &*data.as_ptr().cast::<TOKEN_USER>();
        let mut sid = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut sid)?;
        let text = String::from_utf16_lossy(sid.as_wide());
        let _ = LocalFree(Some(HLOCAL(sid.0.cast())));
        Ok(text)
    }
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub unsafe fn owned(handle: HANDLE) -> OwnedHandle {
    OwnedHandle::from_raw_handle(handle.0)
}

pub fn handle(owned: &OwnedHandle) -> HANDLE {
    HANDLE(owned.as_raw_handle())
}
