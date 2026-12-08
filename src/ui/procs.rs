//! Processes tab with the Select Columns dialog.
use super::listview::{Key, Row, VList, NO_COLOR};
use crate::sys::handles::Resolver;
use std::collections::HashSet;
use super::*;
use crate::sys::process::Proc;
use crate::{app, App};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct PCol {
    pub header: &'static str,
    pub width: i32,
    pub right: bool,
}

const fn c(header: &'static str, width: i32, right: bool) -> PCol {
    PCol { header, width, right }
}

/// Optional columns, in display order; index = checkbox id - 1000 in the dialog.
pub const PCOLS: [PCol; 29] = [
    c("PID", 40, true),
    c("User Name", 75, false),
    c("Session ID", 65, true),
    c("CPU", 32, true),
    c("CPU Time", 65, true),
    c("Working Set (Memory)", 125, true),
    c("Peak Working Set (Memory)", 150, true),
    c("Working Set Delta (Memory)", 150, true),
    c("RAM", 70, true),
    c("Commit Size", 80, true),
    c("Paged Pool", 75, true),
    c("NP Pool", 60, true),
    c("Page Faults", 75, true),
    c("PF Delta", 60, true),
    c("Base Pri", 75, false),
    c("Handles", 55, true),
    c("Threads", 55, true),
    c("USER Objects", 80, true),
    c("GDI Objects", 75, true),
    c("I/O Reads", 70, true),
    c("I/O Writes", 70, true),
    c("I/O Other", 70, true),
    c("I/O Read Bytes", 95, true),
    c("I/O Write Bytes", 95, true),
    c("I/O Other Bytes", 95, true),
    c("Image Path Name", 200, false),
    c("Command Line", 250, false),
    c("Description", 160, false),
    c("Verified Signer", 170, false),
];

pub const DEFAULT_COLS: u64 = (1 << 1) | (1 << 3) | (1 << 8) | (1 << 27);

pub struct ProcsUi {
    pub lv: VList,
    pub lower: VList,
    lower_kind: u8,
    resolver: Option<Resolver>,
    svc_pids: HashSet<u32>,
    svc_tick: u32,
    pub b_all: HWND,
    pub b_end: HWND,
    pub cols: Vec<usize>,
}

impl ProcsUi {
    pub fn new() -> Self {
        ProcsUi {
            lv: VList::empty(),
            lower: VList::empty(),
            lower_kind: 0,
            resolver: None,
            svc_pids: HashSet::new(),
            svc_tick: 0,
            b_all: null_mut(),
            b_end: null_mut(),
            cols: Vec::new(),
        }
    }
}

pub unsafe fn create(a: &mut App) {
    let p = a.pages[TAB_PROCS];
    a.procs_ui.lv = VList::create(p, ID_LV_PROCS, true, true);
    a.procs_ui.lower = VList::create(p, ID_LV_LOWER, true, true);
    apply_lower(a);
    let text = "Show processes from all users";
    if a.is_admin {
        a.procs_ui.b_all = child("BUTTON", text, WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX as u32, 0, p, ID_BTN_ALLUSERS);
        send(a.procs_ui.b_all, BM_SETCHECK, a.set.all_users as usize, 0);
    } else {
        a.procs_ui.b_all = button(p, text, ID_BTN_ALLUSERS);
        send(a.procs_ui.b_all, BCM_SETSHIELD, 0, 1);
    }
    a.procs_ui.b_end = button(p, "&End Process", ID_BTN_ENDPROC);
    apply_columns(a);
}

pub unsafe fn apply_columns(a: &mut App) {
    let x = &mut a.procs_ui;
    x.cols = (0..PCOLS.len()).filter(|i| a.set.proc_cols & (1 << i) != 0).collect();
    let mut cols: Vec<(&str, i32, bool)> = vec![("Image Name", 110, false)];
    cols.extend(x.cols.iter().map(|&i| (PCOLS[i].header, PCOLS[i].width, PCOLS[i].right)));
    x.lv.set_columns(&cols);
    x.lv.sort_col = None;
}

