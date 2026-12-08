//! Small Win32 helpers shared by every page.
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Diagnostics::Debug::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub static mut FONT: HFONT = null_mut();
pub static mut DPI: i32 = 96;

pub fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_buf(b: &[u16]) -> String {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n])
}

pub unsafe fn from_ptr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

/// Scale a 96-DPI pixel value to the window's DPI.
pub fn s(v: i32) -> i32 {
    unsafe { (v * DPI + 48) / 96 }
}

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

pub unsafe fn hinst() -> HINSTANCE {
    GetModuleHandleW(null())
}

pub unsafe fn make_font() {
    if !FONT.is_null() {
        DeleteObject(FONT);
    }
    let mut lf: LOGFONTW = std::mem::zeroed();
    lf.lfHeight = -((8 * DPI + 36) / 72);
    lf.lfWeight = 400;
    lf.lfCharSet = DEFAULT_CHARSET as _;
    lf.lfQuality = CLEARTYPE_QUALITY as _;
    for (i, c) in "Tahoma".encode_utf16().enumerate() {
        lf.lfFaceName[i] = c;
    }
    FONT = CreateFontIndirectW(&lf);
}

pub unsafe fn send(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    SendMessageW(h, msg, wp, lp)
}

pub unsafe fn child(class: &str, text: &str, style: u32, ex: u32, parent: HWND, id: usize) -> HWND {
    let c = w(class);
    let t = w(text);
    let h = CreateWindowExW(
        ex,
        c.as_ptr(),
        t.as_ptr(),
        WS_CHILD | WS_CLIPSIBLINGS | style,
        0,
        0,
        0,
        0,
        parent,
        id as HMENU,
        hinst(),
        null(),
    );
    send(h, WM_SETFONT, FONT as usize, 0);
    h
}

pub unsafe fn button(parent: HWND, text: &str, id: usize) -> HWND {
    child("BUTTON", text, WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32, 0, parent, id)
}

pub unsafe fn label(parent: HWND, text: &str, right: bool) -> HWND {
    let st = if right { 2u32 } else { 0u32 };
    child("STATIC", text, WS_VISIBLE | st | 0x80, 0, parent, 0)
}

pub unsafe fn group(parent: HWND, text: &str) -> HWND {
    child("BUTTON", text, WS_VISIBLE | BS_GROUPBOX as u32, 0, parent, 0)
}

/// Set a window's text only when it changed, so statics do not flicker.
pub unsafe fn set_text(h: HWND, s: &str) {
    let mut buf = [0u16; 512];
    let n = GetWindowTextW(h, buf.as_mut_ptr(), 512);
    if String::from_utf16_lossy(&buf[..n as usize]) != s {
        SetWindowTextW(h, w(s).as_ptr());
    }
}

pub unsafe fn place(h: HWND, x: i32, y: i32, cx: i32, cy: i32) {
    SetWindowPos(h, null_mut(), x, y, cx.max(0), cy.max(0), SWP_NOZORDER | SWP_NOACTIVATE);
}

pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn kb(bytes: u64) -> String {
    format!("{} K", thousands(bytes / 1024))
}

pub unsafe fn msgbox(owner: HWND, text: &str, title: &str, flags: u32) -> i32 {
    MessageBoxW(owner, w(text).as_ptr(), w(title).as_ptr(), flags)
}

pub unsafe fn error_text(code: u32) -> String {
    let mut buf = [0u16; 512];
    let n = FormatMessageW(
        FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
        null(),
        code,
        0,
        buf.as_mut_ptr(),
        512,
        null(),
    );
    String::from_utf16_lossy(&buf[..n as usize]).trim().to_string()
}

/// Win7-style confirmation: a task dialog with one action button and Cancel.
pub unsafe fn confirm(owner: HWND, main: &str, content: &str, button: &str) -> bool {
    let t = w("Windows Task Manager");
    let m = w(main);
    let c = w(content);
    let b = w(button);
    let btn = TASKDIALOG_BUTTON { nButtonID: 100, pszButtonText: b.as_ptr() };
    let mut cfg: TASKDIALOGCONFIG = std::mem::zeroed();
    cfg.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
    cfg.hwndParent = owner;
    cfg.dwFlags = TDF_POSITION_RELATIVE_TO_WINDOW as _;
    cfg.dwCommonButtons = TDCBF_CANCEL_BUTTON as _;
    cfg.pszWindowTitle = t.as_ptr();
    cfg.pszMainInstruction = m.as_ptr();
    cfg.pszContent = c.as_ptr();
    cfg.cButtons = 1;
    cfg.pButtons = &btn;
    cfg.nDefaultButton = IDCANCEL as _;
    let mut r = 0;
    TaskDialogIndirect(&cfg, &mut r, null_mut(), null_mut());
    r == 100
}
