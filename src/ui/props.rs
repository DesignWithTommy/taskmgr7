//! Process Properties window: Image, Threads, TCP/IP, Environment, Security.
//! One top-level window per process; Threads and TCP/IP refresh every second.
use super::listview::{Key, Row, VList, NO_COLOR};
use super::theme;
use crate::app;
use crate::sys::modules::{self, Module};
use crate::sys::process::{version_value, Proc};
use crate::sys::{procinfo, verify};
use crate::win::*;
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "TM7Props";
const TABS: [&str; 5] = ["Image", "Threads", "TCP/IP", "Environment", "Security"];
const ID_OK: usize = 1;
const WM_REFRESH: u32 = WM_APP + 10;

struct Props {
    hwnd: HWND,
    tab: HWND,
    ok: HWND,
    lists: Vec<VList>,
    p: Proc,
    parent: String,
    mods: Vec<Module>,
    starts: HashMap<u32, usize>,
    prev: HashMap<u32, i64>,
    cur: usize,
    cwd: String,
}

pub unsafe fn register() {
    let cls = w(CLASS);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(proc_),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst(),
        hIcon: null_mut(),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: cls.as_ptr(),
        hIconSm: null_mut(),
    };
    RegisterClassExW(&wc);
}

/// Open (or bring forward) the Properties window of `p`.

pub unsafe fn open(owner: HWND, p: &Proc) {
    let title = format!("{}:{} Properties", p.name, p.pid);
    let existing = FindWindowW(w(CLASS).as_ptr(), w(&title).as_ptr());
    if !existing.is_null() {
        SetForegroundWindow(existing);
        return;
    }
    let a = app();
    let parent = a
        .procs
        .list
        .iter()
        .find(|q| q.pid == p.ppid && q.create <= p.create)
        .map(|q| format!("{}({})", q.name, q.pid))
        .unwrap_or_else(|| format!("<Non-existent Process>({})", p.ppid));
    let st = Box::new(Props {
        hwnd: null_mut(),
        tab: null_mut(),
        ok: null_mut(),
        lists: Vec::new(),
        p: p.clone(),
        parent,
        mods: modules::list(p.pid),
        starts: HashMap::new(),
        prev: HashMap::new(),
        cur: 0,
        cwd: String::new(),
    });
    let ptr = Box::into_raw(st);
    let mut r: RECT = std::mem::zeroed();
    GetWindowRect(owner, &mut r);
    let h = CreateWindowExW(
        0,
        w(CLASS).as_ptr(),
        w(&title).as_ptr(),
        WS_OVERLAPPEDWINDOW,
        r.left + s(30),
        r.top + s(30),
        s(500),
        s(520),
        null_mut(),
        null_mut(),
        hinst(),
        ptr as _,
    );
    if h.is_null() {
        return;
    }
    let icon = send(owner, WM_GETICON, ICON_SMALL as usize, 0);
    send(h, WM_SETICON, ICON_SMALL as usize, icon);
    ShowWindow(h, SW_SHOW);
}

unsafe fn state(h: HWND) -> Option<&'static mut Props> {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Props;
    if p.is_null() {
        None
    } else {
        Some(&mut *p)
    }
}