pub unsafe fn layout(a: &App, cx: i32, cy: i32) {
    let x = &a.procs_ui;
    list_layout(x.lv.hwnd, &[(x.b_all, 200)], &[(x.b_end, 85)], cx, cy);
    if a.set.lower != 0 {
        // Split the list area: processes on top, handles/DLLs below.
        let (m, gap) = (s(7), s(6));
        let lh = cy - 2 * m - gap - s(23);
        let top = lh * 6 / 10;
        place(x.lv.hwnd, m, m, cx - 2 * m, top);
        place(x.lower.hwnd, m, m + top + s(4), cx - 2 * m, lh - top - s(4));
    }
}

/// Show/hide the lower pane and set its columns for the current view.
pub unsafe fn apply_lower(a: &mut App) {
    let x = &mut a.procs_ui;
    let kind = a.set.lower;
    ShowWindow(x.lower.hwnd, if kind != 0 { SW_SHOWNA } else { SW_HIDE });
    if kind != 0 && kind != x.lower_kind {
        if kind == 1 {
            x.lower.set_columns(&[("Type", 85, false), ("Name", 330, false), ("Handle", 70, true), ("Access", 85, true)]);
        } else {
            x.lower.set_columns(&[("Name", 120, false), ("Description", 180, false), ("Base", 115, true), ("Size", 75, true), ("Path", 320, false)]);
        }
        x.lower.sort_col = None;
    }
    x.lower_kind = kind;
}

// Row highlight colors (light, dark).
const C_OWN: (u32, u32) = (rgb(208, 224, 255), rgb(28, 48, 88));
const C_SVC: (u32, u32) = (rgb(255, 208, 224), rgb(88, 36, 56));
const C_NET: (u32, u32) = (rgb(255, 255, 160), rgb(78, 78, 20));
const C_SUSP: (u32, u32) = (rgb(192, 192, 192), rgb(72, 72, 72));
const C_NEW: (u32, u32) = (rgb(128, 255, 128), rgb(20, 100, 20));
const C_DIE: (u32, u32) = (rgb(255, 128, 128), rgb(120, 28, 28));

fn color_of(p: &Proc, svc: &HashSet<u32>, me: &str) -> u32 {
    let c = if p.dying {
        C_DIE
    } else if p.is_new {
        C_NEW
    } else if p.suspended {
        C_SUSP
    } else if p.dotnet {
        C_NET
    } else if svc.contains(&p.pid) {
        C_SVC
    } else if !p.full_user.is_empty() && p.full_user == me {
        C_OWN
    } else {
        return NO_COLOR;
    };
    if super::theme::dark() { c.1 } else { c.0 }
}

/// Depth-first order by parent, children in creation order.
fn tree_order<'a>(list: &[&'a Proc]) -> Vec<(&'a Proc, usize)> {
    let mut by_create: Vec<&'a Proc> = list.to_vec();
    by_create.sort_by_key(|p| (p.create, p.pid));
    let parent_of = |p: &Proc| -> Option<usize> {
        if p.pid == p.ppid || p.pid <= 4 {
            return None;
        }
        by_create.iter().position(|q| q.pid == p.ppid && q.create <= p.create && !q.dying)
    };
    let parents: Vec<Option<usize>> = by_create.iter().map(|p| parent_of(p)).collect();
    let mut out = Vec::with_capacity(by_create.len());
    fn walk<'a>(i: usize, d: usize, all: &[&'a Proc], parents: &[Option<usize>], out: &mut Vec<(&'a Proc, usize)>) {
        out.push((all[i], d));
        for (j, p) in parents.iter().enumerate() {
            if *p == Some(i) && j != i {
                walk(j, d + 1, all, parents, out);
            }
        }
    }
    for i in 0..by_create.len() {
        if parents[i].is_none() {
            walk(i, 0, &by_create, &parents, &mut out);
        }
    }
    out
}

