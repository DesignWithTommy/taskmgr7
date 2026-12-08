#![windows_subsystem = "windows"]
#![allow(clippy::missing_safety_doc)]

mod mcp;
mod settings;
mod sys;
mod ui;
mod win;

use std::ptr::{null, null_mut};
use ui::graph::{self, push, Hist};
use ui::*;
use win::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Private "are you alive? come to front" message for single-instance activation.
const PWM_ACTIVATE: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
const FINDME_TIMEOUT: u32 = 10_000;
const MAIN_CLASS: &str = "TM7Main";
const TIMER_ID: usize = 1;

pub struct App {
    pub hwnd: HWND,
    pub tab: HWND,
    pub status: HWND,
    pub pages: [HWND; 6],
    pub cur: usize,
    pub apps: apps::Apps,
    pub procs_ui: procs::ProcsUi,
    pub svcs_ui: svcs::SvcsUi,
    pub perf: perf::PerfUi,
    pub net_ui: net::NetUi,
    pub users_ui: users::UsersUi,
    pub cpu: sys::cpu::Cpu,
    pub mem: sys::memory::Mem,
    pub procs: sys::process::Procs,
    pub svcs: sys::services::Services,
    pub net: sys::net::Net,
    pub cpu_hist: Vec<Hist>,
    pub cpu_k_hist: Vec<Hist>,
    pub total_hist: Hist,
    pub total_k_hist: Hist,
    pub mem_hist: Hist,
    pub io: sys::io::Io,
    pub disk_r: Hist,
    pub disk_w: Hist,
    pub net_r: Hist,
    pub net_s: Hist,
    pub gpu_hist: Hist,
    pub offset: i32,
    pub set: settings::Settings,
    pub is_admin: bool,
    tray_icon: HICON,
    tray_added: bool,
}

static mut APP: *mut App = null_mut();

pub fn app() -> &'static mut App {
    unsafe { &mut *APP }
}

