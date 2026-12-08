//! Virtual (owner-data) report list with per-cell dirty tracking.
//!
//! Each refresh diffs the new rows against the old ones. When the row set and
//! order are unchanged, every row gets a dirty bitmask (one bit per column) and
//! only the changed cells of visible rows are invalidated, so a steady list
//! repaints almost nothing. Any structural change falls back to a full repaint.
use crate::win::*;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, PartialEq)]
pub enum Key {
    S(String),
    N(f64),
}

#[derive(Clone)]
pub struct Row {
    pub id: u64,
    pub cells: Vec<String>,
    pub keys: Vec<Key>,
    pub image: i32,
    /// Row background (COLORREF), or NO_COLOR.
    pub color: u32,
}

pub const NO_COLOR: u32 = u32::MAX;

pub struct VList {
    pub hwnd: HWND,
    pub rows: Vec<Row>,
    pub sort_col: Option<usize>,
    pub desc: bool,
    pub ncols: usize,
}

impl VList {
    pub fn empty() -> Self {
        VList { hwnd: null_mut(), rows: Vec::new(), sort_col: None, desc: false, ncols: 0 }
    }

    pub unsafe fn create(parent: HWND, id: usize, single: bool, drag: bool) -> Self {
        let mut style = WS_VISIBLE | WS_TABSTOP | LVS_REPORT as u32 | LVS_OWNERDATA as u32 | LVS_SHOWSELALWAYS as u32 | LVS_SHAREIMAGELISTS as u32;
        if single {
            style |= LVS_SINGLESEL as u32;
        }
        let h = child("SysListView32", "", style, WS_EX_CLIENTEDGE, parent, id);
        let mut ex = LVS_EX_FULLROWSELECT as u32 | LVS_EX_DOUBLEBUFFER as u32;
        if drag {
            ex |= LVS_EX_HEADERDRAGDROP as u32;
        }
        send(h, LVM_SETEXTENDEDLISTVIEWSTYLE, ex as usize, ex as isize);
        VList { hwnd: h, ..Self::empty() }
    }

    pub unsafe fn set_columns(&mut self, cols: &[(&str, i32, bool)]) {
        while send(self.hwnd, LVM_DELETECOLUMN, 0, 0) != 0 {}
        for (i, (t, width, right)) in cols.iter().enumerate() {
            let mut tw = w(t);
            let mut c: LVCOLUMNW = std::mem::zeroed();
            c.mask = LVCF_TEXT | LVCF_WIDTH | LVCF_FMT | LVCF_SUBITEM;
            c.fmt = if *right && i > 0 { LVCFMT_RIGHT } else { LVCFMT_LEFT };
            c.cx = s(*width);
            c.pszText = tw.as_mut_ptr();
            c.iSubItem = i as i32;
            send(self.hwnd, LVM_INSERTCOLUMNW, i, &c as *const _ as isize);
        }
        self.ncols = cols.len();
        self.rows.clear();
        send(self.hwnd, LVM_SETITEMCOUNT, 0, 0);
    }

    unsafe fn set_state(&self, i: usize, state: u32, mask: u32) {
        let mut it: LVITEMW = std::mem::zeroed();
        it.state = state;
        it.stateMask = mask;
        send(self.hwnd, LVM_SETITEMSTATE, i, &it as *const _ as isize);
    }

    unsafe fn next(&self, start: isize, flag: u32) -> isize {
        send(self.hwnd, LVM_GETNEXTITEM, start as usize, flag as isize)
    }

    pub unsafe fn selected(&self) -> Vec<usize> {
        let mut v = Vec::new();
        let mut i: isize = -1;
        loop {
            i = self.next(i, LVNI_SELECTED);
            if i < 0 {
                break;
            }
            v.push(i as usize);
        }
        v
    }

    pub unsafe fn selected_ids(&self) -> Vec<u64> {
        self.selected().into_iter().filter_map(|i| self.rows.get(i).map(|r| r.id)).collect()
    }

    unsafe fn focused_id(&self) -> Option<u64> {
        let i = self.next(-1, LVNI_FOCUSED);
        if i < 0 {
            None
        } else {
            self.rows.get(i as usize).map(|r| r.id)
        }
    }

    pub unsafe fn select_ids(&self, ids: &[u64]) {
        self.set_state(usize::MAX, 0, LVIS_SELECTED | LVIS_FOCUSED);
        let mut first = true;
        for (i, r) in self.rows.iter().enumerate() {
            if ids.contains(&r.id) {
                let st = if first { LVIS_SELECTED | LVIS_FOCUSED } else { LVIS_SELECTED };
                self.set_state(i, st, st);
                if first {
                    send(self.hwnd, LVM_ENSUREVISIBLE, i, 0);
                    first = false;
                }
            }
        }
        SetFocus(self.hwnd);
    }

