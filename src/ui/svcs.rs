//! Services tab.
use super::listview::{Key, Row, VList, NO_COLOR};
use super::*;
use crate::App;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct SvcsUi {
    pub lv: VList,
    pub b_services: HWND,
}

impl SvcsUi {
    pub fn new() -> Self {
        SvcsUi { lv: VList::empty(), b_services: null_mut() }
    }
}

pub unsafe fn create(a: &mut App) {
    let p = a.pages[TAB_SVCS];
    a.svcs_ui.lv = VList::create(p, ID_LV_SVCS, false, true);
    a.svcs_ui.lv.set_columns(&[("Name", 110, false), ("PID", 45, true), ("Description", 180, false), ("Status", 60, false), ("Group", 130, false)]);
    a.svcs_ui.lv.sort_col = Some(0);
    a.svcs_ui.b_services = button(p, "&Services...", ID_BTN_SERVICES);
}

pub unsafe fn layout(a: &App, cx: i32, cy: i32) {
    list_layout(a.svcs_ui.lv.hwnd, &[], &[(a.svcs_ui.b_services, 85)], cx, cy);
}

pub unsafe fn refresh(a: &mut App) {
    a.svcs.sample();
    let rows = a
        .svcs
        .list
        .iter()
        .map(|s| Row {
            id: crate::sys::hash(&s.name),
            cells: vec![
                s.name.clone(),
                if s.pid == 0 { String::new() } else { s.pid.to_string() },
                s.display.clone(),
                s.status().into(),
                s.group.clone(),
            ],
            keys: vec![
                Key::S(s.name.to_lowercase()),
                Key::N(s.pid as f64),
                Key::S(s.display.to_lowercase()),
                Key::S(s.status().into()),
                Key::S(s.group.to_lowercase()),
            ],
            image: 0,
            color: NO_COLOR,
        })
        .collect();
    a.svcs_ui.lv.update(rows);
}

pub unsafe fn selected(a: &App) -> Option<crate::sys::services::Svc> {
    let id = *a.svcs_ui.lv.selected_ids().first()?;
    a.svcs.list.iter().find(|s| crate::sys::hash(&s.name) == id).cloned()
}

pub unsafe fn select_pid(a: &App, pid: u32) {
    let ids: Vec<u64> = a.svcs.list.iter().filter(|s| s.pid == pid && pid != 0).map(|s| crate::sys::hash(&s.name)).collect();
    a.svcs_ui.lv.select_ids(&ids);
}

pub unsafe fn context_menu(a: &App, x: i32, y: i32) {
    let Some(s) = selected(a) else { return };
    let m = CreatePopupMenu();
    AppendMenuW(m, MF_STRING, CM_SVC_START, crate::win::w("&Start Service").as_ptr());
    AppendMenuW(m, MF_STRING, CM_SVC_STOP, crate::win::w("S&top Service").as_ptr());
    AppendMenuW(m, MF_STRING, CM_SVC_GOTOPROC, crate::win::w("&Go to Process").as_ptr());
    let running = s.state == windows_sys::Win32::System::Services::SERVICE_RUNNING;
    EnableMenuItem(m, CM_SVC_START as u32, if running { MF_GRAYED } else { MF_ENABLED });
    EnableMenuItem(m, CM_SVC_STOP as u32, if running { MF_ENABLED } else { MF_GRAYED });
    EnableMenuItem(m, CM_SVC_GOTOPROC as u32, if s.pid != 0 { MF_ENABLED } else { MF_GRAYED });
    TrackPopupMenuEx(m, TPM_RIGHTBUTTON, x, y, a.hwnd, null());
    DestroyMenu(m);
}

pub unsafe fn control(a: &mut App, start: bool) {
    let Some(s) = selected(a) else { return };
    if let Err(e) = crate::sys::services::control(&s.name, start) {
        crate::win::msgbox(a.hwnd, &crate::win::error_text(e), "Windows Task Manager", MB_ICONERROR | MB_OK);
    }
    refresh(a);
}

pub unsafe fn open_services() {
    ShellExecuteW(null_mut(), crate::win::w("open").as_ptr(), crate::win::w("services.msc").as_ptr(), null(), null(), SW_SHOWNORMAL);
}
