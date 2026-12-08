pub mod apps;
pub mod graph;
pub mod find;
pub mod listview;
pub mod net;
pub mod perf;
pub mod procs;
pub mod props;
pub mod svcs;
pub mod theme;
pub mod users;

pub const TAB_APPS: usize = 0;
pub const TAB_PROCS: usize = 1;
pub const TAB_SVCS: usize = 2;
pub const TAB_PERF: usize = 3;
pub const TAB_NET: usize = 4;
pub const TAB_USERS: usize = 5;

// menu commands
pub const IDM_NEWTASK: usize = 100;
pub const IDM_EXIT: usize = 101;
pub const IDM_FIND: usize = 102;
pub const IDM_ONTOP: usize = 110;
pub const IDM_MINUSE: usize = 111;
pub const IDM_HIDEMIN: usize = 112;
pub const IDM_FULLNAME: usize = 113;
pub const IDM_DARK: usize = 114;
pub const IDM_REFRESH: usize = 120;
pub const IDM_SPEED: usize = 121; // ..=124 high, normal, low, paused
pub const IDM_LARGE: usize = 130;
pub const IDM_SMALL: usize = 131;
pub const IDM_DETAILS: usize = 132;
pub const IDM_SELCOLS: usize = 133;
pub const IDM_CPU_ONE: usize = 134;
pub const IDM_CPU_PER: usize = 135;
pub const IDM_KERNEL: usize = 136;
pub const IDM_NET_SENT: usize = 137;
pub const IDM_NET_RECV: usize = 138;
pub const IDM_NET_TOTAL: usize = 139;
pub const IDM_NET_SCALE: usize = 140;
pub const IDM_TREE: usize = 141;
pub const IDM_LOWER: usize = 142;
pub const IDM_LOWER_HANDLES: usize = 143;
pub const IDM_LOWER_DLLS: usize = 144;
pub const IDM_HIGHLIGHT: usize = 145;
pub const IDM_IOGRAPHS: usize = 146;
pub const IDM_TILEH: usize = 150;
pub const IDM_TILEV: usize = 151;
pub const IDM_WMIN: usize = 152;
pub const IDM_WMAX: usize = 153;
pub const IDM_CASCADE: usize = 154;
pub const IDM_FRONT: usize = 155;
pub const IDM_HELP: usize = 160;
pub const IDM_ABOUT: usize = 161;

// context menu commands
pub const CM_SWITCH: usize = 200;
pub const CM_FRONT: usize = 201;
pub const CM_MIN: usize = 202;
pub const CM_MAX: usize = 203;
pub const CM_ENDTASK: usize = 204;
pub const CM_GOTOPROC: usize = 205;
pub const CM_OPENLOC: usize = 210;
pub const CM_ENDPROC: usize = 211;
pub const CM_ENDTREE: usize = 212;
pub const CM_PROPS: usize = 213;
pub const CM_GOTOSVC: usize = 214;
pub const CM_SUSPEND: usize = 215;
pub const CM_RESUME: usize = 216;
pub const CM_FILEPROPS: usize = 217;
pub const CM_PRI: usize = 220; // ..=225
pub const CM_SVC_START: usize = 230;
pub const CM_SVC_STOP: usize = 231;
pub const CM_SVC_GOTOPROC: usize = 232;
pub const CM_TRAY_RESTORE: usize = 240;
pub const CM_TRAY_CLOSE: usize = 241;

// controls
pub const ID_TAB: usize = 1000;
pub const ID_STATUS: usize = 1001;
pub const ID_LV_APPS: usize = 1010;
pub const ID_BTN_ENDTASK: usize = 1011;
pub const ID_BTN_SWITCH: usize = 1012;
pub const ID_BTN_NEWTASK: usize = 1013;
pub const ID_LV_PROCS: usize = 1020;
pub const ID_BTN_ALLUSERS: usize = 1021;
pub const ID_BTN_ENDPROC: usize = 1022;
pub const ID_LV_LOWER: usize = 1023;
pub const ID_LV_SVCS: usize = 1030;
pub const ID_BTN_SERVICES: usize = 1031;
pub const ID_BTN_RESMON: usize = 1040;
pub const ID_LV_NET: usize = 1050;
pub const ID_LV_USERS: usize = 1060;
pub const ID_BTN_DISCONNECT: usize = 1061;
pub const ID_BTN_LOGOFF: usize = 1062;
pub const ID_BTN_SENDMSG: usize = 1063;

use crate::win::*;
use windows_sys::Win32::Foundation::HWND;

/// Standard page layout: list filling the page, a row of buttons at the bottom.
/// `left` buttons hug the left edge, `right` buttons the right edge.
pub unsafe fn list_layout(list: HWND, left: &[(HWND, i32)], right: &[(HWND, i32)], cx: i32, cy: i32) {
    let m = s(7);
    let bh = s(23);
    let gap = s(6);
    let has_buttons = !left.is_empty() || !right.is_empty();
    let lh = if has_buttons { cy - 2 * m - gap - bh } else { cy - 2 * m };
    place(list, m, m, cx - 2 * m, lh);
    let by = cy - m - bh;
    let mut x = m;
    for (h, bw) in left {
        place(*h, x, by, s(*bw), bh);
        x += s(*bw) + gap;
    }
    let mut x = cx - m;
    for (h, bw) in right.iter().rev() {
        x -= s(*bw);
        place(*h, x, by, s(*bw), bh);
        x -= gap;
    }
}