    fn sort(&mut self) {
        if let Some(c) = self.sort_col {
            let d = self.desc;
            self.rows.sort_by(|a, b| {
                let o = match (a.keys.get(c), b.keys.get(c)) {
                    (Some(Key::N(x)), Some(Key::N(y))) => x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal),
                    (Some(Key::S(x)), Some(Key::S(y))) => x.cmp(y),
                    _ => std::cmp::Ordering::Equal,
                };
                if d {
                    o.reverse()
                } else {
                    o
                }
            });
        }
    }

    pub unsafe fn update(&mut self, rows: Vec<Row>) {
        let old = std::mem::replace(&mut self.rows, rows);
        self.sort();
        let same_shape = old.len() == self.rows.len() && old.iter().zip(&self.rows).all(|(a, b)| a.id == b.id);
        if same_shape {
            // Smart refresh: invalidate only dirty cells of visible rows.
            let top = send(self.hwnd, LVM_GETTOPINDEX, 0, 0).max(0) as usize;
            let per = send(self.hwnd, LVM_GETCOUNTPERPAGE, 0, 0).max(0) as usize + 1;
            let end = (top + per).min(self.rows.len());
            for i in top..end {
                let (a, b) = (&old[i], &self.rows[i]);
                let mut dirty: u64 = 0;
                for c in 0..b.cells.len().min(64) {
                    if a.cells.get(c) != b.cells.get(c) {
                        dirty |= 1 << c;
                    }
                }
                if a.image != b.image {
                    dirty |= 1;
                }
                if a.color != b.color {
                    dirty = u64::MAX >> (64 - b.cells.len().clamp(1, 64));
                }
                if dirty == 0 {
                    continue;
                }
                for c in 0..64 {
                    if dirty & (1 << c) == 0 {
                        continue;
                    }
                    let mut rc = RECT { left: LVIR_LABEL as i32, top: c, right: 0, bottom: 0 };
                    if send(self.hwnd, LVM_GETSUBITEMRECT, i, &mut rc as *mut _ as isize) != 0 {
                        InvalidateRect(self.hwnd, &rc, 0);
                    }
                }
            }
            return;
        }
        self.full_refresh(old);
    }

    /// Structural change: keep selection/focus by id, repaint everything.
    unsafe fn full_refresh(&mut self, old: Vec<Row>) {
        let new = std::mem::replace(&mut self.rows, old);
        let sel = self.selected_ids();
        let foc = self.focused_id();
        self.rows = new;
        send(self.hwnd, LVM_SETITEMCOUNT, self.rows.len(), (LVSICF_NOINVALIDATEALL | LVSICF_NOSCROLL) as isize);
        self.set_state(usize::MAX, 0, LVIS_SELECTED | LVIS_FOCUSED);
        for (i, r) in self.rows.iter().enumerate() {
            let mut st = 0;
            if sel.contains(&r.id) {
                st |= LVIS_SELECTED;
            }
            if foc == Some(r.id) {
                st |= LVIS_FOCUSED;
            }
            if st != 0 {
                self.set_state(i, st, st);
            }
        }
        InvalidateRect(self.hwnd, null(), 0);
    }

    pub unsafe fn column_click(&mut self, col: usize) {
        if self.sort_col == Some(col) {
            self.desc = !self.desc;
        } else {
            self.sort_col = Some(col);
            self.desc = false;
        }
        let old = self.rows.clone();
        self.sort();
        self.full_refresh(old);
    }

    /// NM_CUSTOMDRAW from the list: paint the row's background color.
    pub unsafe fn custom_draw(&self, lp: isize) -> isize {
        let cd = &mut *(lp as *mut NMLVCUSTOMDRAW);
        match cd.nmcd.dwDrawStage {
            CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW as isize,
            CDDS_ITEMPREPAINT => {
                if let Some(r) = self.rows.get(cd.nmcd.dwItemSpec) {
                    if r.color != NO_COLOR {
                        cd.clrTextBk = r.color;
                    }
                }
                CDRF_DODEFAULT as isize
            }
            _ => CDRF_DODEFAULT as isize,
        }
    }

    pub unsafe fn dispinfo(&self, di: *mut NMLVDISPINFOW) {
        let it = &mut (*di).item;
        let Some(row) = self.rows.get(it.iItem as usize) else { return };
        if it.mask & LVIF_TEXT != 0 && !it.pszText.is_null() && it.cchTextMax > 0 {
            let s = row.cells.get(it.iSubItem as usize).map(|s| s.as_str()).unwrap_or("");
            let max = it.cchTextMax as usize - 1;
            let mut n = 0;
            for c in s.encode_utf16() {
                if n >= max {
                    break;
                }
                *it.pszText.add(n) = c;
                n += 1;
            }
            *it.pszText.add(n) = 0;
        }
        if it.mask & LVIF_IMAGE != 0 {
            it.iImage = row.image;
        }
    }
}
