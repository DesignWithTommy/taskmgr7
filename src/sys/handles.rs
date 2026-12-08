//! Open handles of a process (per-process query), with type and name read from a
//! duplicate of each handle. File names are read on a worker thread with a
//! timeout, because a query on some synchronous pipes never returns.
use super::nt::{self, NtQueryObject};
use crate::win::{from_buf, w};
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::QueryDosDeviceW;
use windows_sys::Win32::System::Threading::*;

#[derive(Clone, Copy)]
pub struct Entry {
    pub pid: u32,
    pub value: usize,
    pub object: usize,
    pub type_index: u16,
    pub access: u32,
}

/// PROCESS_HANDLE_TABLE_ENTRY_INFO (process class 51), x64.
#[repr(C)]
struct ProcEntry {
    value: usize,
    handle_count: usize,
    pointer_count: usize,
    access: u32,
    type_index: u32,
    attrs: u32,
    reserved: u32,
}

/// Handles of one process only (no system-wide snapshot). Capped at 50,000.
pub unsafe fn process_handles(pid: u32) -> Vec<Entry> {
    let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_DUP_HANDLE, 0, pid);
    if h.is_null() {
        return Vec::new();
    }
    let mut size = 64 * 1024u32;
    let mut out = Vec::new();
    loop {
        let mut buf = vec![0u64; size as usize / 8];
        let mut ret = 0u32;
        let st = nt::NtQueryInformationProcess(h, 51, buf.as_mut_ptr() as _, size, &mut ret);
        if st == nt::STATUS_INFO_LENGTH_MISMATCH && size < 1 << 30 {
            size = ret.max(size * 2) + 4096;
            continue;
        }
        if st >= 0 {
            let n = buf[0] as usize;
            let max = (buf.len() * 8 - 16) / std::mem::size_of::<ProcEntry>();
            let base = (buf.as_ptr() as *const u8).add(16) as *const ProcEntry;
            for i in 0..n.min(max).min(50_000) {
                let r = &*base.add(i);
                out.push(Entry { pid, value: r.value, object: r.type_index as usize, type_index: r.type_index as u16, access: r.access });
            }
        }
        break;
    }
    CloseHandle(h);
    out
}

#[derive(Clone, Default)]
pub struct Named {
    pub name: String,
    /// For Process and Thread handles: the target process / thread id.
    pub ref_pid: u32,
    pub ref_tid: u32,
}

#[derive(Clone)]
pub struct Handle {
    pub value: usize,
    pub type_name: String,
    pub access: u32,
    pub named: Named,
}

type Key = (u32, usize, usize);

pub struct Resolver {
    types: HashMap<u16, String>,
    names: HashMap<Key, Named>,
    dos: Vec<(String, String)>,
}

#[repr(C)]
struct UStr {
    len: u16,
    max: u16,
    buf: *const u16,
}

unsafe fn query_str(h: HANDLE, class: u32) -> String {
    let mut buf = vec![0u64; 128];
    let mut ret = 0u32;
    let mut st = NtQueryObject(h, class, buf.as_mut_ptr() as _, (buf.len() * 8) as u32, &mut ret);
    if st < 0 && ret as usize > buf.len() * 8 && ret < 1 << 20 {
        buf = vec![0u64; ret as usize / 8 + 1];
        st = NtQueryObject(h, class, buf.as_mut_ptr() as _, (buf.len() * 8) as u32, &mut ret);
    }
    if st < 0 {
        return String::new();
    }
    let us = &*(buf.as_ptr() as *const UStr);
    if us.buf.is_null() || us.len == 0 {
        return String::new();
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(us.buf, us.len as usize / 2))
}

/// Access masks of pipe handles known to block NtQueryObject.
fn risky(access: u32) -> bool {
    matches!(access, 0x0012_019F | 0x0012_0189 | 0x0010_0000 | 0x001A_019F | 0x0012_008D)
}

impl Resolver {
    pub fn new() -> Self {
        let mut dos = Vec::new();
        for c in b'A'..=b'Z' {
            let drive = format!("{}:", c as char);
            let mut buf = [0u16; 512];
            let n = unsafe { QueryDosDeviceW(w(&drive).as_ptr(), buf.as_mut_ptr(), 512) };
            if n > 0 {
                dos.push((from_buf(&buf), drive));
            }
        }
        Resolver { types: HashMap::new(), names: HashMap::new(), dos }
    }

