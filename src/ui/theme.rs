//! Optional dark mode (Win7 never had one; off by default).
//!
//! Dark controls use the system's DarkMode_* visual styles where Windows has
//! them (lists, headers, buttons, scrollbars, popup menus, title bar). The tab
//! strip, status bar, group boxes and menu bar have no dark style, so they are
//! painted here instead.
use crate::win::*;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub static mut DARK: bool = false;
static mut PAGE_BR: HBRUSH = null_mut();
static mut FACE_BR: HBRUSH = null_mut();

const D_PAGE: u32 = rgb(28, 28, 28);
const D_FACE: u32 = rgb(40, 40, 40);
const D_TAB: u32 = rgb(48, 48, 48);
const D_HOT: u32 = rgb(65, 65, 65);
const D_LINE: u32 = rgb(85, 85, 85);
const D_TEXT: u32 = rgb(230, 230, 230);
const D_GRAY: u32 = rgb(130, 130, 130);

pub fn dark() -> bool {
    unsafe { DARK }
}

pub fn page_bg() -> u32 {
    if dark() { D_PAGE } else { unsafe { GetSysColor(COLOR_WINDOW) } }
}

pub fn text() -> u32 {
    if dark() { D_TEXT } else { unsafe { GetSysColor(COLOR_WINDOWTEXT) } }
}

pub unsafe fn page_brush() -> HBRUSH {
    if !DARK {
        return GetSysColorBrush(COLOR_WINDOW);
    }
    if PAGE_BR.is_null() {
        PAGE_BR = CreateSolidBrush(D_PAGE);
    }
    PAGE_BR
}

pub unsafe fn face_brush() -> HBRUSH {
    if !DARK {
        return GetSysColorBrush(COLOR_BTNFACE);
    }
    if FACE_BR.is_null() {
        FACE_BR = CreateSolidBrush(D_FACE);
    }
    FACE_BR
}

unsafe fn fill(hdc: HDC, r: &RECT, color: u32) {
    let b = CreateSolidBrush(color);
    FillRect(hdc, r, b);
    DeleteObject(b);
}

unsafe fn frame(hdc: HDC, r: &RECT, color: u32) {
    let b = CreateSolidBrush(color);
    FrameRect(hdc, r, b);
    DeleteObject(b);
}

unsafe fn draw_text(hdc: HDC, s: &[u16], mut r: RECT, color: u32, fmt: u32) {
    SetBkMode(hdc, TRANSPARENT as _);
    SetTextColor(hdc, color);
    DrawTextW(hdc, s.as_ptr(), s.len() as i32, &mut r, fmt | DT_SINGLELINE | DT_VCENTER);
}

/// Undocumented-but-stable uxtheme ordinals that switch popup menus to dark.
unsafe fn uxtheme(ord: usize) -> Option<unsafe extern "system" fn() -> isize> {
    let lib = LoadLibraryW(w("uxtheme.dll").as_ptr());
    if lib.is_null() {
        return None;
    }
    GetProcAddress(lib, ord as _).map(|f| std::mem::transmute(f))
}

unsafe fn set_app_mode(dark: bool) {
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type Flush = unsafe extern "system" fn();
    if let Some(f) = uxtheme(135) {
        let f: SetPreferredAppMode = std::mem::transmute(f);
        f(if dark { 2 } else { 3 }); // ForceDark / ForceLight
    }
    if let Some(f) = uxtheme(136) {
        let f: Flush = std::mem::transmute(f);
        f();
    }
}

unsafe fn allow_dark(h: HWND, dark: bool) {
    type Allow = unsafe extern "system" fn(HWND, BOOL) -> BOOL;
    if let Some(f) = uxtheme(133) {
        let f: Allow = std::mem::transmute(f);
        f(h, dark as BOOL);
    }
}

unsafe fn style(h: HWND, name: Option<&str>) {
    match name {
        Some(n) => {
            SetWindowTheme(h, w(n).as_ptr(), null());
        }
        None => {
            SetWindowTheme(h, null(), null());
        }
    }
}