fn hms(t100ns: i64) -> String {
    let s = t100ns / 10_000_000;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn pri_name(p: i32) -> &'static str {
    match p {
        0..=4 => "Low",
        5..=6 => "Below Normal",
        7..=8 => "Normal",
        9..=10 => "Above Normal",
        11..=15 => "High",
        _ => "Realtime",
    }
}

fn signed_kb(d: i64) -> String {
    let k = d / 1024;
    if k < 0 {
        format!("-{} K", crate::win::thousands((-k) as u64))
    } else {
        format!("{} K", crate::win::thousands(k as u64))
    }
}

fn cell(p: &Proc, i: usize, full: bool) -> (String, Key) {
    let n = |v: u64| (crate::win::thousands(v), Key::N(v as f64));
    let k = |v: u64| (crate::win::kb(v), Key::N(v as f64));
    let t = |s: &str| (s.to_string(), Key::S(s.to_lowercase()));
    match i {
        0 => (p.pid.to_string(), Key::N(p.pid as f64)),
        1 => t(if full { &p.full_user } else { &p.user }),
        2 => (p.session.to_string(), Key::N(p.session as f64)),
        3 => (format!("{:02}", (p.cpu.round() as i32).min(99)), Key::N(p.cpu as f64)),
        4 => (hms(p.cpu_time), Key::N(p.cpu_time as f64)),
        5 => k(p.ws),
        6 => k(p.peak_ws),
        7 => (signed_kb(p.ws_delta), Key::N(p.ws_delta as f64)),
        8 => k(p.private_ws),
        9 => k(p.commit),
        10 => k(p.paged),
        11 => k(p.nonpaged),
        12 => n(p.faults as u64),
        13 => n(p.fault_delta as u64),
        14 => (pri_name(p.base_pri).into(), Key::N(p.base_pri as f64)),
        15 => n(p.handles as u64),
        16 => n(p.threads as u64),
        17 => n(p.user_objs as u64),
        18 => n(p.gdi_objs as u64),
        19..=24 => n(p.io[i - 19].max(0) as u64),
        25 => t(&p.path),
        26 => t(&p.cmdline),
        27 => t(&p.desc),
        _ => t(&crate::sys::verify::status(&p.path).unwrap_or_default()),
    }
}

pub unsafe fn visible(a: &App) -> Vec<&Proc> {
    let all = a.is_admin && a.set.all_users != 0;
    a.procs.list.iter().filter(|p| all || (!p.full_user.is_empty() && p.full_user == a.procs.me_full)).collect()
}

pub unsafe fn refresh(a: &mut App) {
    let full = a.set.full_name != 0;
    let highlight = a.set.flags & crate::settings::F_HIGHLIGHT != 0;
    if highlight {
        if a.procs_ui.svc_tick % 5 == 0 {
            a.svcs.sample();
            a.procs_ui.svc_pids = a.svcs.list.iter().filter(|s| s.pid != 0).map(|s| s.pid).collect();
        }
        a.procs_ui.svc_tick += 1;
    }
    let all = a.is_admin && a.set.all_users != 0;
    let me = a.procs.me_full.clone();
    let mut shown: Vec<&Proc> = visible(a);
    if highlight {
        shown.extend(a.procs.dying.iter().filter(|p| all || (!p.full_user.is_empty() && p.full_user == me)));
    }
    let tree = a.set.tree != 0 && a.procs_ui.lv.sort_col.is_none();
    let ordered: Vec<(&Proc, usize)> = if tree { tree_order(&shown) } else { shown.iter().map(|p| (*p, 0)).collect() };
    let mut rows = Vec::with_capacity(ordered.len());
    for (p, depth) in ordered {
        let base = if p.wow64 { format!("{} *32", p.name) } else { p.name.clone() };
        let name = if tree { format!("{}{}", "   ".repeat(depth), base) } else { base.clone() };
        let mut cells = vec![name];
        let mut keys = vec![Key::S(base.to_lowercase())];
        for &i in &a.procs_ui.cols {
            let (s, k) = cell(p, i, full);
            cells.push(s);
            keys.push(k);
        }
        let color = if highlight { color_of(p, &a.procs_ui.svc_pids, &me) } else { NO_COLOR };
        rows.push(Row { id: ((p.pid as u64) << 32) ^ (p.create as u64 & 0xFFFF_FFFF), cells, keys, image: 0, color });
    }
    a.procs_ui.lv.update(rows);
    refresh_lower(a);
}

