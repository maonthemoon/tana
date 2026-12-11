//! rustyfilesのextpin.rsを基に, シェル拡張が使っているDLLを終了まで残す.
//! 拡張がまだ使うオブジェクトを残したままDLLを解放すると, 後の呼び出しで落ちるため.

use std::cell::RefCell;
use std::collections::HashSet;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN,
};
use windows::Win32::System::ProcessStatus::{EnumProcessModulesEx, LIST_MODULES_ALL};
use windows::Win32::System::Threading::GetCurrentProcess;

thread_local! {
    static PINNED: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
}

unsafe fn loaded() -> Vec<HMODULE> {
    let size = std::mem::size_of::<HMODULE>();
    let mut modules = vec![HMODULE::default(); 512];
    loop {
        let mut bytes = 0;
        if EnumProcessModulesEx(GetCurrentProcess(), modules.as_mut_ptr(),
            (modules.len() * size) as u32, &mut bytes, LIST_MODULES_ALL).is_err()
        {
            return Vec::new();
        }
        let count = bytes as usize / size;
        if count <= modules.len() {
            modules.truncate(count);
            return modules;
        }
        modules.resize(count + 64, HMODULE::default());
    }
}

pub fn pin_loaded() {
    PINNED.with_borrow_mut(|pinned| unsafe {
        for module in loaded() {
            let base = module.0 as usize;
            if base == 0 || pinned.contains(&base) {
                continue;
            }
            let mut kept = HMODULE::default();
            if GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                PCWSTR(base as *const u16), &mut kept,
            ).is_ok() {
                pinned.insert(base);
            }
        }
    });
}