/// List views relay header custom-draw so dark headers get light text.
unsafe extern "system" fn list_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if DARK && msg == WM_NOTIFY {
        let nm = &*(lp as *const NMHDR);
        if nm.code == NM_CUSTOMDRAW as u32 && nm.hwndFrom == send(h, LVM_GETHEADER, 0, 0) as HWND {
            let cd = &*(lp as *const NMCUSTOMDRAW);
            if cd.dwDrawStage == CDDS_PREPAINT {
                return CDRF_NOTIFYITEMDRAW as isize;
            }
            if cd.dwDrawStage == CDDS_ITEMPREPAINT {
                SetTextColor(cd.hdc, D_TEXT);
                return CDRF_DODEFAULT as isize;
            }
        }
    }
    DefSubclassProc(h, msg, wp, lp)
}

pub unsafe fn style_list(lv: HWND) {
    SetWindowSubclass(lv, Some(list_proc), 2, 0);
    allow_dark(lv, DARK);
    style(lv, DARK.then_some("DarkMode_Explorer"));
    let hdr = send(lv, LVM_GETHEADER, 0, 0) as HWND;
    allow_dark(hdr, DARK);
    style(hdr, DARK.then_some("DarkMode_ItemsView"));
    let (bk, fg) = if DARK { (D_PAGE, D_TEXT) } else { (GetSysColor(COLOR_WINDOW), GetSysColor(COLOR_WINDOWTEXT)) };
    send(lv, LVM_SETBKCOLOR, 0, bk as isize);
    send(lv, LVM_SETTEXTBKCOLOR, 0, bk as isize);
    send(lv, LVM_SETTEXTCOLOR, 0, fg as isize);
}

pub unsafe fn style_button(b: HWND) {
    allow_dark(b, DARK);
    style(b, DARK.then_some("DarkMode_Explorer"));
}

/// Checkboxes draw their label with theme colors, so dark mode uses the classic look.
pub unsafe fn style_checkbox(b: HWND) {
    style(b, DARK.then_some(""));
    if DARK {
        SetWindowTheme(b, w("").as_ptr(), w("").as_ptr());
    }
}

pub unsafe fn title_bar(h: HWND) {
    let v: BOOL = DARK as BOOL;
    DwmSetWindowAttribute(h, 20, &v as *const _ as _, 4); // DWMWA_USE_IMMERSIVE_DARK_MODE
}

pub unsafe fn set_mode(dark: bool) {
    DARK = dark;
    set_app_mode(dark);
}

// ---- subclassed controls -------------------------------------------------

pub unsafe fn subclass_group(h: HWND) {
    SetWindowSubclass(h, Some(group_proc), 1, 0);
}

pub unsafe fn subclass_tab(h: HWND) {
    SetWindowSubclass(h, Some(tab_proc), 1, 0);
}

pub unsafe fn subclass_status(h: HWND) {
    SetWindowSubclass(h, Some(status_proc), 1, 0);
}

unsafe extern "system" fn group_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if !DARK || msg != WM_PAINT {
        return DefSubclassProc(h, msg, wp, lp);
    }
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(h, &mut ps);
    let old = SelectObject(hdc, FONT);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(h, &mut rc);
    let mut buf = [0u16; 128];
    let n = GetWindowTextW(h, buf.as_mut_ptr(), 128) as usize;
    let mut sz = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(hdc, buf.as_ptr(), n as i32, &mut sz);
    let top = sz.cy / 2;
    frame(hdc, &RECT { left: 0, top, right: rc.right, bottom: rc.bottom }, D_LINE);
    let tr = RECT { left: s(6), top: 0, right: s(6) + sz.cx + s(4), bottom: sz.cy };
    fill(hdc, &tr, D_PAGE);
    draw_text(hdc, &buf[..n], RECT { left: s(8), ..tr }, D_TEXT, DT_LEFT | DT_NOPREFIX);
    SelectObject(hdc, old);
    EndPaint(h, &ps);
    0
}

