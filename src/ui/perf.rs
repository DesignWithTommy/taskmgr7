//! Performance tab: meters, history graphs and the three counter group boxes.
use super::graph::{self, *};
use super::*;
use crate::App;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNA};

pub struct PerfUi {
    groups: [HWND; 7], // cpu, cpu hist, mem, mem hist, phys, kernel, system
    pub graphs: [HWND; 4], // cpu meter, cpu hist, mem meter, mem hist
    labels: [HWND; 11],
    vals: [HWND; 11],
    pub b_resmon: HWND,
    io_groups: [HWND; 3],
    pub io_graphs: [HWND; 3],
}

const LABELS: [&str; 11] = ["Total", "Cached", "Available", "Free", "Paged", "Nonpaged", "Handles", "Threads", "Processes", "Up Time", "Commit (MB)"];

impl PerfUi {
    pub fn new() -> Self {
        PerfUi { groups: [null_mut(); 7], graphs: [null_mut(); 4], labels: [null_mut(); 11], vals: [null_mut(); 11], b_resmon: null_mut(), io_groups: [null_mut(); 3], io_graphs: [null_mut(); 3] }
    }
}

pub unsafe fn create(a: &mut App) {
    let p = a.pages[TAB_PERF];
    let x = &mut a.perf;
    // Children that sit inside group boxes are created first so they stay above them.
    x.graphs = [
        graph::create(p, GK_CPU_METER),
        graph::create(p, GK_CPU_HIST),
        graph::create(p, GK_MEM_METER),
        graph::create(p, GK_MEM_HIST),
    ];
    for i in 0..11 {
        x.labels[i] = label(p, LABELS[i], false);
        x.vals[i] = label(p, "0", true);
    }
    x.io_graphs = [graph::create(p, GK_DISK), graph::create(p, GK_NETIO), graph::create(p, GK_GPU)];
    for (i, n) in ["Disk I/O", "Network I/O", "GPU"].iter().enumerate() {
        x.io_groups[i] = group(p, n);
        super::theme::subclass_group(x.io_groups[i]);
    }
    x.b_resmon = button(p, "&Resource Monitor...", ID_BTN_RESMON);
    let names = ["CPU Usage", "CPU Usage History", "Memory", "Physical Memory Usage History", "Physical Memory (MB)", "Kernel Memory (MB)", "System"];
    for (i, n) in names.iter().enumerate() {
        x.groups[i] = group(p, n);
        super::theme::subclass_group(x.groups[i]);
    }
}

pub unsafe fn layout(a: &App, cx: i32, cy: i32) {
    let x = &a.perf;
    let m = s(7);
    let gap = s(6);
    let lw = s(80);
    let rowh = s(14);
    let gtop = s(17);
    let gbot = s(7);
    let phys_h = gtop + 4 * rowh + gbot;
    let kern_h = gtop + 2 * rowh + gbot;
    let sys_h = gtop + 5 * rowh + gbot;
    let lower_h = phys_h + gap + kern_h;
    let top_area = cy - 2 * m - gap - lower_h;
    let io = a.set.flags & crate::settings::F_IOGRAPHS != 0;
    let rows_n = if io { 3 } else { 2 };
    let rh = (top_area - gap * (rows_n - 1)) / rows_n;
    let iw = (cx - 2 * m - 2 * gap) / 3;
    for i in 0..3 {
        let show = if io { SW_SHOWNA } else { SW_HIDE };
        ShowWindow(x.io_groups[i], show);
        ShowWindow(x.io_graphs[i], show);
        if io {
            let gx = m + i as i32 * (iw + gap);
            let gy = m + 2 * (rh + gap);
            place(x.io_groups[i], gx, gy, iw, rh);
            place(x.io_graphs[i], gx + s(9), gy + s(19), iw - s(18), rh - s(28));
        }
    }
    let rw = cx - 2 * m - lw - gap;
    let inset = |h: HWND, gx: i32, gy: i32, gw: i32, gh: i32| place(h, gx + s(9), gy + s(19), gw - s(18), gh - s(28));

    let y1 = m;
    let y2 = m + rh + gap;
    place(x.groups[0], m, y1, lw, rh);
    place(x.groups[1], m + lw + gap, y1, rw, rh);
    place(x.groups[2], m, y2, lw, rh);
    place(x.groups[3], m + lw + gap, y2, rw, rh);
    inset(x.graphs[0], m, y1, lw, rh);
    inset(x.graphs[1], m + lw + gap, y1, rw, rh);
    inset(x.graphs[2], m, y2, lw, rh);
    inset(x.graphs[3], m + lw + gap, y2, rw, rh);

    let y3 = cy - m - lower_h;
    let colw = (cx - 2 * m - gap) / 2;
    let x2 = m + colw + gap;
    let w2 = cx - m - x2;
    place(x.groups[4], m, y3, colw, phys_h);
    place(x.groups[5], m, y3 + phys_h + gap, colw, kern_h);
    place(x.groups[6], x2, y3, w2, sys_h);
    let rows = |first: usize, n: usize, gx: i32, gy: i32, gw: i32| {
        for r in 0..n {
            let y = gy + gtop + r as i32 * rowh;
            place(x.labels[first + r], gx + s(9), y, gw / 2, rowh);
            place(x.vals[first + r], gx + gw / 2, y, gw / 2 - s(9), rowh);
        }
    };
    rows(0, 4, m, y3, colw);
    rows(4, 2, m, y3 + phys_h + gap, colw);
    rows(6, 5, x2, y3, w2);
    let bw = s(115);
    let bh = s(23);
    place(x.b_resmon, cx - m - bw, cy - m - bh, bw, bh);
}

pub fn mem_label(mb: u64) -> String {
    if mb >= 1000 {
        format!("{:.2} GB", mb as f64 / 1024.0)
    } else {
        format!("{} MB", mb)
    }
}

pub unsafe fn refresh(a: &App) {
    let m = &a.mem;
    let up = m.uptime;
    let vals = [
        m.total_mb.to_string(),
        m.cached_mb.to_string(),
        m.avail_mb.to_string(),
        m.free_mb.to_string(),
        m.paged_mb.to_string(),
        m.nonpaged_mb.to_string(),
        m.handles.to_string(),
        m.threads.to_string(),
        a.procs.list.len().to_string(),
        format!("{}:{:02}:{:02}:{:02}", up / 86400, up / 3600 % 24, up / 60 % 60, up % 60),
        format!("{} / {}", m.commit_mb, m.commit_limit_mb),
    ];
    for (h, v) in a.perf.vals.iter().zip(vals.iter()) {
        set_text(*h, v);
    }
    for g in a.perf.graphs.iter().chain(a.perf.io_graphs.iter()) {
        InvalidateRect(*g, std::ptr::null(), 0);
    }
}
