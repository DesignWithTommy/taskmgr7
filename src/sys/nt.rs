use std::ffi::c_void;

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    pub fn NtQuerySystemInformation(class: u32, info: *mut c_void, len: u32, ret: *mut u32) -> i32;
    pub fn NtQueryInformationProcess(h: *mut c_void, class: u32, info: *mut c_void, len: u32, ret: *mut u32) -> i32;
    pub fn NtQueryInformationThread(h: *mut c_void, class: u32, info: *mut c_void, len: u32, ret: *mut u32) -> i32;
    pub fn NtSuspendProcess(h: *mut c_void) -> i32;
    pub fn NtResumeProcess(h: *mut c_void) -> i32;
    pub fn NtQueryObject(h: *mut c_void, class: u32, info: *mut c_void, len: u32, ret: *mut u32) -> i32;
}

pub const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;

/// Query a variable-size system information class into an 8-byte aligned buffer.
pub fn query_system(class: u32) -> Vec<u64> {
    let mut size: u32 = 256 * 1024;
    loop {
        let mut buf = vec![0u64; size as usize / 8];
        let mut ret = 0u32;
        let st = unsafe { NtQuerySystemInformation(class, buf.as_mut_ptr() as _, size, &mut ret) };
        if st == STATUS_INFO_LENGTH_MISMATCH {
            size = ret.max(size * 2) + 64 * 1024;
            continue;
        }
        if st < 0 {
            return Vec::new();
        }
        return buf;
    }
}
