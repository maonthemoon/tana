//! 既定のソフトで開く. rustyfilesの shell.rs を流用.

use super::{diag, util::wide_os};
use std::path::{Path, PathBuf};
use std::thread;
use windows::core::{Error, PCWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_NO_ASSOCIATION};
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub fn open(path: PathBuf) {
    if let Err(error) = thread::Builder::new().name("tana-open".into()).spawn(move || {
        let result = unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
                .ok()
                .and_then(|()| {
                    let result = execute(&path);
                    CoUninitialize();
                    result
                })
        };
        if let Err(error) = result {
            diag::log(&format!("error: open {}: {error}", path.display()));
        }
    }) {
        diag::log(&format!("error: open: {error}"));
    }
}

unsafe fn execute(path: &Path) -> Result<(), Error> {
    let file = wide_os(path.as_os_str());
    let dir = path.parent().map(|parent| wide_os(parent.as_os_str()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |dir| PCWSTR(dir.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    match ShellExecuteExW(&mut info) {
        Err(error) if error.code() == ERROR_NO_ASSOCIATION.to_hresult()
            || info.hInstApp.0 as usize == SE_ERR_NOASSOC as usize => {
            let chooser = OPENASINFO {
                pcszFile: info.lpFile,
                oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC,
                ..Default::default()
            };
            match SHOpenWithDialog(None, &chooser) {
                Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => Ok(()),
                result => result,
            }
        }
        result => result,
    }
}
