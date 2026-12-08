use super::nt::{self, NtQueryInformationProcess, STATUS_INFO_LENGTH_MISMATCH};
use crate::win::{from_buf, from_ptr, w};
use std::collections::{HashMap, HashSet};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Threading::*;

#[repr(C)]
struct UStr {
    len: u16,
    max: u16,
    buf: *const u16,
}

/// SYSTEM_PROCESS_INFORMATION (class 5), x64 layout.
#[repr(C)]
struct Spi {
    next: u32,
    threads: u32,
    ws_private: i64,
    hard_faults: u32,
    threads_hwm: u32,
    cycle: u64,
    create: i64,
    user: i64,
    kernel: i64,
    name: UStr,
    base_pri: i32,
    pid: usize,
    ppid: usize,
    handles: u32,
    session: u32,
    key: usize,
    peak_vsize: usize,
    vsize: usize,
    page_faults: u32,
    peak_ws: usize,
    ws: usize,
    qpeak_paged: usize,
    qpaged: usize,
    qpeak_np: usize,
    qnp: usize,
    pagefile: usize,
    peak_pagefile: usize,
    private: usize,
    io: [i64; 6],
}

#[derive(Clone, Default)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub create: i64,
    pub name: String,
    pub user: String,
    pub full_user: String,
    pub session: u32,
    pub cpu: f32,
    pub cpu_time: i64,
    pub ws: u64,
    pub peak_ws: u64,
    pub ws_delta: i64,
    pub private_ws: u64,
    pub commit: u64,
    pub paged: u64,
    pub nonpaged: u64,
    pub faults: u32,
    pub fault_delta: u32,
    pub base_pri: i32,
    pub handles: u32,
    pub threads: u32,
    pub user_objs: u32,
    pub gdi_objs: u32,
    pub io: [i64; 6],
    pub path: String,
    pub cmdline: String,
    pub desc: String,
    pub wow64: bool,
}

struct Info {
    user: String,
    full_user: String,
    path: String,
    cmdline: String,
    desc: String,
    wow64: bool,
    handle: HANDLE,
    prev_time: i64,
    prev_ws: u64,
    prev_faults: u32,
}

pub struct Procs {
    pub list: Vec<Proc>,
    cache: HashMap<(u32, i64), Info>,
    descs: HashMap<String, String>,
    pub me_full: String,
}

impl Procs {
    pub fn new() -> Self {
        let me_full = unsafe { token_user(GetCurrentProcess()).map(|(_, f)| f).unwrap_or_default() };
        Procs { list: Vec::new(), cache: HashMap::new(), descs: HashMap::new(), me_full }
    }

    pub fn sample(&mut self, delta_all: i64) {
        let buf = nt::query_system(5);
        if buf.is_empty() {
            return;
        }
        let base = buf.as_ptr() as *const u8;
        let mut off = 0usize;
        let mut seen = HashSet::new();
        let mut list = Vec::with_capacity(self.list.len() + 16);
        let (cache, descs) = (&mut self.cache, &mut self.descs);
        loop {
            let e = unsafe { &*(base.add(off) as *const Spi) };
            let pid = e.pid as u32;
            let key = (pid, e.create);
            seen.insert(key);
            let name = if pid == 0 {
                "System Idle Process".to_string()
            } else if e.name.buf.is_null() {
                String::new()
            } else {
                unsafe { String::from_utf16_lossy(std::slice::from_raw_parts(e.name.buf, e.name.len as usize / 2)) }
            };
            let time = if pid == 0 { e.kernel } else { e.user + e.kernel };
            let info = cache.entry(key).or_insert_with(|| unsafe { Info::load(pid, descs) });
            let d = if info.prev_time < 0 { 0 } else { (time - info.prev_time).max(0) };
            let ws = e.ws as u64;
            let p = Proc {
                pid,
                ppid: e.ppid as u32,
                create: e.create,
                name,
                user: info.user.clone(),
                full_user: info.full_user.clone(),
                session: e.session,
                cpu: (d as f64 / delta_all.max(1) as f64 * 100.0).clamp(0.0, 100.0) as f32,
                cpu_time: time,
                ws,
                peak_ws: e.peak_ws as u64,
                ws_delta: if info.prev_time < 0 { 0 } else { ws as i64 - info.prev_ws as i64 },
                private_ws: e.ws_private as u64,
                commit: e.private as u64,
                paged: e.qpaged as u64,
                nonpaged: e.qnp as u64,
                faults: e.page_faults,
                fault_delta: if info.prev_time < 0 { 0 } else { e.page_faults.saturating_sub(info.prev_faults) },
                base_pri: e.base_pri,
                handles: e.handles,
                threads: e.threads,
                user_objs: if info.handle.is_null() { 0 } else { unsafe { GetGuiResources(info.handle, GR_USEROBJECTS) } },
                gdi_objs: if info.handle.is_null() { 0 } else { unsafe { GetGuiResources(info.handle, GR_GDIOBJECTS) } },
                io: e.io,
                path: info.path.clone(),
                cmdline: info.cmdline.clone(),
                desc: info.desc.clone(),
                wow64: info.wow64,
            };
            info.prev_time = time;
            info.prev_ws = ws;
            info.prev_faults = e.page_faults;
            list.push(p);
            if e.next == 0 {
                break;
            }
            off += e.next as usize;
        }
        cache.retain(|k, v| {
            let keep = seen.contains(k);
            if !keep && !v.handle.is_null() {
                unsafe { CloseHandle(v.handle) };
            }
            keep
        });
        self.list = list;
    }
}