/// Handles or DLLs of the selected process.
pub unsafe fn refresh_lower(a: &mut App) {
    if a.set.lower == 0 {
        return;
    }
    let Some(p) = selected(a) else {
        a.procs_ui.lower.update(Vec::new());
        return;
    };
    let mut rows = Vec::new();
    let t = |s: String| Key::S(s.to_lowercase());
    if a.set.lower == 1 {
        let snap = crate::sys::handles::process_handles(p.pid);
        let r = a.procs_ui.resolver.get_or_insert_with(Resolver::new);
        let live: HashSet<u32> = a.procs.list.iter().map(|q| q.pid).collect();
        r.prune(|pid| live.contains(&pid));
        let name_of = |pid: u32| a.procs.list.iter().find(|q| q.pid == pid).map(|q| q.name.clone()).unwrap_or_else(|| "<Non-existent Process>".into());
        for h in r.handles(p.pid, &snap) {
            let n = &h.named;
            let name = if n.ref_tid != 0 {
                format!("{}({}): {}", name_of(n.ref_pid), n.ref_pid, n.ref_tid)
            } else if n.ref_pid != 0 {
                format!("{}({})", name_of(n.ref_pid), n.ref_pid)
            } else {
                n.name.clone()
            };
            if name.is_empty() {
                continue; // unnamed handles are hidden, as in most handle viewers
            }
            let cells = vec![h.type_name.clone(), name, format!("0x{:X}", h.value), format!("0x{:08X}", h.access)];
            let keys = vec![t(h.type_name.clone()), t(cells[1].clone()), Key::N(h.value as f64), Key::N(h.access as f64)];
            rows.push(Row { id: h.value as u64, cells, keys, image: 0, color: NO_COLOR });
        }
    } else {
        for m in crate::sys::modules::list(p.pid) {
            let desc = a.procs.desc_of(&m.path);
            let cells = vec![m.name.clone(), desc.clone(), format!("0x{:X}", m.base), crate::win::kb(m.size as u64), m.path.clone()];
            let keys = vec![t(m.name), t(desc), Key::N(m.base as f64), Key::N(m.size as f64), t(m.path)];
            rows.push(Row { id: m.base as u64, cells, keys, image: 0, color: NO_COLOR });
        }
    }
    a.procs_ui.lower.update(rows);
}

/// pid of a row id.
pub fn pid_of(id: u64) -> u32 {
    (id >> 32) as u32
}

pub unsafe fn select_pid(a: &App, pid: u32) {
    let ids: Vec<u64> = a.procs_ui.lv.rows.iter().filter(|r| pid_of(r.id) == pid).map(|r| r.id).collect();
    a.procs_ui.lv.select_ids(&ids);
}

pub unsafe fn selected(a: &App) -> Option<Proc> {
    let id = *a.procs_ui.lv.selected_ids().first()?;
    let pid = pid_of(id);
    a.procs.list.iter().find(|p| p.pid == pid).cloned()
}

unsafe fn kill(owner: HWND, pid: u32) -> bool {
    let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
    let ok = !h.is_null() && TerminateProcess(h, 1) != 0;
    let err = GetLastError();
    if !h.is_null() {
        CloseHandle(h);
    }
    if !ok {
        crate::win::msgbox(
            owner,
            &format!("The operation could not be completed.\n\n{}", crate::win::error_text(err)),
            "Unable to Terminate Process",
            MB_ICONWARNING | MB_OK,
        );
    }
    ok
}

