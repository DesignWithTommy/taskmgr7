//! Loaded modules (DLLs) of a process, via PSAPI.
use crate::win::from_buf;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::ProcessStatus::*;
use windows_sys::Win32::System::Threading::*;

#[derive(Clone)]
pub struct Module {
    pub name: String,
    pub path: String,
    pub base: usize,
    pub size: u32,
}

unsafe fn handles(h: HANDLE) -> Vec<HMODULE> {
    let mut mods: Vec<HMODULE> = vec![std::ptr::null_mut(); 512];
    loop {
        let cb = (mods.len() * std::mem::size_of::<HMODULE>()) as u32;
        let mut need = 0u32;
        if K32EnumProcessModulesEx(h, mods.as_mut_ptr(), cb, &mut need, LIST_MODULES_ALL) == 0 {
            return Vec::new();
        }
        let n = need as usize / std::mem::size_of::<HMODULE>();
        if n <= mods.len() {
            mods.truncate(n);
            return mods;
        }
        mods.resize(n + 16, std::ptr::null_mut());
    }
}

unsafe fn open(pid: u32) -> HANDLE {
    OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid)
}

/// All modules, executable first.
pub unsafe fn list(pid: u32) -> Vec<Module> {
    let h = open(pid);
    if h.is_null() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for m in handles(h) {
        let mut buf = [0u16; 1024];
        let n = K32GetModuleFileNameExW(h, m, buf.as_mut_ptr(), buf.len() as u32);
        let path = from_buf(&buf[..n as usize]);
        let mut mi: MODULEINFO = std::mem::zeroed();
        K32GetModuleInformation(h, m, &mut mi, std::mem::size_of::<MODULEINFO>() as u32);
        let name = path.rsplit('\\').next().unwrap_or("").to_string();
        out.push(Module { name, path, base: mi.lpBaseOfDll as usize, size: mi.SizeOfImage });
    }
    CloseHandle(h);
    out
}

/// True when a .NET runtime is loaded (Framework or Core).
pub unsafe fn is_dotnet(pid: u32) -> bool {
    let h = open(pid);
    if h.is_null() {
        return false;
    }
    let mut found = false;
    for m in handles(h) {
        let mut buf = [0u16; 64];
        let n = K32GetModuleBaseNameW(h, m, buf.as_mut_ptr(), buf.len() as u32);
        let name = from_buf(&buf[..n as usize]).to_ascii_lowercase();
        if matches!(name.as_str(), "clr.dll" | "coreclr.dll" | "mscorwks.dll" | "mscoree.dll") {
            found = true;
            break;
        }
    }
    CloseHandle(h);
    found
}

/// "module.dll+0x1a2b" for an address inside one of `mods`.
pub fn symbol(mods: &[Module], addr: usize) -> String {
    for m in mods {
        if addr >= m.base && addr < m.base + m.size as usize {
            return format!("{}+0x{:x}", m.name, addr - m.base);
        }
    }
    if addr == 0 {
        String::new()
    } else {
        format!("0x{:x}", addr)
    }
}
