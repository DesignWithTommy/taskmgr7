//! Per-process detail for the Properties window: environment, connections,
//! token, thread start addresses.
use super::nt::{NtQueryInformationProcess, NtQueryInformationThread};
use crate::win::{from_buf, w};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::NetworkManagement::IpHelper::*;
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::*;

unsafe fn read<T: Copy>(h: HANDLE, addr: usize) -> Option<T> {
    let mut v: T = std::mem::zeroed();
    let mut n = 0usize;
    if ReadProcessMemory(h, addr as _, &mut v as *mut T as _, std::mem::size_of::<T>(), &mut n) != 0 {
        Some(v)
    } else {
        None
    }
}

unsafe fn read_utf16(h: HANDLE, addr: usize, bytes: usize) -> Option<Vec<u16>> {
    let mut v = vec![0u16; bytes / 2];
    let mut n = 0usize;
    if bytes == 0 || ReadProcessMemory(h, addr as _, v.as_mut_ptr() as _, bytes, &mut n) == 0 {
        return None;
    }
    Some(v)
}

/// (environment variables, current directory), read from the 64-bit PEB.
pub unsafe fn environment(pid: u32) -> (Vec<(String, String)>, String) {
    let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid);
    if h.is_null() {
        return (Vec::new(), String::new());
    }
    let mut out = (Vec::new(), String::new());
    let mut pbi = [0usize; 6];
    let mut ret = 0u32;
    if NtQueryInformationProcess(h, 0, pbi.as_mut_ptr() as _, 48, &mut ret) >= 0 {
        let peb = pbi[1];
        if let Some(params) = read::<usize>(h, peb + 0x20) {
            // RTL_USER_PROCESS_PARAMETERS: CurrentDirectory.DosPath at 0x38,
            // Environment at 0x80, EnvironmentSize at 0x3F0.
            if let (Some(len), Some(buf)) = (read::<u16>(h, params + 0x38), read::<usize>(h, params + 0x40)) {
                if let Some(v) = read_utf16(h, buf, len as usize) {
                    out.1 = String::from_utf16_lossy(&v);
                }
            }
            let env = read::<usize>(h, params + 0x80).unwrap_or(0);
            let size = read::<usize>(h, params + 0x3F0).unwrap_or(0).min(1 << 20);
            if let Some(v) = read_utf16(h, env, size) {
                for s in v.split(|&c| c == 0) {
                    if s.is_empty() {
                        continue;
                    }
                    let s = String::from_utf16_lossy(s);
                    // Hidden per-drive variables start with '=' ("=C:=C:\\").
                    let cut = s[1..].find('=').map(|i| i + 1);
                    match cut {
                        Some(i) => out.0.push((s[..i].to_string(), s[i + 1..].to_string())),
                        None => out.0.push((s, String::new())),
                    }
                }
            }
        }
    }
    CloseHandle(h);
    out.0.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out
}

pub struct Conn {
    pub pid: u32,
    pub proto: &'static str,
    pub local: String,
    pub remote: String,
    pub state: &'static str,
}

fn tcp_state(s: u32) -> &'static str {
    match s {
        1 => "CLOSED",
        2 => "LISTENING",
        3 => "SYN_SENT",
        4 => "SYN_RCVD",
        5 => "ESTABLISHED",
        6 => "FIN_WAIT1",
        7 => "FIN_WAIT2",
        8 => "CLOSE_WAIT",
        9 => "CLOSING",
        10 => "LAST_ACK",
        11 => "TIME_WAIT",
        12 => "DELETE_TCB",
        _ => "",
    }
}

fn port(p: u32) -> u16 {
    u16::from_be(p as u16)
}

unsafe fn table(tcp: bool, af: u32) -> Vec<u32> {
    let mut size = 0u32;
    let class = if tcp { TCP_TABLE_OWNER_PID_ALL } else { UDP_TABLE_OWNER_PID };
    let call = |buf: *mut u32, size: &mut u32| {
        if tcp {
            GetExtendedTcpTable(buf as _, size, 0, af, class, 0)
        } else {
            GetExtendedUdpTable(buf as _, size, 0, af, class as _, 0)
        }
    };
    call(null_mut(), &mut size);
    if size == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u32; size as usize / 4 + 16];
    size = (buf.len() * 4) as u32;
    if call(buf.as_mut_ptr(), &mut size) != 0 {
        return Vec::new();
    }
    buf
}