impl Info {
    unsafe fn load(pid: u32, descs: &mut HashMap<String, String>) -> Info {
        let mut i = Info {
            user: String::new(),
            full_user: String::new(),
            path: String::new(),
            cmdline: String::new(),
            desc: String::new(),
            wow64: false,
            handle: null_mut(),
            prev_time: -1,
            prev_ws: 0,
            prev_faults: 0,
        };
        if pid == 0 || pid == 4 {
            i.user = "SYSTEM".into();
            i.full_user = "NT AUTHORITY\\SYSTEM".into();
            i.desc = if pid == 0 { "Percentage of time the processor is idle" } else { "NT Kernel & System" }.into();
            return i;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return i;
        }
        i.handle = h;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n) != 0 {
            i.path = from_buf(&buf[..n as usize]);
        }
        let mut b = 0;
        if IsWow64Process(h, &mut b) != 0 {
            i.wow64 = b != 0;
        }
        if let Some((u, f)) = token_user(h) {
            i.user = u;
            i.full_user = f;
        }
        i.cmdline = cmdline(h);
        if !i.path.is_empty() {
            i.desc = descs.entry(i.path.clone()).or_insert_with(|| file_desc(&i.path)).clone();
        }
        i
    }
}

/// (user, DOMAIN\user) of a process token.
pub unsafe fn token_user(h: HANDLE) -> Option<(String, String)> {
    let mut tok = null_mut();
    if OpenProcessToken(h, TOKEN_QUERY, &mut tok) == 0 {
        return None;
    }
    let mut buf = [0u64; 128];
    let mut ret = 0;
    let ok = GetTokenInformation(tok, TokenUser, buf.as_mut_ptr() as _, 1024, &mut ret);
    CloseHandle(tok);
    if ok == 0 {
        return None;
    }
    let tu = &*(buf.as_ptr() as *const TOKEN_USER);
    let mut name = [0u16; 256];
    let mut dom = [0u16; 256];
    let (mut nl, mut dl) = (256u32, 256u32);
    let mut use_ = 0;
    if LookupAccountSidW(null(), tu.User.Sid, name.as_mut_ptr(), &mut nl, dom.as_mut_ptr(), &mut dl, &mut use_) == 0 {
        return None;
    }
    let (n, d) = (from_buf(&name), from_buf(&dom));
    let full = if d.is_empty() { n.clone() } else { format!("{}\\{}", d, n) };
    Some((n, full))
}

unsafe fn cmdline(h: HANDLE) -> String {
    let mut buf = vec![0u64; 1024];
    let mut ret = 0u32;
    let mut st = NtQueryInformationProcess(h, 60, buf.as_mut_ptr() as _, 8192, &mut ret);
    if st == STATUS_INFO_LENGTH_MISMATCH && ret > 0 {
        buf = vec![0u64; ret as usize / 8 + 2];
        st = NtQueryInformationProcess(h, 60, buf.as_mut_ptr() as _, ret, &mut ret);
    }
    if st < 0 {
        return String::new();
    }
    let us = &*(buf.as_ptr() as *const UStr);
    if us.buf.is_null() {
        return String::new();
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(us.buf, us.len as usize / 2))
}

unsafe fn file_desc(path: &str) -> String {
    let wp = w(path);
    let mut dummy = 0;
    let size = GetFileVersionInfoSizeW(wp.as_ptr(), &mut dummy);
    if size == 0 {
        return String::new();
    }
    let mut data = vec![0u8; size as usize];
    if GetFileVersionInfoW(wp.as_ptr(), 0, size, data.as_mut_ptr() as _) == 0 {
        return String::new();
    }
    let mut p: *mut std::ffi::c_void = null_mut();
    let mut len = 0u32;
    let mut langs = vec![];
    if VerQueryValueW(data.as_ptr() as _, w("\\VarFileInfo\\Translation").as_ptr(), &mut p, &mut len) != 0 && len >= 4 {
        let t = p as *const u16;
        langs.push(((*t as u32) << 16) | *t.add(1) as u32);
    }
    langs.extend([0x0409_04B0, 0x0409_04E4, 0x0409_0000]);
    for l in langs {
        let key = w(&format!("\\StringFileInfo\\{:08X}\\FileDescription", l));
        if VerQueryValueW(data.as_ptr() as _, key.as_ptr(), &mut p, &mut len) != 0 && len > 0 {
            return from_ptr(p as *const u16).trim().to_string();
        }
    }
    String::new()
}
