//! Networking tab: one history graph per adapter above the adapter list.
use super::graph::{self, *};
use super::listview::{Key, Row, VList, NO_COLOR};
use super::*;
use crate::sys::net::{speed_text, util_text};
use crate::App;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;

pub struct NetUi {
    pub lv: VList,
    pub graph: HWND,
}

impl NetUi {
    pub fn new() -> Self {
        NetUi { lv: VList::empty(), graph: null_mut() }
    }
}

pub unsafe fn create(a: &mut App) {
    let p = a.pages[TAB_NET];
    a.net_ui.graph = graph::create(p, GK_NET);
    a.net_ui.lv = VList::create(p, ID_LV_NET, true, true);
    a.net_ui.lv.set_columns(&[("Adapter Name", 110, false), ("Network Utilization", 110, true), ("Link Speed", 70, true), ("State", 80, false)]);
}

pub unsafe fn layout(a: &App, cx: i32, cy: i32) {
    let m = s(7);
    let lh = s(100);
    place(a.net_ui.graph, m, m, cx - 2 * m, cy - 3 * m - lh);
    place(a.net_ui.lv.hwnd, m, cy - m - lh, cx - 2 * m, lh);
}

pub unsafe fn refresh(a: &mut App) {
    let rows = a
        .net
        .list
        .iter()
        .map(|n| Row {
            id: n.index as u64,
            cells: vec![n.name.clone(), util_text(n.util), speed_text(n.speed), if n.up { "Connected" } else { "Disconnected" }.into()],
            keys: vec![Key::S(n.name.to_lowercase()), Key::N(n.util as f64), Key::N(n.speed as f64), Key::S(n.up.to_string())],
            image: 0,
            color: NO_COLOR,
        })
        .collect();
    a.net_ui.lv.update(rows);
    InvalidateRect(a.net_ui.graph, std::ptr::null(), 0);
}

fn scale_for(max: f32) -> f32 {
    for s in [0.5, 1.0, 2.0, 5.0, 10.0, 25.0, 50.0, 100.0] {
        if max <= s {
            return s;
        }
    }
    100.0
}

fn pct_label(v: f32) -> String {
    if v.fract() == 0.0 {
        format!("{} %", v as i32)
    } else {
        format!("{} %", v)
    }
}

pub unsafe fn paint(a: &App, hdc: HDC, cx: i32, cy: i32) {
    fill(hdc, 0, 0, cx, cy, super::theme::page_bg());
    let list = &a.net.list;
    if list.is_empty() {
        return;
    }
    let th = s(15);
    let minh = s(70);
    let n = (list.len() as i32).min((cy / minh).max(1));
    let bh = cy / n;
    let label_w = if a.set.net_scale != 0 { s(42) } else { 0 };
    let samples = ((cx - label_w) / s(2).max(1)) as usize + 1;
    for (i, ad) in list.iter().take(n as usize).enumerate() {
        let y = i as i32 * bh;
        graph::text(hdc, &ad.name, RECT { left: 0, top: y, right: cx, bottom: y + th }, super::theme::text(), DT_LEFT | DT_VCENTER);
        let gy = y + th;
        let gh = bh - th - s(6);
        let mut series: Vec<(&Hist, u32)> = Vec::new();
        if a.set.net_total != 0 {
            series.push((&ad.total, GREEN));
        }
        if a.set.net_recv != 0 {
            series.push((&ad.recv, YELLOW));
        }
        if a.set.net_sent != 0 {
            series.push((&ad.sent, RED));
        }
        let max = series.iter().flat_map(|(h, _)| h.iter().take(samples)).fold(0.0f32, |m, v| m.max(*v));
        let scale = scale_for(max);
        if label_w > 0 {
            let col = super::theme::text();
            let r = |t: i32, b: i32| RECT { left: 0, top: t, right: label_w - s(4), bottom: b };
            graph::text(hdc, &pct_label(scale), r(gy, gy + th), col, DT_RIGHT | DT_TOP);
            graph::text(hdc, &pct_label(scale / 2.0), r(gy + gh / 2 - th / 2, gy + gh / 2 + th / 2), col, DT_RIGHT | DT_VCENTER);
            graph::text(hdc, "0 %", r(gy + gh - th, gy + gh), col, DT_RIGHT | DT_BOTTOM);
        }
        history(hdc, label_w, gy, cx - label_w, gh, a.offset, &series, scale);
    }
}
