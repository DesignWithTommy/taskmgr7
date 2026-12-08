//! Black/green history graphs and LED meters, drawn with GDI into a back buffer.
use crate::win::*;
use std::collections::VecDeque;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub type Hist = VecDeque<f32>;
const HIST_MAX: usize = 2000;

pub fn push(h: &mut Hist, v: f32) {
    h.push_front(v);
    if h.len() > HIST_MAX {
        h.pop_back();
    }
}

pub const GK_CPU_METER: isize = 1;
pub const GK_CPU_HIST: isize = 2;
pub const GK_MEM_METER: isize = 3;
pub const GK_MEM_HIST: isize = 4;
pub const GK_NET: isize = 5;
pub const GK_DISK: isize = 6;
pub const GK_NETIO: isize = 7;
pub const GK_GPU: isize = 8;

pub const GRID: u32 = rgb(0, 128, 64);
pub const GREEN: u32 = rgb(0, 255, 0);
pub const DIM: u32 = rgb(0, 128, 0);
pub const RED: u32 = rgb(255, 0, 0);
pub const YELLOW: u32 = rgb(255, 255, 0);
pub const MEMLINE: u32 = rgb(0, 160, 255);

pub unsafe fn register() {
    let cls = w("TM7Graph");
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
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

pub unsafe fn create(parent: HWND, kind: isize) -> HWND {
    let h = child("TM7Graph", "", WS_VISIBLE, 0, parent, 0);
    SetWindowLongPtrW(h, GWLP_USERDATA, kind);
    h
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(h, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(h, &mut rc);
            let (cw, ch) = (rc.right, rc.bottom);
            if cw > 0 && ch > 0 {
                let mdc = CreateCompatibleDC(hdc);
                let bmp = CreateCompatibleBitmap(hdc, cw, ch);
                let old = SelectObject(mdc, bmp);
                let oldf = SelectObject(mdc, FONT);
                crate::paint_graph(GetWindowLongPtrW(h, GWLP_USERDATA), mdc, cw, ch);
                BitBlt(hdc, 0, 0, cw, ch, mdc, 0, 0, SRCCOPY);
                SelectObject(mdc, oldf);
                SelectObject(mdc, old);
                DeleteObject(bmp);
                DeleteDC(mdc);
            }
            EndPaint(h, &ps);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

pub unsafe fn fill(hdc: HDC, x: i32, y: i32, cx: i32, cy: i32, color: u32) {
    let b = CreateSolidBrush(color);
    FillRect(hdc, &RECT { left: x, top: y, right: x + cx, bottom: y + cy }, b);
    DeleteObject(b);
}

pub unsafe fn text(hdc: HDC, s: &str, mut rc: RECT, color: u32, fmt: u32) {
    SetBkMode(hdc, TRANSPARENT as _);
    SetTextColor(hdc, color);
    let ws: Vec<u16> = s.encode_utf16().collect();
    DrawTextW(hdc, ws.as_ptr(), ws.len() as i32, &mut rc, fmt | DT_SINGLELINE | DT_NOPREFIX);
}

/// Scrolling grid with one polyline per series (newest sample at the right edge).
pub unsafe fn history(hdc: HDC, x: i32, y: i32, cx: i32, cy: i32, offset: i32, series: &[(&Hist, u32)], scale: f32) {
    if cx <= 0 || cy <= 0 {
        return;
    }
    fill(hdc, x, y, cx, cy, 0);
    let g = s(12).max(4);
    let pen = CreatePen(PS_SOLID, 1, GRID);
    let old = SelectObject(hdc, pen);
    let mut gx = x + cx - 1 - (offset % g);
    while gx >= x {
        MoveToEx(hdc, gx, y, null_mut());
        LineTo(hdc, gx, y + cy);
        gx -= g;
    }
    let mut gy = y;
    while gy < y + cy {
        MoveToEx(hdc, x, gy, null_mut());
        LineTo(hdc, x + cx, gy);
        gy += g;
    }
    SelectObject(hdc, old);
    DeleteObject(pen);
    let step = s(2).max(1);
    for (hist, color) in series {
        let mut pts: Vec<POINT> = Vec::new();
        for (i, v) in hist.iter().enumerate() {
            let px = x + cx - 1 - i as i32 * step;
            let py = y + cy - 1 - ((v / scale).clamp(0.0, 1.0) * (cy - 1) as f32).round() as i32;
            pts.push(POINT { x: px.max(x), y: py });
            if px < x {
                break;
            }
        }
        if pts.len() >= 2 {
            let pen = CreatePen(PS_SOLID, 1, *color);
            let old = SelectObject(hdc, pen);
            Polyline(hdc, pts.as_ptr(), pts.len() as i32);
            SelectObject(hdc, old);
            DeleteObject(pen);
        }
    }
}

/// LED-segment meter with the value text underneath, Win7 style.
pub unsafe fn meter(hdc: HDC, cx: i32, cy: i32, pct: f32, kpct: Option<f32>, label: &str) {
    fill(hdc, 0, 0, cx, cy, 0);
    let th = s(14);
    text(hdc, label, RECT { left: 0, top: cy - th - s(3), right: cx, bottom: cy - s(3) }, GREEN, DT_CENTER | DT_VCENTER);
    let top = s(6);
    let bottom = cy - th - s(6);
    let step = s(3).max(3);
    let segh = step - (step / 3).max(1);
    let n = ((bottom - top) / step).max(1);
    let lit = ((pct / 100.0) * n as f32).round() as i32;
    let klit = kpct.map(|k| ((k / 100.0) * n as f32).round() as i32).unwrap_or(0);
    let colw = (cx * 3 / 10).max(4);
    let gap = s(1).max(1);
    let x1 = cx / 2 - colw - gap / 2;
    let x2 = cx / 2 + (gap + 1) / 2;
    for i in 0..n {
        let yb = bottom - i * step;
        let c = if i < klit {
            RED
        } else if i < lit {
            GREEN
        } else {
            DIM
        };
        fill(hdc, x1, yb - segh, colw, segh, c);
        fill(hdc, x2, yb - segh, colw, segh, c);
    }
}

/// One small graph per logical CPU, wrapped into rows like Win7.
pub unsafe fn cpu_multi(hdc: HDC, cx: i32, cy: i32, offset: i32, hists: &[Hist], khists: Option<&[Hist]>) {
    fill(hdc, 0, 0, cx, cy, super::theme::page_bg());
    let n = hists.len().max(1) as i32;
    let rows = (n + 7) / 8;
    let cols = (n + rows - 1) / rows;
    let gap = s(5);
    let gw = (cx - gap * (cols - 1)) / cols;
    let gh = (cy - gap * (rows - 1)) / rows;
    for i in 0..hists.len() as i32 {
        let (r, c) = (i / cols, i % cols);
        let x = c * (gw + gap);
        let y = r * (gh + gap);
        let mut series = vec![(&hists[i as usize], GREEN)];
        if let Some(k) = khists {
            series.push((&k[i as usize], RED));
        }
        history(hdc, x, y, gw, gh, offset, &series, 100.0);
    }
}

/// Auto-scaled history of byte rates with a caption, for the I/O graphs.
pub unsafe fn rates(hdc: HDC, cx: i32, cy: i32, offset: i32, series: &[(&Hist, u32)], captions: &[String]) {
    let n = (cx / s(2).max(1)) as usize + 1;
    let peak = series.iter().flat_map(|(h, _)| h.iter().take(n)).cloned().fold(0.0f32, f32::max);
    history(hdc, 0, 0, cx, cy, offset, series, (peak * 1.1).max(64.0 * 1024.0));
    for (i, (c, (_, color))) in captions.iter().zip(series).enumerate() {
        let top = s(2) + i as i32 * s(13);
        text(hdc, c, RECT { left: s(3), top, right: cx, bottom: top + s(14) }, *color, DT_LEFT | DT_TOP);
    }
}