unsafe fn create(x: &mut Props) {
    let h = x.hwnd;
    x.tab = child("SysTabControl32", "", WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS, 0, h, 0);
    for (i, t) in TABS.iter().enumerate() {
        let mut tw = w(t);
        let mut it: TCITEMW = std::mem::zeroed();
        it.mask = TCIF_TEXT;
        it.pszText = tw.as_mut_ptr();
        send(x.tab, TCM_INSERTITEMW, i, &it as *const _ as isize);
    }
    theme::subclass_tab(x.tab);
    let cols: [&[(&str, i32, bool)]; 5] = [
        &[("Property", 120, false), ("Value", 330, false)],
        &[("TID", 55, true), ("CPU", 45, true), ("Start Address", 200, false), ("Priority", 55, true), ("Context Switches", 100, true), ("State", 90, false)],
        &[("Protocol", 60, false), ("Local Address", 150, false), ("Remote Address", 150, false), ("State", 90, false)],
        &[("Variable", 150, false), ("Value", 300, false)],
        &[("Name", 300, false), ("Flags", 150, false)],
    ];
    for c in cols {
        let mut lv = VList::create(h, 0, true, false);
        // Lists sit above the tab control so they paint over its body.
        SetWindowPos(lv.hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        lv.set_columns(c);
        theme::style_list(lv.hwnd);
        ShowWindow(lv.hwnd, SW_HIDE);
        x.lists.push(lv);
    }
    x.ok = button(h, "OK", ID_OK);
    send(x.ok, BM_SETSTYLE, BS_DEFPUSHBUTTON as usize, 1);
    theme::style_button(x.ok);
    theme::title_bar(h);
    fill_static(x);
    tick(x);
    show_tab(x, 0);
    app().procs.watch.push(x.p.pid);

}

unsafe fn layout(x: &Props) {
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(x.hwnd, &mut rc);
    let m = s(7);
    let bh = s(23);
    let tab_h = rc.bottom - 3 * m - bh;
    place(x.tab, m, m, rc.right - 2 * m, tab_h);
    let mut r = RECT { left: m, top: m, right: rc.right - m, bottom: m + tab_h };
    send(x.tab, TCM_ADJUSTRECT, 0, &mut r as *mut _ as isize);
    for lv in &x.lists {
        place(lv.hwnd, r.left + s(4), r.top + s(4), r.right - r.left - s(8), r.bottom - r.top - s(8));
    }
    place(x.ok, rc.right - m - s(75), rc.bottom - m - bh, s(75), bh);
}

unsafe fn show_tab(x: &mut Props, i: usize) {
    x.cur = i;
    for (k, lv) in x.lists.iter().enumerate() {
        ShowWindow(lv.hwnd, if k == i { SW_SHOW } else { SW_HIDE });
    }
}

fn kv(rows: Vec<(String, String)>) -> Vec<Row> {
    rows.into_iter()
        .enumerate()
        .map(|(i, (k, v))| Row { id: i as u64, keys: vec![Key::S(k.to_lowercase()), Key::S(v.to_lowercase())], cells: vec![k, v], image: 0, color: NO_COLOR })
        .collect()
}

fn filetime_text(ft: i64) -> String {
    unsafe {
        use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
        let f = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
        let mut utc = std::mem::zeroed();
        let mut loc = std::mem::zeroed();
        if ft == 0 || FileTimeToSystemTime(&f, &mut utc) == 0 || SystemTimeToTzSpecificLocalTime(null(), &utc, &mut loc) == 0 {
            return String::new();
        }
        format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", loc.wYear, loc.wMonth, loc.wDay, loc.wHour, loc.wMinute, loc.wSecond)
    }
}

unsafe fn image_rows(x: &Props, cwd: &str) -> Vec<Row> {
    let p = &x.p;
    let v = |k: &str| if p.path.is_empty() { String::new() } else { version_value(&p.path, k) };
    let signer = verify::status(&p.path).unwrap_or_else(|| "Verifying...".into());
    kv(vec![
        ("Image".into(), p.name.clone()),
        ("Description".into(), v("FileDescription")),
        ("Company".into(), v("CompanyName")),
        ("Version".into(), v("FileVersion")),
        ("Verified Signer".into(), signer),
        ("Path".into(), p.path.clone()),
        ("Command line".into(), p.cmdline.clone()),
        ("Current directory".into(), cwd.to_string()),
        ("Parent".into(), x.parent.clone()),
        ("User".into(), p.full_user.clone()),
        ("Started".into(), filetime_text(p.create)),
        ("Architecture".into(), if p.wow64 { "32-bit" } else { "64-bit" }.into()),
        ("PID".into(), p.pid.to_string()),
        ("Session".into(), p.session.to_string()),
    ])
}

/// Tabs that do not change while the window is open.
unsafe fn fill_static(x: &mut Props) {
    let (env, cwd) = procinfo::environment(x.p.pid);
    let rows = image_rows(x, &cwd);
    x.lists[0].update(rows);
    x.lists[3].update(kv(env));
    x.lists[4].update(kv(procinfo::security(x.p.pid)));
    x.cwd = cwd;
}


fn state_name(st: u32, reason: u32) -> String {
    match st {
        0 => "Initialized".into(),
        1 => "Ready".into(),
        2 => "Running".into(),
        3 => "Standby".into(),
        4 => "Terminated".into(),
        5 => {
            let r = match reason {
                5 | 12 => "Suspended",
                6 | 13 => "UserRequest",
                15 => "EventPairLow",
                0 | 7 => "Executive",
                1 | 8 => "FreePage",
                2 | 9 => "PageIn",
                3 | 10 => "PoolAllocation",
                4 | 11 => "DelayExecution",
                14 => "EventPairHigh",
                16 => "LpcReceive",
                17 => "LpcReply",
                18 => "VirtualMemory",
                19 => "PageOut",
                31 => "WrQueue",
                34 => "WrAlertByThreadId",
                _ => "",
            };
            if r.is_empty() { "Wait".into() } else { format!("Wait:{}", r) }
        }
        6 => "Transition".into(),
        7 => "DeferredReady".into(),
        _ => String::new(),
    }
}

/// Live tabs: Threads, TCP/IP, and the signer line once verified.
unsafe fn tick(x: &mut Props) {
    let a = app();
    let total = a.cpu.delta_all.max(1) as f64;
    let mut rows = Vec::new();
    if let Some(ts) = a.procs.threads.get(&x.p.pid) {
        for t in ts {
            let start = *x.starts.entry(t.tid).or_insert_with(|| procinfo::thread_start(t.tid));
            let prev = x.prev.insert(t.tid, t.time);
            let cpu = prev.map(|p| ((t.time - p).max(0) as f64 / total * 100.0) as f32).unwrap_or(0.0);
            let cpu_s = if cpu >= 0.01 { format!("{:.2}", cpu) } else { String::new() };
            let sym = modules::symbol(&x.mods, start);
            let st = state_name(t.state, t.wait_reason);
            rows.push(Row {
                id: t.tid as u64,
                cells: vec![t.tid.to_string(), cpu_s, sym.clone(), t.prio.to_string(), thousands(t.switches as u64), st.clone()],
                keys: vec![Key::N(t.tid as f64), Key::N(cpu as f64), Key::S(sym.to_lowercase()), Key::N(t.prio as f64), Key::N(t.switches as f64), Key::S(st)],
                image: 0,
                color: NO_COLOR,
            });
        }
    }
    x.lists[1].update(rows);
    let conns = procinfo::connections(Some(x.p.pid));
    let rows = conns
        .into_iter()
        .map(|c| {
            let id = crate::sys::hash(&format!("{}{}{}", c.proto, c.local, c.remote));
            Row {
                id,
                keys: vec![Key::S(c.proto.into()), Key::S(c.local.clone()), Key::S(c.remote.clone()), Key::S(c.state.into())],
                cells: vec![c.proto.into(), c.local, c.remote, c.state.into()],
                image: 0,
                color: NO_COLOR,
            }
        })
        .collect();
    x.lists[2].update(rows);
    let cwd = x.cwd.clone();
    let rows = image_rows(x, &cwd);
    x.lists[0].update(rows);
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lp as *const CREATESTRUCTW);
        let x = cs.lpCreateParams as *mut Props;
        (*x).hwnd = h;
        SetWindowLongPtrW(h, GWLP_USERDATA, x as isize);
        return DefWindowProcW(h, msg, wp, lp);
    }
    let Some(x) = state(h) else { return DefWindowProcW(h, msg, wp, lp) };
    match msg {
        WM_CREATE => {
            create(x);
            0
        }
        WM_SIZE => {
            layout(x);
            0
        }
        WM_GETMINMAXINFO => {
            (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: s(360), y: s(300) };
            0
        }
        WM_ERASEBKGND => {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(h, &mut rc);
            FillRect(wp as HDC, &rc, theme::face_brush());
            1
        }
        WM_REFRESH => {
            tick(x);
            0
        }
        WM_COMMAND => {
            if wp & 0xFFFF == ID_OK || wp & 0xFFFF == IDCANCEL as usize {
                DestroyWindow(h);
            }
            0
        }
        WM_NOTIFY => {
            let nm = &*(lp as *const NMHDR);
            if nm.hwndFrom == x.tab && nm.code == TCN_SELCHANGE as u32 {
                show_tab(x, send(x.tab, TCM_GETCURSEL, 0, 0) as usize);
                return 0;
            }
            if let Some(lv) = x.lists.iter_mut().find(|l| l.hwnd == nm.hwndFrom) {
                if nm.code == LVN_GETDISPINFOW as u32 {
                    lv.dispinfo(lp as *mut NMLVDISPINFOW);
                } else if nm.code == LVN_COLUMNCLICK as u32 {
                    lv.column_click((*(lp as *const NMLISTVIEW)).iSubItem as usize);
                }
            }
            0
        }
        WM_KEYDOWN if wp == 0x1B => {
            DestroyWindow(h);
            0
        }
        WM_DESTROY => {
            let a = app();
            if let Some(i) = a.procs.watch.iter().position(|&p| p == x.p.pid) {
                a.procs.watch.remove(i);
            }
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            drop(Box::from_raw(x as *mut Props));
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// Called after each sample: refresh every open Properties window.
pub unsafe fn refresh_all() {
    let cls = w(CLASS);
    let mut h: HWND = null_mut();
    loop {
        h = FindWindowExW(null_mut(), h, cls.as_ptr(), null());
        if h.is_null() {
            break;
        }
        SendMessageW(h, WM_REFRESH, 0, 0);
    }
}