/// TCP and UDP endpoints (IPv4 and IPv6) owned by `pid`.
pub unsafe fn connections(want: Option<u32>) -> Vec<Conn> {
    let ok = |p: u32| want.map_or(true, |w| w == p);
    let mut out = Vec::new();
    let v4 = |a: u32| Ipv4Addr::from(a.to_ne_bytes());
    // Row layouts in u32 units: TCP4 6, TCP6 14, UDP4 3, UDP6 6.
    let t = table(true, 2);
    for r in t.get(1..).unwrap_or(&[]).chunks_exact(6).take(*t.first().unwrap_or(&0) as usize) {
        if ok(r[5]) {
            let pid = r[5];
            let remote = if r[0] == 2 { String::new() } else { format!("{}:{}", v4(r[3]), port(r[4])) };
            out.push(Conn { pid, proto: "TCP", local: format!("{}:{}", v4(r[1]), port(r[2])), remote, state: tcp_state(r[0]) });
        }
    }
    let v6 = |r: &[u32]| {
        let mut b = [0u8; 16];
        for (i, x) in r[..4].iter().enumerate() {
            b[i * 4..i * 4 + 4].copy_from_slice(&x.to_ne_bytes());
        }
        Ipv6Addr::from(b)
    };
    let t = table(true, 23);
    for r in t.get(1..).unwrap_or(&[]).chunks_exact(14).take(*t.first().unwrap_or(&0) as usize) {
        if ok(r[13]) {
            let pid = r[13];
            let remote = if r[12] == 2 { String::new() } else { format!("[{}]:{}", v6(&r[6..]), port(r[11])) };
            out.push(Conn { pid, proto: "TCPV6", local: format!("[{}]:{}", v6(r), port(r[5])), remote, state: tcp_state(r[12]) });
        }
    }
    let t = table(false, 2);
    for r in t.get(1..).unwrap_or(&[]).chunks_exact(3).take(*t.first().unwrap_or(&0) as usize) {
        if ok(r[2]) {
            let pid = r[2];
            out.push(Conn { pid, proto: "UDP", local: format!("{}:{}", v4(r[0]), port(r[1])), remote: "*:*".into(), state: "" });
        }
    }
    let t = table(false, 23);
    for r in t.get(1..).unwrap_or(&[]).chunks_exact(6).take(*t.first().unwrap_or(&0) as usize) {
        if ok(r[5]) {
            let pid = r[5];
            out.push(Conn { pid, proto: "UDPV6", local: format!("[{}]:{}", v6(r), port(r[4])), remote: "*:*".into(), state: "" });
        }
    }
    out
}

/// Win32 start address of a thread.
pub unsafe fn thread_start(tid: u32) -> usize {
    let h = OpenThread(THREAD_QUERY_INFORMATION, 0, tid);
    if h.is_null() {
        return 0;
    }
    let mut addr = 0usize;
    let mut ret = 0u32;
    NtQueryInformationThread(h, 9, &mut addr as *mut _ as _, 8, &mut ret);
    CloseHandle(h);
    addr
}

unsafe fn sid_name(sid: PSID) -> String {
    let mut name = [0u16; 256];
    let mut dom = [0u16; 256];
    let (mut nl, mut dl) = (256u32, 256u32);
    let mut use_ = 0;
    if LookupAccountSidW(null(), sid, name.as_mut_ptr(), &mut nl, dom.as_mut_ptr(), &mut dl, &mut use_) != 0 {
        let (n, d) = (from_buf(&name), from_buf(&dom));
        return if d.is_empty() { n } else { format!("{}\\{}", d, n) };
    }
    sid_string(sid)
}

unsafe fn sid_string(sid: PSID) -> String {
    let mut p: *mut u16 = null_mut();
    if ConvertSidToStringSidW(sid, &mut p) == 0 {
        return String::new();
    }
    let s = crate::win::from_ptr(p);
    LocalFree(p as _);
    s
}

