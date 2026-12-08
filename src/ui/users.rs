//! Users tab: logged-on sessions.
use super::listview::{Key, Row, VList, NO_COLOR};
use super::*;
use crate::sys::sessions;
use crate::{app, App};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct UsersUi {
    pub lv: VList,
    pub b_disc: HWND,
    pub b_logoff: HWND,
    pub b_msg: HWND,
}

impl UsersUi {
    pub fn new() -> Self {
        UsersUi { lv: VList::empty(), b_disc: null_mut(), b_logoff: null_mut(), b_msg: null_mut() }
    }
}

pub unsafe fn create(a: &mut App) {
    let p = a.pages[TAB_USERS];
    let x = &mut a.users_ui;
    x.lv = VList::create(p, ID_LV_USERS, false, true);
    x.lv.set_columns(&[("User", 120, false), ("ID", 35, true), ("Status", 80, false), ("Client Name", 90, false), ("Session", 80, false)]);
    x.b_disc = button(p, "&Disconnect", ID_BTN_DISCONNECT);
    x.b_logoff = button(p, "&Logoff", ID_BTN_LOGOFF);
    x.b_msg = button(p, "Send &Message...", ID_BTN_SENDMSG);
}

pub unsafe fn layout(a: &App, cx: i32, cy: i32) {
    let x = &a.users_ui;
    list_layout(x.lv.hwnd, &[], &[(x.b_disc, 75), (x.b_logoff, 75), (x.b_msg, 100)], cx, cy);
}

pub unsafe fn refresh(a: &mut App) {
    let full = a.set.full_name != 0;
    let rows = sessions::list()
        .into_iter()
        .map(|s| {
            let user = if full && !s.domain.is_empty() { format!("{}\\{}", s.domain, s.user) } else { s.user.clone() };
            Row {
                id: s.id as u64,
                keys: vec![Key::S(user.to_lowercase()), Key::N(s.id as f64), Key::S(s.status.into()), Key::S(s.client.to_lowercase()), Key::S(s.station.to_lowercase())],
                cells: vec![user, s.id.to_string(), s.status.into(), s.client, s.station],
                image: 0,
                color: NO_COLOR,
            }
        })
        .collect();
    a.users_ui.lv.update(rows);
}

fn ids(a: &App) -> Vec<u32> {
    unsafe { a.users_ui.lv.selected_ids().into_iter().map(|i| i as u32).collect() }
}

pub unsafe fn disconnect(a: &mut App) {
    let sel = ids(a);
    if sel.is_empty() || msgbox(a.hwnd, "Are you sure you want to disconnect the selected user(s)?", "Windows Task Manager", MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }
    for id in sel {
        if !sessions::disconnect(id) {
            msgbox(a.hwnd, &error_text(GetLastError()), "Windows Task Manager", MB_ICONERROR | MB_OK);
        }
    }
    refresh(a);
}

pub unsafe fn logoff(a: &mut App) {
    let sel = ids(a);
    if sel.is_empty() || msgbox(a.hwnd, "Are you sure you want to log off the selected user(s)?", "Windows Task Manager", MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }
    for id in sel {
        if !sessions::logoff(id) {
            msgbox(a.hwnd, &error_text(GetLastError()), "Windows Task Manager", MB_ICONERROR | MB_OK);
        }
    }
    refresh(a);
}

pub unsafe fn send_message(a: &mut App) {
    if ids(a).is_empty() {
        return;
    }
    DialogBoxParamW(hinst(), 102usize as _, a.hwnd, Some(msg_dlg), 0);
}

unsafe extern "system" fn msg_dlg(h: HWND, msg: u32, wp: WPARAM, _lp: LPARAM) -> isize {
    match msg {
        WM_INITDIALOG => {
            let me = app().procs.me_full.clone();
            SetDlgItemTextW(h, 1001, w(&format!("Message from {}", me)).as_ptr());
            1
        }
        WM_COMMAND => {
            let id = (wp & 0xFFFF) as i32;
            if id == IDOK {
                let get = |cid: i32| {
                    let mut buf = vec![0u16; 4096];
                    let n = GetDlgItemTextW(h, cid, buf.as_mut_ptr(), 4096);
                    String::from_utf16_lossy(&buf[..n as usize])
                };
                let (t, m) = (get(1001), get(1002));
                for sid in ids(app()) {
                    sessions::send_message(sid, &t, &m);
                }
                EndDialog(h, 1);
            } else if id == IDCANCEL {
                EndDialog(h, 0);
            }
            1
        }
        _ => 0,
    }
}