    fn pretty(&self, type_name: &str, name: String) -> String {
        if type_name == "File" {
            for (dev, drive) in &self.dos {
                if let Some(rest) = name.strip_prefix(dev.as_str()) {
                    if rest.is_empty() || rest.starts_with('\\') {
                        return format!("{}{}", drive, rest);
                    }
                }
            }
        } else if type_name == "Key" {
            if let Some(r) = name.strip_prefix("\\REGISTRY\\MACHINE") {
                return format!("HKLM{}", r);
            }
            if let Some(r) = name.strip_prefix("\\REGISTRY\\USER") {
                return format!("HKU{}", r);
            }
        }
        name
    }

    pub fn type_name(&self, idx: u16) -> String {
        self.types.get(&idx).cloned().unwrap_or_else(|| format!("Type {}", idx))
    }

    /// Drop cached names of processes that `alive` rejects.
    pub fn prune(&mut self, alive: impl Fn(u32) -> bool) {
        self.names.retain(|k, _| alive(k.0));
    }

    /// Handles of `pid`, named where possible.
    pub unsafe fn handles(&mut self, pid: u32, all: &[Entry]) -> Vec<Handle> {
        let src = OpenProcess(PROCESS_DUP_HANDLE, 0, pid);
        let me = GetCurrentProcess();
        let mut files: Vec<(Key, usize)> = Vec::new();
        // Capped: a leaking process can hold millions of handles.
        let mine: Vec<&Entry> = all.iter().filter(|e| e.pid == pid).take(50_000).collect();
        for e in &mine {
            let key = (pid, e.value, e.object);
            if self.names.contains_key(&key) && self.types.contains_key(&e.type_index) {
                continue;
            }
            let mut dup: HANDLE = std::ptr::null_mut();
            if src.is_null() || DuplicateHandle(src, e.value as HANDLE, me, &mut dup, 0, 0, DUPLICATE_SAME_ACCESS) == 0 {
                self.names.entry(key).or_default();
                continue;
            }
            if !self.types.contains_key(&e.type_index) {
                let t = query_str(dup, 2);
                if !t.is_empty() {
                    self.types.insert(e.type_index, t);
                }
            }
            let t = self.type_name(e.type_index);
            let mut named = Named::default();
            match t.as_str() {
                "File" if !risky(e.access) && !self.names.contains_key(&key) => {
                    files.push((key, dup as usize));
                    continue;
                }
                "File" => {}
                "Process" => named.ref_pid = GetProcessId(dup),
                "Thread" => {
                    named.ref_tid = GetThreadId(dup);
                    named.ref_pid = GetProcessIdOfThread(dup);
                }
                _ => named.name = self.pretty(&t, query_str(dup, 1)),
            }
            CloseHandle(dup);
            self.names.insert(key, named);
        }
        if !src.is_null() {
            CloseHandle(src);
        }
        self.resolve_files(files);
        mine.iter()
            .map(|e| Handle {
                value: e.value,
                type_name: self.type_name(e.type_index),
                access: e.access,
                named: self.names.get(&(pid, e.value, e.object)).cloned().unwrap_or_default(),
            })
            .collect()
    }

    unsafe fn resolve_files(&mut self, files: Vec<(Key, usize)>) {
        if files.is_empty() {
            return;
        }
        let keys: Vec<Key> = files.iter().map(|f| f.0).collect();
        let (tx, rx) = mpsc::channel::<(Key, String)>();
        std::thread::spawn(move || {
            for (k, h) in files {
                let name = unsafe { query_str(h as HANDLE, 1) };
                unsafe { CloseHandle(h as HANDLE) };
                let _ = tx.send((k, name));
            }
        });
        let mut got = 0;
        while got < keys.len() {
            match rx.recv_timeout(Duration::from_millis(150)) {
                Ok((k, name)) => {
                    let n = self.pretty("File", name);
                    self.names.insert(k, Named { name: n, ..Default::default() });
                    got += 1;
                }
                Err(_) => break,
            }
        }
        // Anything not answered in time stays unnamed, so it is never retried.
        for k in keys {
            self.names.entry(k).or_default();
        }
    }
}