unsafe fn token_info(tok: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Vec<u64> {
    let mut need = 0u32;
    GetTokenInformation(tok, class, null_mut(), 0, &mut need);
    if need == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u64; need as usize / 8 + 1];
    if GetTokenInformation(tok, class, buf.as_mut_ptr() as _, (buf.len() * 8) as u32, &mut need) == 0 {
        return Vec::new();
    }
    buf
}

/// (name, value) rows describing the process token.
pub unsafe fn security(pid: u32) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if h.is_null() {
        return rows;
    }
    let mut tok = null_mut();
    if OpenProcessToken(h, TOKEN_QUERY, &mut tok) == 0 {
        CloseHandle(h);
        return rows;
    }
    let b = token_info(tok, TokenUser);
    if !b.is_empty() {
        let sid = (*(b.as_ptr() as *const TOKEN_USER)).User.Sid;
        rows.push(("User".into(), sid_name(sid)));
        rows.push(("SID".into(), sid_string(sid)));
    }
    let b = token_info(tok, TokenSessionId);
    if !b.is_empty() {
        rows.push(("Session".into(), (b[0] as u32).to_string()));
    }
    let b = token_info(tok, TokenIntegrityLevel);
    if !b.is_empty() {
        let sid = (*(b.as_ptr() as *const TOKEN_MANDATORY_LABEL)).Label.Sid;
        let n = *GetSidSubAuthorityCount(sid) as u32;
        let rid = if n > 0 { *GetSidSubAuthority(sid, n - 1) } else { 0 };
        let lvl = match rid {
            0 => "Untrusted",
            0x1000 => "Low",
            0x2000 => "Medium",
            0x2100 => "Medium Plus",
            0x3000 => "High",
            0x4000 => "System",
            0x5000 => "Protected Process",
            _ => "Unknown",
        };
        rows.push(("Integrity".into(), lvl.into()));
    }
    let b = token_info(tok, TokenElevation);
    if !b.is_empty() {
        rows.push(("Elevated".into(), if b[0] as u32 != 0 { "Yes" } else { "No" }.into()));
    }
    let b = token_info(tok, TokenVirtualizationEnabled);
    if !b.is_empty() {
        rows.push(("Virtualized".into(), if b[0] as u32 != 0 { "Yes" } else { "No" }.into()));
    }
    let b = token_info(tok, TokenGroups);
    if !b.is_empty() {
        let g = &*(b.as_ptr() as *const TOKEN_GROUPS);
        let list = std::slice::from_raw_parts(g.Groups.as_ptr(), g.GroupCount as usize);
        for x in list {
            let a = x.Attributes;
            let flag = if a & 0x20 != 0 {
                "Integrity"
            } else if a & 0x10 != 0 {
                "Deny"
            } else if a & 0xC000_0000 != 0 {
                "Logon SID"
            } else if a & 0x8 != 0 {
                "Owner"
            } else if a & 0x4 != 0 {
                "Mandatory"
            } else {
                "Disabled"
            };
            rows.push((format!("Group: {}", sid_name(x.Sid)), flag.into()));
        }
    }
    let b = token_info(tok, TokenPrivileges);
    if !b.is_empty() {
        let p = &*(b.as_ptr() as *const TOKEN_PRIVILEGES);
        let list = std::slice::from_raw_parts(p.Privileges.as_ptr(), p.PrivilegeCount as usize);
        for x in list {
            let mut name = [0u16; 128];
            let mut n = 128u32;
            LookupPrivilegeNameW(null(), &x.Luid, name.as_mut_ptr(), &mut n);
            let a = x.Attributes;
            let st = if a & SE_PRIVILEGE_ENABLED != 0 {
                if a & SE_PRIVILEGE_ENABLED_BY_DEFAULT != 0 { "Default Enabled" } else { "Enabled" }
            } else {
                "Disabled"
            };
            rows.push((format!("Privilege: {}", from_buf(&name)), st.into()));
        }
    }
    CloseHandle(tok);
    CloseHandle(h);
    let _ = w;
    rows
}