unsafe extern "system" fn tab_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if !DARK {
        return DefSubclassProc(h, msg, wp, lp);
    }
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(h, &mut ps);
            let old = SelectObject(hdc, FONT);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(h, &mut rc);
            fill(hdc, &rc, D_FACE);
            let mut d = rc;
            send(h, TCM_ADJUSTRECT, 0, &mut d as *mut _ as isize);
            frame(hdc, &RECT { left: d.left - 1, top: d.top - 1, right: d.right + 1, bottom: d.bottom + 1 }, D_LINE);
            let n = send(h, TCM_GETITEMCOUNT, 0, 0) as usize;
            let sel = send(h, TCM_GETCURSEL, 0, 0) as usize;
            for i in 0..n {
                let mut r: RECT = std::mem::zeroed();
                send(h, TCM_GETITEMRECT, i, &mut r as *mut _ as isize);
                let mut buf = [0u16; 64];
                let mut it: TCITEMW = std::mem::zeroed();
                it.mask = TCIF_TEXT;
                it.pszText = buf.as_mut_ptr();
                it.cchTextMax = 64;
                send(h, TCM_GETITEMW, i, &mut it as *mut _ as isize);
                let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
                if i == sel {
                    r.top -= s(2);
                    r.left -= s(2);
                    r.right += s(2);
                }
                fill(hdc, &RECT { bottom: r.bottom + (i == sel) as i32, ..r }, if i == sel { D_PAGE } else { D_TAB });
                let lines = [(r.left, r.bottom, r.left, r.top), (r.left, r.top, r.right, r.top), (r.right - 1, r.top, r.right - 1, r.bottom)];
                let pen = CreatePen(PS_SOLID, 1, D_LINE);
                let op = SelectObject(hdc, pen);
                for (x1, y1, x2, y2) in lines {
                    MoveToEx(hdc, x1, y1, null_mut());
                    LineTo(hdc, x2, y2);
                }
                SelectObject(hdc, op);
                DeleteObject(pen);
                draw_text(hdc, &buf[..len], r, D_TEXT, DT_CENTER);
            }
            SelectObject(hdc, old);
            EndPaint(h, &ps);
            0
        }
        _ => DefSubclassProc(h, msg, wp, lp),
    }
}

unsafe extern "system" fn status_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if !DARK {
        return DefSubclassProc(h, msg, wp, lp);
    }
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(h, &mut ps);
            let old = SelectObject(hdc, FONT);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(h, &mut rc);
            fill(hdc, &rc, D_FACE);
            fill(hdc, &RECT { bottom: rc.top + 1, ..rc }, D_LINE);
            for i in 0..3usize {
                let mut r: RECT = std::mem::zeroed();
                send(h, SB_GETRECT, i, &mut r as *mut _ as isize);
                let mut buf = [0u16; 256];
                let len = (send(h, SB_GETTEXTW, i, buf.as_mut_ptr() as isize) & 0xFFFF) as usize;
                draw_text(hdc, &buf[..len.min(256)], RECT { left: r.left + s(4), ..r }, D_TEXT, DT_LEFT);
                if i < 2 {
                    fill(hdc, &RECT { left: r.right - 1, right: r.right, top: r.top + s(2), bottom: r.bottom - s(2) }, D_LINE);
                }
            }
            SelectObject(hdc, old);
            EndPaint(h, &ps);
            0
        }
        _ => DefSubclassProc(h, msg, wp, lp),
    }
}

// ---- menu bar (UAH messages) ---------------------------------------------

pub const WM_UAHDRAWMENU: u32 = 0x0091;
pub const WM_UAHDRAWMENUITEM: u32 = 0x0092;

#[repr(C)]
struct UahMenu {
    hmenu: HMENU,
    hdc: HDC,
    flags: u32,
}