pub unsafe fn end_process(a: &mut App, tree: bool) {
    let Some(p) = selected(a) else { return };
    let (main, content, btn) = if tree {
        (
            format!("Do you want to end the process tree of \"{}\"?", p.name),
            "If open programs are associated with this process tree, they will close and you will lose any unsaved data. If you end a system process, it might result in system instability. Are you sure you want to continue?",
            "End process tree",
        )
    } else {
        (
            format!("Do you want to end \"{}\"?", p.name),
            "If an open program is associated with this process, it will close and you will lose any unsaved data. If you end a system process, it might result in system instability. Are you sure you want to continue?",
            "End process",
        )
    };
    if !crate::win::confirm(a.hwnd, &main, content, btn) {
        return;
    }
    let mut pids = vec![p.pid];
    if tree {
        let mut i = 0;
        while i < pids.len() {
            let parent = pids[i];
            for q in &a.procs.list {
                if q.ppid == parent && q.create > p.create && !pids.contains(&q.pid) {
                    pids.push(q.pid);
                }
            }
            i += 1;
        }
        pids.reverse();
    }
    for pid in pids {
        if !kill(a.hwnd, pid) {
            break;
        }
    }
}

const PRI_CLASSES: [(&str, u32); 6] = [
    ("&Realtime", REALTIME_PRIORITY_CLASS),
    ("&High", HIGH_PRIORITY_CLASS),
    ("&AboveNormal", ABOVE_NORMAL_PRIORITY_CLASS),
    ("&Normal", NORMAL_PRIORITY_CLASS),
    ("&BelowNormal", BELOW_NORMAL_PRIORITY_CLASS),
    ("&Low", IDLE_PRIORITY_CLASS),
];

pub unsafe fn set_priority(a: &App, idx: usize) {
    let Some(p) = selected(a) else { return };
    let main = format!("Do you want to change the priority of \"{}\"?", p.name);
    if !crate::win::confirm(
        a.hwnd,
        &main,
        "Changing the priority of certain processes could cause system instability.",
        "Change priority",
    ) {
        return;
    }
    let h = OpenProcess(PROCESS_SET_INFORMATION, 0, p.pid);
    if h.is_null() || SetPriorityClass(h, PRI_CLASSES[idx].1) == 0 {
        let e = GetLastError();
        crate::win::msgbox(a.hwnd, &format!("The operation could not be completed.\n\n{}", crate::win::error_text(e)), "Unable to Change Priority", MB_ICONWARNING | MB_OK);
    }
    if !h.is_null() {
        CloseHandle(h);
    }
}

pub unsafe fn context_menu(a: &App, x: i32, y: i32) {
    let Some(p) = selected(a) else { return };
    let m = CreatePopupMenu();
    let add = |m: HMENU, id: usize, t: &str| {
        AppendMenuW(m, MF_STRING, id, crate::win::w(t).as_ptr());
    };
    add(m, CM_OPENLOC, "&Open File Location");
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    add(m, CM_ENDPROC, "&End Process");
    add(m, CM_ENDTREE, "End Process &Tree");
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    let pri = CreatePopupMenu();
    let mut cur = 0;
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, p.pid);
    if !h.is_null() {
        cur = GetPriorityClass(h);
        CloseHandle(h);
    }
    for (i, (t, cls)) in PRI_CLASSES.iter().enumerate() {
        add(pri, CM_PRI + i, t);
        if *cls == cur {
            CheckMenuRadioItem(pri, (CM_PRI) as u32, (CM_PRI + 5) as u32, (CM_PRI + i) as u32, MF_BYCOMMAND);
        }
    }
    AppendMenuW(m, MF_POPUP, pri as usize, crate::win::w("Set &Priority").as_ptr());
    if p.suspended {
        add(m, CM_RESUME, "Res&ume");
    } else {
        add(m, CM_SUSPEND, "&Suspend");
    }
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    add(m, CM_PROPS, "P&roperties...");
    add(m, CM_FILEPROPS, "&File Properties");
    add(m, CM_GOTOSVC, "&Go to Service(s)");
    SetMenuDefaultItem(m, CM_PROPS as u32, 0);
    if p.path.is_empty() {
        EnableMenuItem(m, CM_OPENLOC as u32, MF_GRAYED);
        EnableMenuItem(m, CM_FILEPROPS as u32, MF_GRAYED);
    }
    TrackPopupMenuEx(m, TPM_RIGHTBUTTON, x, y, a.hwnd, null());
    DestroyMenu(m);
}

