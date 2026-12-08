//! Disk, network and GPU rates from performance counters (PDH).
use crate::win::w;
use std::collections::HashMap;
use std::ptr::null_mut;
use windows_sys::Win32::System::Performance::*;

pub struct Io {
    pub disk_read: f64,
    pub disk_write: f64,
    pub net_recv: f64,
    pub net_sent: f64,
    /// Busiest GPU engine type, in percent.
    pub gpu: f32,
    query: isize,
    c: [isize; 5],
}

const PATHS: [&str; 5] = [
    "\\PhysicalDisk(_Total)\\Disk Read Bytes/sec",
    "\\PhysicalDisk(_Total)\\Disk Write Bytes/sec",
    "\\Network Interface(*)\\Bytes Received/sec",
    "\\Network Interface(*)\\Bytes Sent/sec",
    "\\GPU Engine(*)\\Utilization Percentage",
];

impl Io {
    pub fn new() -> Self {
        let mut io = Io { disk_read: 0.0, disk_write: 0.0, net_recv: 0.0, net_sent: 0.0, gpu: 0.0, query: 0, c: [0; 5] };
        unsafe {
            if PdhOpenQueryW(std::ptr::null(), 0, &mut io.query) == 0 {
                for (i, p) in PATHS.iter().enumerate() {
                    PdhAddEnglishCounterW(io.query, w(p).as_ptr(), 0, &mut io.c[i]);
                }
                PdhCollectQueryData(io.query);
            }
        }
        io
    }

    /// (instance name, value) for every instance of a counter.
    unsafe fn array(&self, c: isize) -> Vec<(String, f64)> {
        let mut size = 0u32;
        let mut count = 0u32;
        if c == 0 {
            return Vec::new();
        }
        PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE | 0x8000, &mut size, &mut count, null_mut());
        if size == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u64; size as usize / 8 + 1];
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE | 0x8000, &mut size, &mut count, items) != 0 {
            return Vec::new();
        }
        (0..count as usize)
            .map(|i| {
                let it = &*items.add(i);
                (crate::win::from_ptr(it.szName), it.FmtValue.Anonymous.doubleValue)
            })
            .collect()
    }

    pub fn sample(&mut self) {
        unsafe {
            if self.query == 0 || PdhCollectQueryData(self.query) != 0 {
                return;
            }
            let one = |c: isize| {
                let mut v: PDH_FMT_COUNTERVALUE = std::mem::zeroed();
                if c != 0 && PdhGetFormattedCounterValue(c, PDH_FMT_DOUBLE, null_mut(), &mut v) == 0 {
                    v.Anonymous.doubleValue
                } else {
                    0.0
                }
            };
            self.disk_read = one(self.c[0]);
            self.disk_write = one(self.c[1]);
            self.net_recv = self.array(self.c[2]).iter().map(|x| x.1).sum();
            self.net_sent = self.array(self.c[3]).iter().map(|x| x.1).sum();
            // Sum engines of the same type ("..._engtype_3D"), report the busiest type.
            let mut per: HashMap<String, f64> = HashMap::new();
            for (name, v) in self.array(self.c[4]) {
                let t = name.rsplit("engtype_").next().unwrap_or("").to_string();
                *per.entry(t).or_default() += v;
            }
            self.gpu = per.values().cloned().fold(0.0, f64::max).min(100.0) as f32;
        }
    }
}

/// "1.2 MB/s" style rate text.
pub fn rate(b: f64) -> String {
    if b >= 1_048_576.0 {
        format!("{:.1} MB/s", b / 1_048_576.0)
    } else if b >= 1024.0 {
        format!("{:.0} KB/s", b / 1024.0)
    } else {
        format!("{:.0} B/s", b)
    }
}
