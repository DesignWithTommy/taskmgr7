//! Settings persisted as one binary blob under HKCU\Software\taskmgr7.
use crate::win::w;
use windows_sys::Win32::System::Registry::*;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Settings {
    pub magic: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32, // at 96 DPI
    pub h: i32,
    pub tab: i32,
    pub speed: i32, // 0 high, 1 normal, 2 low, 3 paused
    pub on_top: u8,
    pub min_on_use: u8,
    pub hide_min: u8,
    pub full_name: u8,
    pub cpu_per: u8,
    pub kernel: u8,
    pub net_sent: u8,
    pub net_recv: u8,
    pub net_total: u8,
    pub net_scale: u8,
    pub apps_view: u8, // 0 large, 1 small, 2 details
    pub all_users: u8,
    pub dark: u8,
    pub tree: u8,
    pub lower: u8, // 0 hidden, 1 handles, 2 DLLs
    pub flags: u8, // F_HIGHLIGHT | F_IOGRAPHS
    pub proc_cols: u64,
}

const MAGIC: u32 = 0x374D_5403;
const OLD_MAGIC: u32 = 0x374D_5402;
pub const F_HIGHLIGHT: u8 = 1;
pub const F_IOGRAPHS: u8 = 2;
const KEY: &str = "Software\\taskmgr7";

impl Default for Settings {
    fn default() -> Self {
        Settings {
            magic: MAGIC,
            x: i32::MIN,
            y: i32::MIN,
            w: 0,
            h: 0,
            tab: 0,
            speed: 1,
            on_top: 0,
            min_on_use: 1,
            hide_min: 0,
            full_name: 0,
            cpu_per: 1,
            kernel: 0,
            net_sent: 0,
            net_recv: 0,
            net_total: 1,
            net_scale: 1,
            apps_view: 2,
            all_users: 0,
            dark: 0,
            tree: 0,
            lower: 0,
            flags: F_HIGHLIGHT,
            proc_cols: crate::ui::procs::DEFAULT_COLS,
        }
    }
}

pub fn load() -> Settings {
    let mut s = Settings::default();
    let mut cb = std::mem::size_of::<Settings>() as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w(KEY).as_ptr(),
            w("Settings").as_ptr(),
            RRF_RT_REG_BINARY,
            std::ptr::null_mut(),
            &mut s as *mut _ as _,
            &mut cb,
        )
    };
    if ok != 0 || cb != std::mem::size_of::<Settings>() as u32 || (s.magic != MAGIC && s.magic != OLD_MAGIC) {
        return Settings::default();
    }
    if s.magic == OLD_MAGIC {
        // Older blob: the three new bytes were padding.
        s.magic = MAGIC;
        s.tree = 0;
        s.lower = 0;
        s.flags = F_HIGHLIGHT;
    }
    s
}

pub fn save(s: &Settings) {
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            w(KEY).as_ptr(),
            w("Settings").as_ptr(),
            REG_BINARY,
            s as *const _ as _,
            std::mem::size_of::<Settings>() as u32,
        );
    }
}
