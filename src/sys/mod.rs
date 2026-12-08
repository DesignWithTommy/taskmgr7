//! Data layer: documented Win32 / NT APIs only.
pub mod cpu;
pub mod handles;
pub mod io;
pub mod memory;
pub mod modules;
pub mod net;
pub mod nt;
pub mod process;
pub mod procinfo;
pub mod services;
pub mod sessions;
pub mod verify;

use crate::win::w;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::Threading::*;

pub unsafe fn enable_debug_privilege() {
    let mut tok = null_mut();
    if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut tok) == 0 {
        return;
    }
    let mut tp: TOKEN_PRIVILEGES = std::mem::zeroed();
    tp.PrivilegeCount = 1;
    tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
    if LookupPrivilegeValueW(null(), w("SeDebugPrivilege").as_ptr(), &mut tp.Privileges[0].Luid) != 0 {
        AdjustTokenPrivileges(tok, 0, &tp, 0, null_mut(), null_mut());
    }
    CloseHandle(tok);
}

/// FNV-1a, used for stable list row ids from names.
pub fn hash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}
