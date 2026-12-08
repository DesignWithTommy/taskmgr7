//! Authenticode verification (embedded signature, then the system catalogs),
//! done on a background thread with results cached by path. Revocation and
//! network retrieval are off, so nothing leaves the machine.
use crate::win::w;
use std::collections::{HashMap, VecDeque};
use std::ptr::{null, null_mut};
use std::sync::{Condvar, Mutex, OnceLock};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Cryptography::Catalog::*;
use windows_sys::Win32::Security::Cryptography::*;
use windows_sys::Win32::Security::WinTrust::*;
use windows_sys::Win32::Storage::FileSystem::*;

const GENERIC_VERIFY_V2: GUID = GUID::from_u128(0x00aac56b_cd44_11d0_8cc2_00c04fc295ee);
const DRIVER_VERIFY: GUID = GUID::from_u128(0xf750e6c3_38ee_11d1_85e5_00c04fc295ee);

struct State {
    done: HashMap<String, String>,
    queue: VecDeque<String>,
}

fn state() -> &'static (Mutex<State>, Condvar) {
    static S: OnceLock<(Mutex<State>, Condvar)> = OnceLock::new();
    S.get_or_init(|| {
        std::thread::spawn(worker);
        (Mutex::new(State { done: HashMap::new(), queue: VecDeque::new() }), Condvar::new())
    })
}

fn worker() {
    let (m, cv) = state();
    loop {
        let path = {
            let mut s = m.lock().unwrap();
            loop {
                if let Some(p) = s.queue.pop_front() {
                    break p;
                }
                s = cv.wait(s).unwrap();
            }
        };
        let r = unsafe { verify(&path) };
        m.lock().unwrap().done.insert(path, r);
    }
}

/// "(Verified) Signer", "(No signature)" ... or None while still being checked.
pub fn status(path: &str) -> Option<String> {
    if path.is_empty() {
        return Some(String::new());
    }
    let (m, cv) = state();
    let mut s = m.lock().unwrap();
    if let Some(r) = s.done.get(path) {
        return Some(r.clone());
    }
    if !s.queue.iter().any(|p| p == path) {
        s.queue.push_back(path.to_string());
        cv.notify_one();
    }
    None
}

unsafe fn signer(state: HANDLE) -> String {
    let prov = WTHelperProvDataFromStateData(state);
    if prov.is_null() {
        return String::new();
    }
    let sgnr = WTHelperGetProvSignerFromChain(prov, 0, 0, 0);
    if sgnr.is_null() || (*sgnr).csCertChain == 0 || (*sgnr).pasCertChain.is_null() {
        return String::new();
    }
    let cert = (*(*sgnr).pasCertChain).pCert;
    let mut buf = [0u16; 256];
    let n = CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, null(), buf.as_mut_ptr(), 256);
    if n > 1 {
        String::from_utf16_lossy(&buf[..n as usize - 1])
    } else {
        String::new()
    }
}

/// Runs WinVerifyTrust and returns (result, signer).
unsafe fn trust(data: &mut WINTRUST_DATA, action: &GUID) -> (i32, String) {
    data.cbStruct = std::mem::size_of::<WINTRUST_DATA>() as u32;
    data.dwUIChoice = WTD_UI_NONE;
    data.fdwRevocationChecks = WTD_REVOKE_NONE;
    data.dwStateAction = WTD_STATEACTION_VERIFY;
    data.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE;
    let mut act = *action;
    let r = WinVerifyTrust(INVALID_HANDLE_VALUE as HWND, &mut act, data as *mut _ as _);
    let who = if r == 0 { signer(data.hWVTStateData) } else { String::new() };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    WinVerifyTrust(INVALID_HANDLE_VALUE as HWND, &mut act, data as *mut _ as _);
    (r, who)
}

/// Synchronous check (used by the MCP server).
pub fn verify_now(path: &str) -> String {
    unsafe { verify(path) }
}

