#![allow(non_upper_case_globals)]
use crate::win::{from_ptr, w};
use std::ptr::null_mut;
use windows_sys::Win32::System::RemoteDesktop::*;

#[derive(Clone)]
pub struct Session {
    pub id: u32,
    pub user: String,
    pub domain: String,
    pub status: &'static str,
    pub client: String,
    pub station: String,
}

unsafe fn query(id: u32, class: WTS_INFO_CLASS) -> String {
    let mut p: *mut u16 = null_mut();
    let mut n = 0u32;
    if WTSQuerySessionInformationW(null_mut(), id, class, &mut p as *mut _ as _, &mut n) == 0 || p.is_null() {
        return String::new();
    }
    let s = from_ptr(p);
    WTSFreeMemory(p as _);
    s
}

pub fn list() -> Vec<Session> {
    let mut out = Vec::new();
    unsafe {
        let mut p: *mut WTS_SESSION_INFOW = null_mut();
        let mut count = 0u32;
        if WTSEnumerateSessionsW(null_mut(), 0, 1, &mut p, &mut count) == 0 {
            return out;
        }
        for s in std::slice::from_raw_parts(p, count as usize) {
            let user = query(s.SessionId, WTSUserName);
            if user.is_empty() {
                continue;
            }
            out.push(Session {
                id: s.SessionId,
                domain: query(s.SessionId, WTSDomainName),
                client: query(s.SessionId, WTSClientName),
                station: from_ptr(s.pWinStationName),
                status: match s.State {
                    WTSActive => "Active",
                    WTSConnected => "Connected",
                    WTSConnectQuery => "Connecting",
                    WTSShadow => "Shadowing",
                    WTSDisconnected => "Disconnected",
                    WTSIdle => "Idle",
                    WTSListen => "Listening",
                    WTSReset => "Resetting",
                    _ => "Down",
                },
                user,
            });
        }
        WTSFreeMemory(p as _);
    }
    out
}

pub unsafe fn disconnect(id: u32) -> bool {
    WTSDisconnectSession(null_mut(), id, 0) != 0
}

pub unsafe fn logoff(id: u32) -> bool {
    WTSLogoffSession(null_mut(), id, 0) != 0
}

pub unsafe fn send_message(id: u32, title: &str, text: &str) -> bool {
    let mut t = w(title);
    let mut m = w(text);
    let mut resp = 0;
    WTSSendMessageW(
        null_mut(),
        id,
        t.as_mut_ptr() as _,
        ((t.len() - 1) * 2) as u32,
        m.as_mut_ptr() as _,
        ((m.len() - 1) * 2) as u32,
        0x40, // MB_ICONINFORMATION | MB_OK
        0,
        &mut resp,
        0,
    ) != 0
}