pub unsafe fn open_location(a: &App) {
    if let Some(p) = selected(a) {
        let args = crate::win::w(&format!("/select,\"{}\"", p.path));
        ShellExecuteW(null_mut(), crate::win::w("open").as_ptr(), crate::win::w("explorer.exe").as_ptr(), args.as_ptr(), null(), SW_SHOWNORMAL);
    }
}

pub unsafe fn suspend(a: &App, on: bool) {
    let Some(p) = selected(a) else { return };
    let h = OpenProcess(PROCESS_SUSPEND_RESUME, 0, p.pid);
    let st = if h.is_null() {
        -1
    } else if on {
        crate::sys::nt::NtSuspendProcess(h)
    } else {
        crate::sys::nt::NtResumeProcess(h)
    };
    let e = GetLastError();
    if !h.is_null() {
        CloseHandle(h);
    }
    if st < 0 {
        crate::win::msgbox(a.hwnd, &format!("The operation could not be completed.\n\n{}", crate::win::error_text(e)), "Unable to Suspend or Resume", MB_ICONWARNING | MB_OK);
    }
}

pub unsafe fn file_properties(a: &App) {
    if let Some(p) = selected(a) {
        let verb = crate::win::w("properties");
        let file = crate::win::w(&p.path);
        let mut sei: SHELLEXECUTEINFOW = std::mem::zeroed();
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = SEE_MASK_INVOKEIDLIST;
        sei.hwnd = a.hwnd;
        sei.lpVerb = verb.as_ptr();
        sei.lpFile = file.as_ptr();
        sei.nShow = SW_SHOW;
        ShellExecuteExW(&mut sei);
    }
}

/// Non-elevated "Show processes from all users": relaunch elevated.
pub unsafe fn all_users_clicked(a: &mut App) {
    if a.is_admin {
        a.set.all_users = (send(a.procs_ui.b_all, BM_GETCHECK, 0, 0) == BST_CHECKED as isize) as u8;
        refresh(a);
        return;
    }
    let mut path = [0u16; 1024];
    let n = windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW(null_mut(), path.as_mut_ptr(), 1024);
    let exe = crate::win::from_buf(&path[..n as usize]);
    let r = ShellExecuteW(
        a.hwnd,
        crate::win::w("runas").as_ptr(),
        crate::win::w(&exe).as_ptr(),
        crate::win::w("/allusers /restart").as_ptr(),
        null(),
        SW_SHOWNORMAL,
    );
    if r as isize > 32 {
        DestroyWindow(a.hwnd);
    }
}

pub unsafe fn select_columns(a: &mut App) {
    let r = DialogBoxParamW(crate::win::hinst(), 101usize as _, a.hwnd, Some(cols_dlg), 0);
    if r == 1 {
        apply_columns(a);
        refresh(a);
    }
}

unsafe extern "system" fn cols_dlg(h: HWND, msg: u32, wp: WPARAM, _lp: LPARAM) -> isize {
    match msg {
        WM_INITDIALOG => {
            let mask = app().set.proc_cols;
            for i in 0..PCOLS.len() {
                let st = if mask & (1 << i) != 0 { BST_CHECKED } else { BST_UNCHECKED };
                send(GetDlgItem(h, 1000 + i as i32), BM_SETCHECK, st as usize, 0);
            }
            1
        }
        WM_COMMAND => {
            let id = (wp & 0xFFFF) as i32;
            if id == IDOK {
                let mut mask = 0u64;
                for i in 0..PCOLS.len() {
                    if send(GetDlgItem(h, 1000 + i as i32), BM_GETCHECK, 0, 0) == BST_CHECKED as isize {
                        mask |= 1 << i;
                    }
                }
                app().set.proc_cols = mask;
                EndDialog(h, 1);
            } else if id == IDCANCEL {
                EndDialog(h, 0);
            }
            1
        }
        _ => 0,
    }
}