unsafe fn verify(path: &str) -> String {
    let wp = w(path);
    let mut fi: WINTRUST_FILE_INFO = std::mem::zeroed();
    fi.cbStruct = std::mem::size_of::<WINTRUST_FILE_INFO>() as u32;
    fi.pcwszFilePath = wp.as_ptr();
    let mut data: WINTRUST_DATA = std::mem::zeroed();
    data.dwUnionChoice = WTD_CHOICE_FILE;
    data.Anonymous.pFile = &mut fi;
    let (r, who) = trust(&mut data, &GENERIC_VERIFY_V2);
    if r == 0 {
        return format!("(Verified) {}", who);
    }
    if r as u32 != TRUST_E_NOSIGNATURE as u32 {
        return describe(r);
    }
    match catalog(path, &wp) {
        Some(s) => s,
        None => "(No signature)".into(),
    }
}

unsafe fn catalog(path: &str, wp: &[u16]) -> Option<String> {
    let mut admin: isize = 0;
    if CryptCATAdminAcquireContext2(&mut admin, &DRIVER_VERIFY, w("SHA256").as_ptr(), null(), 0) == 0 {
        return None;
    }
    let file = CreateFileW(wp.as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, null(), OPEN_EXISTING, 0, null_mut());
    let mut out = None;
    if file != INVALID_HANDLE_VALUE {
        let mut cb = 0u32;
        CryptCATAdminCalcHashFromFileHandle2(admin, file, &mut cb, null_mut(), 0);
        let mut hash = vec![0u8; cb as usize];
        if cb > 0 && CryptCATAdminCalcHashFromFileHandle2(admin, file, &mut cb, hash.as_mut_ptr(), 0) != 0 {
            let cat = CryptCATAdminEnumCatalogFromHash(admin, hash.as_ptr(), cb, 0, null_mut());
            if cat != 0 {
                let mut ci: CATALOG_INFO = std::mem::zeroed();
                ci.cbStruct = std::mem::size_of::<CATALOG_INFO>() as u32;
                if CryptCATCatalogInfoFromContext(cat, &mut ci, 0) != 0 {
                    let tag: String = hash.iter().map(|b| format!("{:02X}", b)).collect();
                    let wtag = w(&tag);
                    let mut wci: WINTRUST_CATALOG_INFO = std::mem::zeroed();
                    wci.cbStruct = std::mem::size_of::<WINTRUST_CATALOG_INFO>() as u32;
                    wci.pcwszCatalogFilePath = ci.wszCatalogFile.as_ptr();
                    wci.pcwszMemberTag = wtag.as_ptr();
                    wci.pcwszMemberFilePath = wp.as_ptr();
                    wci.hMemberFile = file;
                    wci.pbCalculatedFileHash = hash.as_mut_ptr();
                    wci.cbCalculatedFileHash = cb;
                    wci.hCatAdmin = admin;
                    let mut data: WINTRUST_DATA = std::mem::zeroed();
                    data.dwUnionChoice = WTD_CHOICE_CATALOG;
                    data.Anonymous.pCatalog = &mut wci;
                    let (r, who) = trust(&mut data, &GENERIC_VERIFY_V2);
                    out = Some(if r == 0 { format!("(Verified) {}", who) } else { describe(r) });
                }
                CryptCATAdminReleaseCatalogContext(admin, cat, 0);
            }
        }
        CloseHandle(file);
    }
    CryptCATAdminReleaseContext(admin, 0);
    let _ = path;
    out
}

fn describe(r: i32) -> String {
    match r as u32 {
        0x800B_0100 => "(No signature)".into(),
        0x800B_0101 => "(Expired)".into(),
        0x800B_0109 => "(Untrusted root)".into(),
        0x8009_6010 => "(Bad digest)".into(),
        0x800B_0111 => "(Explicitly distrusted)".into(),
        x => format!("(Not verified, 0x{:08X})", x),
    }
}