fn main() {
    unsafe {
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--mcp") {
            mcp::run();
            return;
        }
        let restart = args.iter().any(|a| a == "/restart");
        if !restart && activate_existing() {
            return;
        }

        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES | ICC_TAB_CLASSES | ICC_BAR_CLASSES | ICC_STANDARD_CLASSES,
        };
        InitCommonControlsEx(&icc);

        let mut set = settings::load();
        if args.iter().any(|a| a == "/allusers") {
            set.all_users = 1;
        }
        let is_admin = IsUserAnAdmin() != 0;
        if is_admin {
            sys::enable_debug_privilege();
        }
        let cpu = sys::cpu::Cpu::new();
        let n = cpu.n;
        let boxed = Box::new(App {
            hwnd: null_mut(),
            tab: null_mut(),
            status: null_mut(),
            pages: [null_mut(); 6],
            cur: usize::MAX,
            apps: apps::Apps::new(),
            procs_ui: procs::ProcsUi::new(),
            svcs_ui: svcs::SvcsUi::new(),
            perf: perf::PerfUi::new(),
            net_ui: net::NetUi::new(),
            users_ui: users::UsersUi::new(),
            cpu,
            mem: sys::memory::Mem::new(),
            procs: sys::process::Procs::new(),
            svcs: sys::services::Services::new(),
            net: sys::net::Net::new(),
            cpu_hist: vec![Hist::new(); n],
            cpu_k_hist: vec![Hist::new(); n],
            total_hist: Hist::new(),
            total_k_hist: Hist::new(),
            mem_hist: Hist::new(),
            io: sys::io::Io::new(),
            disk_r: Hist::new(),
            disk_w: Hist::new(),
            net_r: Hist::new(),
            net_s: Hist::new(),
            gpu_hist: Hist::new(),
            offset: 0,
            set,
            is_admin,
            tray_icon: null_mut(),
            tray_added: false,
        });
        APP = Box::into_raw(boxed);

        theme::set_mode(app().set.dark != 0);
        register_classes();
        let (big, small) = load_icons();
        let cls = w(MAIN_CLASS);
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            w("Windows Task Manager").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            400,
            500,
            null_mut(),
            null_mut(),
            hinst(),
            null(),
        );
        send(hwnd, WM_SETICON, ICON_BIG as usize, big as isize);
        send(hwnd, WM_SETICON, ICON_SMALL as usize, small as isize);
        init(hwnd);
        ShowWindow(hwnd, SW_SHOW);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN && msg.wParam == VK_TAB as usize && GetKeyState(VK_CONTROL as i32) < 0 {
                let a = app();
                let shift = GetKeyState(VK_SHIFT as i32) < 0;
                let next = if shift { (a.cur + 5) % 6 } else { (a.cur + 1) % 6 };
                send(a.tab, TCM_SETCURSEL, next, 0);
                select_tab(next);
                continue;
            }
            if IsDialogMessageW(hwnd, &msg) != 0 {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// If another copy is running, ask it to come forward and wait for its answer.
unsafe fn activate_existing() -> bool {
    let old = FindWindowW(w(MAIN_CLASS).as_ptr(), null());
    if old.is_null() {
        return false;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(old, &mut pid);
    AllowSetForegroundWindow(pid);
    let mut result: usize = 0;
    if SendMessageTimeoutW(old, PWM_ACTIVATE, 0, 0, SMTO_ABORTIFHUNG, FINDME_TIMEOUT, &mut result) != 0 {
        return result == PWM_ACTIVATE as usize;
    }
    false
}

unsafe fn load_icons() -> (HICON, HICON) {
    // The system's own Task Manager icon, read at runtime (nothing is bundled).
    let mut big: HICON = null_mut();
    let mut small: HICON = null_mut();
    let mut dir = [0u16; 260];
    let n = windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(dir.as_mut_ptr(), 260);
    let path = format!("{}\\taskmgr.exe", from_buf(&dir[..n as usize]));
    ExtractIconExW(w(&path).as_ptr(), 0, &mut big, &mut small, 1);
    if big.is_null() {
        big = LoadIconW(null_mut(), IDI_APPLICATION);
    }
    if small.is_null() {
        small = big;
    }
    (big, small)
}

unsafe fn register_classes() {
    let reg = |name: &str, proc_: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT, bg: HBRUSH| {
        let cls = w(name);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(proc_),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst(),
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: bg,
            lpszMenuName: null(),
            lpszClassName: cls.as_ptr(),
            hIconSm: null_mut(),
        };
        RegisterClassExW(&wc);
    };
    reg(MAIN_CLASS, main_proc, (COLOR_BTNFACE as isize + 1) as HBRUSH);
    reg("TM7Page", page_proc, (COLOR_WINDOW as isize + 1) as HBRUSH);
    graph::register();
    props::register();
}

unsafe fn init(hwnd: HWND) {
    let a = app();
    a.hwnd = hwnd;
    DPI = GetDpiForWindow(hwnd) as i32;
    make_font();
    // Pages before the tab control so they sit above it in z-order.
    for i in 0..6 {
        a.pages[i] = child("TM7Page", "", 0, WS_EX_CONTROLPARENT, hwnd, 0);
    }
    a.tab = child("SysTabControl32", "", WS_VISIBLE | WS_TABSTOP, 0, hwnd, ID_TAB);
    for (i, t) in ["Applications", "Processes", "Services", "Performance", "Networking", "Users"].iter().enumerate() {
        let mut tw = w(t);
        let mut it: TCITEMW = std::mem::zeroed();
        it.mask = TCIF_TEXT;
        it.pszText = tw.as_mut_ptr();
        send(a.tab, TCM_INSERTITEMW, i, &it as *const _ as isize);
    }
    a.status = child("msctls_statusbar32", "", WS_VISIBLE | SBARS_SIZEGRIP, 0, hwnd, ID_STATUS);
    theme::subclass_tab(a.tab);
    theme::subclass_status(a.status);

    apps::create(a);
    procs::create(a);
    svcs::create(a);
    perf::create(a);
    net::create(a);
    users::create(a);
    apply_theme();

    // Window placement: saved position, else centered at the Win7 default size.
    let (ww, wh) = if a.set.w > 0 { (s(a.set.w), s(a.set.h)) } else { (s(416), s(500)) };
    let (x, y) = if a.set.x != i32::MIN {
        (a.set.x, a.set.y)
    } else {
        ((GetSystemMetrics(SM_CXSCREEN) - ww) / 2, (GetSystemMetrics(SM_CYSCREEN) - wh) / 2)
    };
    SetWindowPos(hwnd, if a.set.on_top != 0 { HWND_TOPMOST } else { HWND_NOTOPMOST }, x, y, ww, wh, SWP_NOACTIVATE);

    sample();
    let tab = (a.set.tab as usize).min(5);
    send(a.tab, TCM_SETCURSEL, tab, 0);
    select_tab(tab);
    set_timer();
    update_tray();
}

unsafe fn apply_theme() {
    let a = app();
    theme::title_bar(a.hwnd);
    for lv in [a.apps.lv.hwnd, a.procs_ui.lv.hwnd, a.procs_ui.lower.hwnd, a.svcs_ui.lv.hwnd, a.net_ui.lv.hwnd, a.users_ui.lv.hwnd] {
        theme::style_list(lv);
    }
    let buttons = [
        a.apps.b_end,
        a.apps.b_switch,
        a.apps.b_new,
        a.procs_ui.b_end,
        a.svcs_ui.b_services,
        a.perf.b_resmon,
        a.users_ui.b_disc,
        a.users_ui.b_logoff,
        a.users_ui.b_msg,
    ];
    for b in buttons {
        theme::style_button(b);
    }
    if a.is_admin {
        theme::style_checkbox(a.procs_ui.b_all);
    } else {
        theme::style_button(a.procs_ui.b_all);
    }
    DrawMenuBar(a.hwnd);
    RedrawWindow(a.hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
}

unsafe fn layout() {
    let a = app();
    if a.tab.is_null() {
        return;
    }
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(a.hwnd, &mut rc);
    send(a.status, WM_SIZE, 0, 0);
    let mut sr: RECT = std::mem::zeroed();
    GetWindowRect(a.status, &mut sr);
    let sh = sr.bottom - sr.top;
    let parts = [s(95), s(205), -1];
    send(a.status, SB_SETPARTS, 3, parts.as_ptr() as isize);

    let m = s(6);
    let (tx, ty) = (m, s(4));
    let tw = rc.right - 2 * m;
    let th = rc.bottom - sh - ty - m;
    place(a.tab, tx, ty, tw, th);
    let mut r = RECT { left: tx, top: ty, right: tx + tw, bottom: ty + th };
    send(a.tab, TCM_ADJUSTRECT, 0, &mut r as *mut _ as isize);
    let (pw, ph) = (r.right - r.left, r.bottom - r.top);
    for p in a.pages {
        place(p, r.left, r.top, pw, ph);
    }
    apps::layout(a, pw, ph);
    procs::layout(a, pw, ph);
    svcs::layout(a, pw, ph);
    perf::layout(a, pw, ph);
    net::layout(a, pw, ph);
    users::layout(a, pw, ph);
}

pub unsafe fn select_tab(i: usize) {
    let a = app();
    a.cur = i;
    a.set.tab = i as i32;
    for (k, p) in a.pages.iter().enumerate() {
        ShowWindow(*p, if k == i { SW_SHOW } else { SW_HIDE });
    }
    rebuild_menu();
    refresh_page();
}

unsafe fn refresh_page() {
    let a = app();
    match a.cur {
        TAB_APPS => apps::refresh(a),
        TAB_PROCS => procs::refresh(a),
        TAB_SVCS => svcs::refresh(a),
        TAB_PERF => perf::refresh(a),
        TAB_NET => net::refresh(a),
        TAB_USERS => users::refresh(a),
        _ => {}
    }
}

unsafe fn sample() {
    let a = app();
    a.cpu.sample();
    a.mem.sample();
    a.procs.sample(a.cpu.delta_all);
    a.net.sample();
    for i in 0..a.cpu.n {
        push(&mut a.cpu_hist[i], a.cpu.core[i]);
        push(&mut a.cpu_k_hist[i], a.cpu.core_kernel[i]);
    }
    push(&mut a.total_hist, a.cpu.total);
    push(&mut a.total_k_hist, a.cpu.total_kernel);
    push(&mut a.mem_hist, a.mem.pct);
    if a.set.flags & settings::F_IOGRAPHS != 0 {
        a.io.sample();
    }
    push(&mut a.disk_r, a.io.disk_read as f32);
    push(&mut a.disk_w, a.io.disk_write as f32);
    push(&mut a.net_r, a.io.net_recv as f32);
    push(&mut a.net_s, a.io.net_sent as f32);
    push(&mut a.gpu_hist, a.io.gpu);
    a.offset = (a.offset + s(2).max(1)) % 100_000;
}

unsafe fn tick() {
    sample();
    refresh_page();
    let a = app();
    let parts = [
        format!("Processes: {}", a.procs.list.len()),
        format!("CPU Usage: {}%", a.cpu.total.round() as i32),
        format!("Physical Memory: {}%", a.mem.pct.round() as i32),
    ];
    for (i, t) in parts.iter().enumerate() {
        send(a.status, SB_SETTEXTW, i, w(t).as_ptr() as isize);
    }
    update_tray();
    props::refresh_all();
}

unsafe fn set_timer() {
    let a = app();
    KillTimer(a.hwnd, TIMER_ID);
    let ms = match a.set.speed {
        0 => 500,
        2 => 4000,
        3 => return,
        _ => 1000,
    };
    SetTimer(a.hwnd, TIMER_ID, ms, None);
}

/// Green CPU meter in the notification area, like Win7.
unsafe fn update_tray() {
    let a = app();
    let sz = GetSystemMetrics(SM_CXSMICON);
    let screen = GetDC(null_mut());
    let color = CreateCompatibleBitmap(screen, sz, sz);
    let mdc = CreateCompatibleDC(screen);
    let old = SelectObject(mdc, color);
    graph::fill(mdc, 0, 0, sz, sz, 0);
    let inner = sz - 2;
    let lit = ((a.cpu.total / 100.0) * inner as f32).round() as i32;
    graph::fill(mdc, 1, 1, sz - 2, inner, graph::DIM);
    graph::fill(mdc, 1, 1 + inner - lit, sz - 2, lit, graph::GREEN);
    SelectObject(mdc, old);
    DeleteDC(mdc);
    ReleaseDC(null_mut(), screen);
    let mask_bits = vec![0u8; (((sz + 15) / 16 * 2) * sz) as usize];
    let mask = CreateBitmap(sz, sz, 1, 1, mask_bits.as_ptr() as _);
    let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    let icon = CreateIconIndirect(&ii);
    DeleteObject(mask);
    DeleteObject(color);

    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = a.hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = icon;
    let tip: Vec<u16> = format!("CPU Usage: {}%", a.cpu.total.round() as i32).encode_utf16().collect();
    nid.szTip[..tip.len()].copy_from_slice(&tip);
    Shell_NotifyIconW(if a.tray_added { NIM_MODIFY } else { NIM_ADD }, &nid);
    a.tray_added = true;
    if !a.tray_icon.is_null() {
        DestroyIcon(a.tray_icon);
    }
    a.tray_icon = icon;
}

unsafe fn remove_tray() {
    let a = app();
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = a.hwnd;
    nid.uID = 1;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe fn restore() {
    let h = app().hwnd;
    ShowWindow(h, SW_SHOW);
    if IsIconic(h) != 0 {
        ShowWindow(h, SW_RESTORE);
    }
    SetForegroundWindow(h);
}

unsafe fn add_item(m: HMENU, id: usize, text: &str, checked: bool) {
    AppendMenuW(m, MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED }, id, w(text).as_ptr());
}

unsafe fn add_popup(bar: HMENU, sub: HMENU, text: &str) {
    AppendMenuW(bar, MF_POPUP, sub as usize, w(text).as_ptr());
}

unsafe fn rebuild_menu() {
    let a = app();
    let st = &a.set;
    let bar = CreateMenu();

    let file = CreatePopupMenu();
    add_item(file, IDM_NEWTASK, "&New Task (Run...)", false);
    add_item(file, IDM_FIND, "&Find Handle or DLL...", false);
    AppendMenuW(file, MF_SEPARATOR, 0, null());
    add_item(file, IDM_EXIT, "E&xit Task Manager", false);
    add_popup(bar, file, "&File");

    let opt = CreatePopupMenu();
    add_item(opt, IDM_ONTOP, "&Always On Top", st.on_top != 0);
    add_item(opt, IDM_MINUSE, "&Minimize On Use", st.min_on_use != 0);
    add_item(opt, IDM_HIDEMIN, "&Hide When Minimized", st.hide_min != 0);
    if a.cur == TAB_PROCS || a.cur == TAB_USERS {
        add_item(opt, IDM_FULLNAME, "Show &Full Account Name", st.full_name != 0);
    }
    AppendMenuW(opt, MF_SEPARATOR, 0, null());
    add_item(opt, IDM_HIGHLIGHT, "Highlight &Processes", st.flags & settings::F_HIGHLIGHT != 0);
    add_item(opt, IDM_DARK, "&Dark Mode", st.dark != 0);
    add_popup(bar, opt, "&Options");

    let view = CreatePopupMenu();
    add_item(view, IDM_REFRESH, "&Refresh Now", false);
    let speed = CreatePopupMenu();
    for (i, t) in ["&High", "&Normal", "&Low", "&Paused"].iter().enumerate() {
        add_item(speed, IDM_SPEED + i, t, false);
    }
    CheckMenuRadioItem(speed, IDM_SPEED as u32, (IDM_SPEED + 3) as u32, (IDM_SPEED + st.speed as usize) as u32, MF_BYCOMMAND);
    add_popup(view, speed, "&Update Speed");
    match a.cur {
        TAB_APPS => {
            AppendMenuW(view, MF_SEPARATOR, 0, null());
            add_item(view, IDM_LARGE, "Lar&ge Icons", false);
            add_item(view, IDM_SMALL, "S&mall Icons", false);
            add_item(view, IDM_DETAILS, "&Details", false);
            CheckMenuRadioItem(view, IDM_LARGE as u32, IDM_DETAILS as u32, (IDM_LARGE + st.apps_view as usize) as u32, MF_BYCOMMAND);
        }
        TAB_PROCS => {
            AppendMenuW(view, MF_SEPARATOR, 0, null());
            add_item(view, IDM_SELCOLS, "&Select Columns...", false);
            add_item(view, IDM_TREE, "Show Process &Tree", st.tree != 0);
            add_item(view, IDM_LOWER, "Show &Lower Pane", st.lower != 0);
            let lp = CreatePopupMenu();
            add_item(lp, IDM_LOWER_HANDLES, "&Handles", false);
            add_item(lp, IDM_LOWER_DLLS, "&DLLs", false);
            let pick = if st.lower == 2 { IDM_LOWER_DLLS } else { IDM_LOWER_HANDLES };
            CheckMenuRadioItem(lp, IDM_LOWER_HANDLES as u32, IDM_LOWER_DLLS as u32, pick as u32, MF_BYCOMMAND);
            add_popup(view, lp, "Lower Pane &View");
        }
        TAB_PERF => {
            AppendMenuW(view, MF_SEPARATOR, 0, null());
            let cpu = CreatePopupMenu();
            add_item(cpu, IDM_CPU_ONE, "One Graph, &All CPUs", false);
            add_item(cpu, IDM_CPU_PER, "One Graph &Per CPU", false);
            CheckMenuRadioItem(cpu, IDM_CPU_ONE as u32, IDM_CPU_PER as u32, if st.cpu_per != 0 { IDM_CPU_PER } else { IDM_CPU_ONE } as u32, MF_BYCOMMAND);
            add_popup(view, cpu, "&CPU History");
            add_item(view, IDM_KERNEL, "&Show Kernel Times", st.kernel != 0);
            add_item(view, IDM_IOGRAPHS, "Show &I/O and GPU Graphs", st.flags & settings::F_IOGRAPHS != 0);
        }
        TAB_NET => {
            AppendMenuW(view, MF_SEPARATOR, 0, null());
            let h = CreatePopupMenu();
            add_item(h, IDM_NET_SENT, "Bytes &Sent", st.net_sent != 0);
            add_item(h, IDM_NET_RECV, "Bytes &Received", st.net_recv != 0);
            add_item(h, IDM_NET_TOTAL, "Bytes &Total", st.net_total != 0);
            add_popup(view, h, "Network Adapter &History");
            add_item(view, IDM_NET_SCALE, "Show &Scale", st.net_scale != 0);
        }
        _ => {}
    }
    add_popup(bar, view, "&View");

    if a.cur == TAB_APPS {
        let wm = CreatePopupMenu();
        add_item(wm, IDM_TILEH, "Tile &Horizontally", false);
        add_item(wm, IDM_TILEV, "Tile &Vertically", false);
        add_item(wm, IDM_WMIN, "&Minimize", false);
        add_item(wm, IDM_WMAX, "Ma&ximize", false);
        add_item(wm, IDM_CASCADE, "&Cascade", false);
        add_item(wm, IDM_FRONT, "&Bring To Front", false);
        add_popup(bar, wm, "&Windows");
    }

    let help = CreatePopupMenu();
    add_item(help, IDM_HELP, "Task Manager &Help Topics", false);
    EnableMenuItem(help, IDM_HELP as u32, MF_GRAYED);
    AppendMenuW(help, MF_SEPARATOR, 0, null());
    add_item(help, IDM_ABOUT, "&About Task Manager", false);
    add_popup(bar, help, "&Help");

    let old = GetMenu(a.hwnd);
    SetMenu(a.hwnd, bar);
    if !old.is_null() {
        DestroyMenu(old);
    }
}

unsafe fn new_task() {
    // shell32 ordinal 61: the classic Run dialog, the same one Win7's Task Manager shows.
    type RunFileDlg = unsafe extern "system" fn(HWND, HICON, *const u16, *const u16, *const u16, u32);
    let lib = LoadLibraryW(w("shell32.dll").as_ptr());
    if let Some(f) = GetProcAddress(lib, 61usize as _) {
        let f: RunFileDlg = std::mem::transmute(f);
        let title = w("Create New Task");
        let prompt = w("Type the name of a program, folder, document, or Internet resource, and Windows will open it for you.");
        f(app().hwnd, null_mut(), null(), title.as_ptr(), prompt.as_ptr(), 0);
    }
}

unsafe fn toggle(v: &mut u8) {
    *v = (*v == 0) as u8;
    rebuild_menu();
}

unsafe fn command(id: usize, code: u32) {
    let a = app();
    match id {
        IDM_NEWTASK | ID_BTN_NEWTASK => new_task(),
        IDM_EXIT | CM_TRAY_CLOSE => {
            DestroyWindow(a.hwnd);
        }
        IDM_ONTOP => {
            toggle(&mut a.set.on_top);
            SetWindowPos(a.hwnd, if a.set.on_top != 0 { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        }
        IDM_MINUSE => toggle(&mut a.set.min_on_use),
        IDM_HIDEMIN => toggle(&mut a.set.hide_min),
        IDM_FULLNAME => {
            toggle(&mut a.set.full_name);
            refresh_page();
        }
        IDM_DARK => {
            a.set.dark = (a.set.dark == 0) as u8;
            theme::set_mode(a.set.dark != 0);
            rebuild_menu();
            apply_theme();
        }
        IDM_HIGHLIGHT => {
            a.set.flags ^= settings::F_HIGHLIGHT;
            rebuild_menu();
            refresh_page();
        }
        IDM_TREE => {
            toggle(&mut a.set.tree);
            if a.set.tree != 0 {
                a.procs_ui.lv.sort_col = None;
            }
            procs::refresh(a);
        }
        IDM_LOWER | IDM_LOWER_HANDLES | IDM_LOWER_DLLS => {
            a.set.lower = match id {
                IDM_LOWER_HANDLES => 1,
                IDM_LOWER_DLLS => 2,
                _ if a.set.lower != 0 => 0,
                _ => 1,
            };
            procs::apply_lower(a);
            rebuild_menu();
            layout();
            procs::refresh_lower(a);
        }
        IDM_IOGRAPHS => {
            a.set.flags ^= settings::F_IOGRAPHS;
            rebuild_menu();
            layout();
            perf::refresh(a);
        }
        IDM_FIND => {
            if let Some(pid) = find::run(a.hwnd) {
                send(a.tab, TCM_SETCURSEL, TAB_PROCS, 0);
                select_tab(TAB_PROCS);
                procs::select_pid(a, pid);
            }
        }
        IDM_REFRESH => tick(),
        x if (IDM_SPEED..IDM_SPEED + 4).contains(&x) => {
            a.set.speed = (x - IDM_SPEED) as i32;
            rebuild_menu();
            set_timer();
        }
        IDM_LARGE | IDM_SMALL | IDM_DETAILS => {
            a.set.apps_view = (id - IDM_LARGE) as u8;
            apps::set_view(a);
            rebuild_menu();
        }
        IDM_SELCOLS => procs::select_columns(a),
        IDM_CPU_ONE | IDM_CPU_PER => {
            a.set.cpu_per = (id == IDM_CPU_PER) as u8;
            rebuild_menu();
            perf::refresh(a);
        }
        IDM_KERNEL => {
            toggle(&mut a.set.kernel);
            perf::refresh(a);
        }
        IDM_NET_SENT => toggle(&mut a.set.net_sent),
        IDM_NET_RECV => toggle(&mut a.set.net_recv),
        IDM_NET_TOTAL => toggle(&mut a.set.net_total),
        IDM_NET_SCALE => toggle(&mut a.set.net_scale),
        IDM_TILEH | IDM_TILEV | IDM_WMIN | IDM_WMAX | IDM_CASCADE | IDM_FRONT | CM_MIN | CM_MAX | CM_FRONT => apps::window_cmd(a, id),
        IDM_ABOUT => {
            ShellAboutW(a.hwnd, w("Windows Task Manager").as_ptr(), null(), null_mut());
        }
        ID_BTN_ENDTASK | CM_ENDTASK => apps::end_task(a),
        ID_BTN_SWITCH | CM_SWITCH => apps::switch_to(a),
        CM_GOTOPROC => {
            if let Some(&h) = apps::selected(a).first() {
                let pid = apps::process_of(h);
                send(a.tab, TCM_SETCURSEL, TAB_PROCS, 0);
                select_tab(TAB_PROCS);
                procs::select_pid(a, pid);
            }
        }
        ID_BTN_ALLUSERS if code == BN_CLICKED => procs::all_users_clicked(a),
        ID_BTN_ENDPROC | CM_ENDPROC => procs::end_process(a, false),
        CM_ENDTREE => procs::end_process(a, true),
        CM_OPENLOC => procs::open_location(a),
        CM_PROPS => {
            if let Some(p) = procs::selected(a) {
                props::open(a.hwnd, &p);
            }
        }
        CM_FILEPROPS => procs::file_properties(a),
        CM_SUSPEND => procs::suspend(a, true),
        CM_RESUME => procs::suspend(a, false),
        CM_GOTOSVC => {
            if let Some(p) = procs::selected(a) {
                send(a.tab, TCM_SETCURSEL, TAB_SVCS, 0);
                select_tab(TAB_SVCS);
                svcs::select_pid(a, p.pid);
            }
        }
        x if (CM_PRI..CM_PRI + 6).contains(&x) => procs::set_priority(a, x - CM_PRI),
        ID_BTN_SERVICES => svcs::open_services(),
        CM_SVC_START => svcs::control(a, true),
        CM_SVC_STOP => svcs::control(a, false),
        CM_SVC_GOTOPROC => {
            if let Some(s) = svcs::selected(a) {
                send(a.tab, TCM_SETCURSEL, TAB_PROCS, 0);
                select_tab(TAB_PROCS);
                procs::select_pid(a, s.pid);
            }
        }
        ID_BTN_RESMON => {
            ShellExecuteW(null_mut(), w("open").as_ptr(), w("resmon.exe").as_ptr(), null(), null(), SW_SHOWNORMAL);
        }
        ID_BTN_DISCONNECT => users::disconnect(a),
        ID_BTN_LOGOFF => users::logoff(a),
        ID_BTN_SENDMSG => users::send_message(a),
        CM_TRAY_RESTORE => restore(),
        _ => {}
    }
    if matches!(id, IDM_NET_SENT | IDM_NET_RECV | IDM_NET_TOTAL | IDM_NET_SCALE) {
        InvalidateRect(a.net_ui.graph, null(), 0);
    }
}

unsafe fn notify(nm: *const NMHDR, lp: LPARAM) -> LRESULT {
    let a = app();
    let from = (*nm).hwndFrom;
    let code = (*nm).code;
    if from == a.tab {
        if code == TCN_SELCHANGE as u32 {
            select_tab(send(a.tab, TCM_GETCURSEL, 0, 0) as usize);
        }
        return 0;
    }
    if from == a.procs_ui.lv.hwnd {
        if code == NM_CUSTOMDRAW as u32 {
            return a.procs_ui.lv.custom_draw(lp);
        }
        if code == LVN_ITEMCHANGED as u32 {
            let nv = &*(lp as *const NMLISTVIEW);
            if (nv.uNewState ^ nv.uOldState) & LVIS_SELECTED != 0 {
                procs::refresh_lower(a);
            }
            return 0;
        }
        if code == NM_DBLCLK as u32 {
            if let Some(p) = procs::selected(a) {
                props::open(a.hwnd, &p);
            }
            return 0;
        }
    }
    let lv = if from == a.apps.lv.hwnd {
        &mut a.apps.lv
    } else if from == a.procs_ui.lv.hwnd {
        &mut a.procs_ui.lv
    } else if from == a.procs_ui.lower.hwnd {
        &mut a.procs_ui.lower
    } else if from == a.svcs_ui.lv.hwnd {
        &mut a.svcs_ui.lv
    } else if from == a.net_ui.lv.hwnd {
        &mut a.net_ui.lv
    } else if from == a.users_ui.lv.hwnd {
        &mut a.users_ui.lv
    } else {
        return 0;
    };
    if code == LVN_GETDISPINFOW as u32 {
        lv.dispinfo(lp as *mut NMLVDISPINFOW);
    } else if code == LVN_COLUMNCLICK as u32 {
        lv.column_click((*(lp as *const NMLISTVIEW)).iSubItem as usize);
    } else if code == NM_DBLCLK as u32 && from == a.apps.lv.hwnd {
        apps::switch_to(a);
    } else if code == LVN_KEYDOWN as u32 && (*(lp as *const NMLVKEYDOWN)).wVKey == VK_DELETE {
        if from == a.procs_ui.lv.hwnd {
            procs::end_process(a, false);
        } else if from == a.apps.lv.hwnd {
            apps::end_task(a);
        }
    }
    0
}

unsafe fn context_menu(target: HWND, lp: LPARAM) {
    let a = app();
    let (mut x, mut y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    if x == -1 && y == -1 {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(target, &mut r);
        x = r.left + s(20);
        y = r.top + s(20);
    }
    if target == a.apps.lv.hwnd {
        if apps::selected(a).is_empty() {
            return;
        }
        let m = CreatePopupMenu();
        add_item(m, CM_SWITCH, "&Switch To", false);
        add_item(m, CM_FRONT, "&Bring To Front", false);
        add_item(m, CM_MIN, "Mi&nimize", false);
        add_item(m, CM_MAX, "Ma&ximize", false);
        add_item(m, CM_ENDTASK, "&End Task", false);
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        add_item(m, CM_GOTOPROC, "&Go To Process", false);
        SetMenuDefaultItem(m, CM_SWITCH as u32, 0);
        TrackPopupMenuEx(m, TPM_RIGHTBUTTON, x, y, a.hwnd, null());
        DestroyMenu(m);
    } else if target == a.procs_ui.lv.hwnd {
        procs::context_menu(a, x, y);
    } else if target == a.svcs_ui.lv.hwnd {
        svcs::context_menu(a, x, y);
    }
}

unsafe fn save_settings() {
    let a = app();
    let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
    wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
    if GetWindowPlacement(a.hwnd, &mut wp) != 0 {
        let r = wp.rcNormalPosition;
        a.set.x = r.left;
        a.set.y = r.top;
        a.set.w = (r.right - r.left) * 96 / DPI;
        a.set.h = (r.bottom - r.top) * 96 / DPI;
    }
    settings::save(&a.set);
}

unsafe extern "system" fn set_font_cb(h: HWND, _: LPARAM) -> BOOL {
    send(h, WM_SETFONT, FONT as usize, 1);
    1
}

unsafe extern "system" fn main_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if APP.is_null() || app().hwnd.is_null() {
        return DefWindowProcW(h, msg, wp, lp);
    }
    if let Some(r) = theme::menu_msg(h, msg, wp, lp) {
        return r;
    }
    match msg {
        WM_ERASEBKGND => {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(h, &mut rc);
            FillRect(wp as HDC, &rc, theme::face_brush());
            1
        }
        PWM_ACTIVATE => {
            restore();
            PWM_ACTIVATE as isize
        }
        WM_SIZE => {
            if wp == SIZE_MINIMIZED as usize {
                if app().set.hide_min != 0 {
                    ShowWindow(h, SW_HIDE);
                }
            } else {
                layout();
            }
            0
        }
        WM_GETMINMAXINFO => {
            let mmi = lp as *mut MINMAXINFO;
            (*mmi).ptMinTrackSize = POINT { x: s(330), y: s(400) };
            0
        }
        WM_TIMER => {
            tick();
            0
        }
        WM_COMMAND => {
            command(wp & 0xFFFF, ((wp >> 16) & 0xFFFF) as u32);
            0
        }
        WM_NOTIFY => notify(lp as *const NMHDR, lp),
        WM_CONTEXTMENU => {
            context_menu(wp as HWND, lp);
            0
        }
        WM_TRAY => {
            match lp as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => restore(),
                WM_RBUTTONUP => {
                    let m = CreatePopupMenu();
                    add_item(m, CM_TRAY_RESTORE, "&Restore", false);
                    add_item(m, CM_TRAY_CLOSE, "&Close", false);
                    SetMenuDefaultItem(m, CM_TRAY_RESTORE as u32, 0);
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    SetForegroundWindow(h);
                    TrackPopupMenuEx(m, TPM_RIGHTBUTTON, pt.x, pt.y, h, null());
                    DestroyMenu(m);
                }
                _ => {}
            }
            0
        }
        WM_DPICHANGED => {
            DPI = ((wp >> 16) & 0xFFFF) as i32;
            make_font();
            EnumChildWindows(h, Some(set_font_cb), 0);
            let r = &*(lp as *const RECT);
            SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            layout();
            0
        }
        WM_DESTROY => {
            KillTimer(h, TIMER_ID);
            save_settings();
            remove_tray();
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

unsafe extern "system" fn page_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND | WM_NOTIFY | WM_CONTEXTMENU => SendMessageW(GetParent(h), msg, wp, lp),
        WM_ERASEBKGND => {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(h, &mut rc);
            FillRect(wp as HDC, &rc, theme::page_brush());
            1
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            SetTextColor(wp as HDC, theme::text());
            SetBkColor(wp as HDC, theme::page_bg());
            theme::page_brush() as isize
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// Called by graph windows from WM_PAINT with a back-buffer DC.
pub unsafe fn paint_graph(kind: isize, hdc: HDC, cx: i32, cy: i32) {
    if APP.is_null() {
        graph::fill(hdc, 0, 0, cx, cy, 0);
        return;
    }
    let a = app();
    let k = a.set.kernel != 0;
    match kind {
        graph::GK_CPU_METER => graph::meter(hdc, cx, cy, a.cpu.total, k.then_some(a.cpu.total_kernel), &format!("{} %", a.cpu.total.round() as i32)),
        graph::GK_MEM_METER => graph::meter(hdc, cx, cy, a.mem.pct, None, &perf::mem_label(a.mem.used_mb)),
        graph::GK_CPU_HIST => {
            if a.set.cpu_per != 0 {
                graph::cpu_multi(hdc, cx, cy, a.offset, &a.cpu_hist, k.then_some(&a.cpu_k_hist[..]));
            } else {
                let mut series = vec![(&a.total_hist, graph::GREEN)];
                if k {
                    series.push((&a.total_k_hist, graph::RED));
                }
                graph::history(hdc, 0, 0, cx, cy, a.offset, &series, 100.0);
            }
        }
        graph::GK_MEM_HIST => graph::history(hdc, 0, 0, cx, cy, a.offset, &[(&a.mem_hist, graph::MEMLINE)], 100.0),
        graph::GK_NET => net::paint(a, hdc, cx, cy),
        graph::GK_DISK => graph::rates(
            hdc,
            cx,
            cy,
            a.offset,
            &[(&a.disk_r, graph::GREEN), (&a.disk_w, graph::RED)],
            &[format!("R {}", sys::io::rate(a.io.disk_read)), format!("W {}", sys::io::rate(a.io.disk_write))],
        ),
        graph::GK_NETIO => graph::rates(
            hdc,
            cx,
            cy,
            a.offset,
            &[(&a.net_r, graph::GREEN), (&a.net_s, graph::YELLOW)],
            &[format!("R {}", sys::io::rate(a.io.net_recv)), format!("S {}", sys::io::rate(a.io.net_sent))],
        ),
        graph::GK_GPU => {
            graph::history(hdc, 0, 0, cx, cy, a.offset, &[(&a.gpu_hist, graph::GREEN)], 100.0);
            graph::text(hdc, &format!("{} %", a.io.gpu.round() as i32), RECT { left: s(3), top: s(2), right: cx, bottom: s(16) }, graph::GREEN, DT_LEFT | DT_TOP);
        }
        _ => {}
    }
}
