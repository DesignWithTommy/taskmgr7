//! Applications tab: top-level windows with Running / Not Responding.
use super::listview::{Key, Row, VList, NO_COLOR};
use super::*;
use crate::{app, App};
use std::collections::HashMap;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct Apps {
    pub lv: VList,
    pub b_end: HWND,
    pub b_switch: HWND,
    pub b_new: HWND,
    il_small: HIMAGELIST,
    il_large: HIMAGELIST,
    icons: HashMap<isize, i32>,
}

impl Apps {
    pub fn new() -> Self {
        Apps {
            lv: VList::empty(),
            b_end: null_mut(),
            b_switch: null_mut(),
            b_new: null_mut(),
            il_small: 0,
            il_large: 0,
            icons: HashMap::new(),
        }
    }
}

pub unsafe fn create(a: &mut App) {
    let p = a.pages[TAB_APPS];
    let x = &mut a.apps;
    x.lv = VList::create(p, ID_LV_APPS, false, false);
    x.lv.set_columns(&[("Task", 260, false), ("Status", 90, false)]);
    let sm = GetSystemMetrics(SM_CXSMICON);
    let lg = GetSystemMetrics(SM_CXICON);
    x.il_small = ImageList_Create(sm, sm, ILC_COLOR32 | ILC_MASK, 16, 16);
    x.il_large = ImageList_Create(lg, lg, ILC_COLOR32 | ILC_MASK, 16, 16);
    send(x.lv.hwnd, LVM_SETIMAGELIST, LVSIL_SMALL as usize, x.il_small as isize);
    send(x.lv.hwnd, LVM_SETIMAGELIST, LVSIL_NORMAL as usize, x.il_large as isize);
    x.b_end = button(p, "&End Task", ID_BTN_ENDTASK);
    x.b_switch = button(p, "&Switch To", ID_BTN_SWITCH);
    x.b_new = button(p, "&New Task...", ID_BTN_NEWTASK);
    set_view(a);
}

pub unsafe fn layout(a: &App, cx: i32, cy: i32) {
    let x = &a.apps;
    list_layout(x.lv.hwnd, &[], &[(x.b_end, 75), (x.b_switch, 75), (x.b_new, 75)], cx, cy);
}

pub unsafe fn set_view(a: &App) {
    let v = match a.set.apps_view {
        0 => LV_VIEW_ICON,
        1 => LV_VIEW_SMALLICON,
        _ => LV_VIEW_DETAILS,
    };
    send(a.apps.lv.hwnd, LVM_SETVIEW, v as usize, 0);
}

unsafe extern "system" fn enum_cb(h: HWND, lp: LPARAM) -> BOOL {
    let v = &mut *(lp as *mut Vec<HWND>);
    if IsWindowVisible(h) == 0 || !GetWindow(h, GW_OWNER).is_null() || h == app().hwnd {
        return 1;
    }
    if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
        return 1;
    }
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as _, 4);
    if cloaked != 0 {
        return 1;
    }
    if GetWindowTextLengthW(h) == 0 {
        return 1;
    }
    v.push(h);
    1
}

pub unsafe fn title(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = GetWindowTextW(h, buf.as_mut_ptr(), 512);
    String::from_utf16_lossy(&buf[..n as usize])
}

unsafe fn window_icon(h: HWND, big: bool) -> HICON {
    let mut r: usize = 0;
    let kinds: &[usize] = if big { &[ICON_BIG as usize] } else { &[ICON_SMALL2 as usize, ICON_SMALL as usize] };
    for &k in kinds {
        SendMessageTimeoutW(h, WM_GETICON, k, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK, 50, &mut r);
        if r != 0 {
            return r as HICON;
        }
    }
    r = GetClassLongPtrW(h, if big { GCLP_HICON } else { GCLP_HICONSM });
    if r == 0 {
        r = GetClassLongPtrW(h, GCLP_HICON);
    }
    if r != 0 {
        return r as HICON;
    }
    LoadIconW(null_mut(), IDI_APPLICATION)
}

unsafe fn icon_index(x: &mut Apps, h: HWND) -> i32 {
    if let Some(&i) = x.icons.get(&(h as isize)) {
        return i;
    }
    let i = ImageList_ReplaceIcon(x.il_small, -1, window_icon(h, false));
    ImageList_ReplaceIcon(x.il_large, -1, window_icon(h, true));
    x.icons.insert(h as isize, i);
    i
}

pub unsafe fn refresh(a: &mut App) {
    let mut wins: Vec<HWND> = Vec::new();
    EnumWindows(Some(enum_cb), &mut wins as *mut _ as isize);
    let x = &mut a.apps;
    if x.icons.len() > 256 {
        ImageList_Remove(x.il_small, -1);
        ImageList_Remove(x.il_large, -1);
        x.icons.clear();
    }
    let mut rows = Vec::with_capacity(wins.len());
    for h in wins {
        let t = title(h);
        if t == "Program Manager" {
            continue;
        }
        let status = if IsHungAppWindow(h) != 0 { "Not Responding" } else { "Running" };
        rows.push(Row {
            id: h as u64,
            keys: vec![Key::S(t.to_lowercase()), Key::S(status.into())],
            cells: vec![t, status.into()],
            image: icon_index(x, h),
            color: NO_COLOR,
        });
    }
    x.lv.update(rows);
}

pub unsafe fn selected(a: &App) -> Vec<HWND> {
    a.apps.lv.selected_ids().into_iter().map(|id| id as HWND).collect()
}

pub unsafe fn switch_to(a: &App) {
    if let Some(&h) = selected(a).first() {
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h);
        if a.set.min_on_use != 0 {
            ShowWindow(a.hwnd, SW_MINIMIZE);
        }
    }
}

pub unsafe fn end_task(a: &App) {
    for h in selected(a) {
        PostMessageW(h, WM_CLOSE, 0, 0);
    }
}

pub unsafe fn window_cmd(a: &App, id: usize) {
    let sel = selected(a);
    if sel.is_empty() {
        return;
    }
    match id {
        IDM_TILEH | IDM_TILEV => {
            let how = if id == IDM_TILEH { MDITILE_HORIZONTAL } else { MDITILE_VERTICAL };
            TileWindows(null_mut(), how, std::ptr::null(), sel.len() as u32, sel.as_ptr());
        }
        IDM_CASCADE => {
            CascadeWindows(null_mut(), MDITILE_ZORDER, std::ptr::null(), sel.len() as u32, sel.as_ptr());
        }
        IDM_WMIN | CM_MIN => sel.iter().for_each(|&h| {
            ShowWindow(h, SW_MINIMIZE);
        }),
        IDM_WMAX | CM_MAX => sel.iter().for_each(|&h| {
            ShowWindow(h, SW_MAXIMIZE);
        }),
        IDM_FRONT | CM_FRONT => {
            let h = sel[0];
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            SetWindowPos(h, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        _ => {}
    }
}

pub unsafe fn process_of(h: HWND) -> u32 {
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    pid
}