#[repr(C)]
struct UahDrawMenuItem {
    dis: DRAWITEMSTRUCT,
    um: UahMenu,
    position: i32,
    // metrics follow; not needed
}

unsafe fn menubar_rect(h: HWND) -> RECT {
    let mut mbi: MENUBARINFO = std::mem::zeroed();
    mbi.cbSize = std::mem::size_of::<MENUBARINFO>() as u32;
    GetMenuBarInfo(h, OBJID_MENU, 0, &mut mbi);
    let mut wr: RECT = std::mem::zeroed();
    GetWindowRect(h, &mut wr);
    let mut r = mbi.rcBar;
    OffsetRect(&mut r, -wr.left, -wr.top);
    r.top -= 1;
    r
}

/// Handles the undocumented menu-bar paint messages in dark mode; None = not handled.
pub unsafe fn menu_msg(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    if !DARK {
        return None;
    }
    match msg {
        WM_UAHDRAWMENU => {
            let um = &*(lp as *const UahMenu);
            fill(um.hdc, &menubar_rect(h), D_FACE);
            Some(1)
        }
        WM_UAHDRAWMENUITEM => {
            let d = &*(lp as *const UahDrawMenuItem);
            let mut buf = [0u16; 128];
            let mut mii: MENUITEMINFOW = std::mem::zeroed();
            mii.cbSize = std::mem::size_of::<MENUITEMINFOW>() as u32;
            mii.fMask = MIIM_STRING;
            mii.dwTypeData = buf.as_mut_ptr();
            mii.cch = 127;
            GetMenuItemInfoW(d.um.hmenu, d.position as u32, 1, &mut mii);
            let st = d.dis.itemState;
            let hot = st & (ODS_HOTLIGHT | ODS_SELECTED) != 0;
            let gray = st & (ODS_INACTIVE | ODS_GRAYED | ODS_DISABLED) != 0;
            fill(d.um.hdc, &d.dis.rcItem, if hot { D_HOT } else { D_FACE });
            let mut fmt = DT_CENTER;
            if st & ODS_NOACCEL != 0 {
                fmt |= DT_HIDEPREFIX;
            }
            let old = SelectObject(d.um.hdc, menu_font());
            draw_text(d.um.hdc, &buf[..mii.cch as usize], d.dis.rcItem, if gray { D_GRAY } else { D_TEXT }, fmt);
            SelectObject(d.um.hdc, old);
            Some(1)
        }
        WM_NCPAINT | WM_NCACTIVATE => {
            let r = DefWindowProcW(h, msg, wp, lp);
            // Cover the light separator line Windows draws under the menu bar.
            let mut cr: RECT = std::mem::zeroed();
            GetClientRect(h, &mut cr);
            MapWindowPoints(h, null_mut(), &mut cr as *mut _ as *mut POINT, 2);
            let mut wr: RECT = std::mem::zeroed();
            GetWindowRect(h, &mut wr);
            OffsetRect(&mut cr, -wr.left, -wr.top);
            let line = RECT { left: cr.left, top: cr.top - 1, right: cr.right, bottom: cr.top };
            let hdc = GetWindowDC(h);
            fill(hdc, &line, D_FACE);
            ReleaseDC(h, hdc);
            Some(r)
        }
        _ => None,
    }
}

unsafe fn menu_font() -> HFONT {
    static mut MF: HFONT = null_mut();
    static mut MF_DPI: i32 = 0;
    if MF.is_null() || MF_DPI != DPI {
        let mut ncm: NONCLIENTMETRICSW = std::mem::zeroed();
        ncm.cbSize = std::mem::size_of::<NONCLIENTMETRICSW>() as u32;
        windows_sys::Win32::UI::HiDpi::SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS, ncm.cbSize, &mut ncm as *mut _ as _, 0, DPI as u32);
        if !MF.is_null() {
            DeleteObject(MF);
        }
        MF = CreateFontIndirectW(&ncm.lfMenuFont);
        MF_DPI = DPI;
    }
    MF
}
