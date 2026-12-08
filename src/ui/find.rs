//! Find Handle or DLL: substring search over every process's handles and modules.
use super::theme;
use crate::app;
use crate::sys::handles::{self, Resolver};
use crate::sys::modules;
use crate::win::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const ID_TEXT: i32 = 1001;
const ID_SEARCH: i32 = 1002;
const ID_LIST: i32 = 1003;
const ID_STATUS: i32 = 1004;

/// Returns the pid the user double-clicked, if any.
pub unsafe fn run(owner: HWND) -> Option<u32> {
    let r = DialogBoxParamW(hinst(), 103usize as _, owner, Some(dlg), 0);
    if r > 0 {
        Some((r - 1) as u32)
    } else {
        None
    }
}

unsafe fn add_row(lv: HWND, cells: [&str; 4], pid: u32) {
    let n = send(lv, LVM_GETITEMCOUNT, 0, 0);
    let mut t0 = w(cells[0]);
    let mut it: LVITEMW = std::mem::zeroed();
    it.mask = LVIF_TEXT | LVIF_PARAM;
    it.iItem = n as i32;
    it.pszText = t0.as_mut_ptr();
    it.lParam = pid as isize;
    let i = send(lv, LVM_INSERTITEMW, 0, &it as *const _ as isize);
    for (k, c) in cells.iter().enumerate().skip(1) {
        let mut t = w(c);
        let mut s: LVITEMW = std::mem::zeroed();
        s.iSubItem = k as i32;
        s.pszText = t.as_mut_ptr();
        send(lv, LVM_SETITEMTEXTW, i as usize, &s as *const _ as isize);
    }
}

unsafe fn search(h: HWND) {
    let lv = GetDlgItem(h, ID_LIST);
    let mut buf = [0u16; 260];
    let n = GetDlgItemTextW(h, ID_TEXT, buf.as_mut_ptr(), 260);
    let q = from_buf(&buf[..n as usize]).to_lowercase();
    if q.is_empty() {
        return;
    }
    let old = SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_WAIT));
    send(lv, WM_SETREDRAW, 0, 0);
    send(lv, LVM_DELETEALLITEMS, 0, 0);
    let a = app();
    let mut res = Resolver::new();
    let mut count = 0;
    for p in &a.procs.list {
        if p.pid <= 4 {
            continue;
        }
        for m in modules::list(p.pid) {
            if m.path.to_lowercase().contains(&q) {
                add_row(lv, [&p.name, &p.pid.to_string(), "DLL", &m.path], p.pid);
                count += 1;
            }
        }
        for hd in res.handles(p.pid, &handles::process_handles(p.pid)) {
            if !hd.named.name.is_empty() && hd.named.name.to_lowercase().contains(&q) {
                add_row(lv, [&p.name, &p.pid.to_string(), &hd.type_name, &hd.named.name], p.pid);
                count += 1;
            }
        }
    }
    send(lv, WM_SETREDRAW, 1, 0);
    SetDlgItemTextW(h, ID_STATUS, w(&format!("{} matching items.", count)).as_ptr());
    SetCursor(old);
}

unsafe extern "system" fn dlg(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    match msg {
        WM_INITDIALOG => {
            let lv = GetDlgItem(h, ID_LIST);
            let ex = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER;
            send(lv, LVM_SETEXTENDEDLISTVIEWSTYLE, ex as usize, ex as isize);
            for (i, (t, cw)) in [("Process", 110), ("PID", 45), ("Type", 70), ("Handle or DLL", 360)].iter().enumerate() {
                let mut tw = w(t);
                let mut c: LVCOLUMNW = std::mem::zeroed();
                c.mask = LVCF_TEXT | LVCF_WIDTH;
                c.cx = s(*cw);
                c.pszText = tw.as_mut_ptr();
                send(lv, LVM_INSERTCOLUMNW, i, &c as *const _ as isize);
            }
            theme::style_list(lv);
            theme::title_bar(h);
            1
        }
        WM_COMMAND => {
            match (wp & 0xFFFF) as i32 {
                ID_SEARCH | IDOK => search(h),
                IDCANCEL => {
                    EndDialog(h, 0);
                }
                _ => {}
            }
            1
        }
        WM_NOTIFY => {
            let nm = &*(lp as *const NMHDR);
            if nm.idFrom == ID_LIST as usize && nm.code == NM_DBLCLK as u32 {
                let ia = &*(lp as *const NMITEMACTIVATE);
                if ia.iItem >= 0 {
                    let mut it: LVITEMW = std::mem::zeroed();
                    it.mask = LVIF_PARAM;
                    it.iItem = ia.iItem;
                    send(nm.hwndFrom, LVM_GETITEMW, 0, &mut it as *mut _ as isize);
                    EndDialog(h, it.lParam + 1);
                }
            }
            0
        }
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC if theme::dark() => {
            use windows_sys::Win32::Graphics::Gdi::{SetBkColor, SetTextColor, HDC};
            SetTextColor(wp as HDC, theme::text());
            SetBkColor(wp as HDC, rgb(40, 40, 40));
            theme::face_brush() as isize
        }
        _ => 0,
    }
}
