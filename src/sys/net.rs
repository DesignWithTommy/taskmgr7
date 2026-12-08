use crate::ui::graph::{push, Hist};
use crate::win::from_buf;
use std::time::Instant;
use windows_sys::Win32::NetworkManagement::IpHelper::*;

pub struct Adapter {
    pub index: u32,
    pub name: String,
    pub speed: u64,
    pub up: bool,
    pub util: f32,
    pub total: Hist,
    pub sent: Hist,
    pub recv: Hist,
    prev_in: u64,
    prev_out: u64,
}

pub struct Net {
    pub list: Vec<Adapter>,
    last: Instant,
}

impl Net {
    pub fn new() -> Self {
        let mut n = Net { list: Vec::new(), last: Instant::now() };
        n.sample();
        n
    }

    pub fn sample(&mut self) {
        let dt = self.last.elapsed().as_secs_f64().max(0.001);
        self.last = Instant::now();
        unsafe {
            let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if GetIfTable2(&mut t) != 0 || t.is_null() {
                return;
            }
            let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
            let mut next: Vec<Adapter> = Vec::new();
            for r in rows {
                let f = r.InterfaceAndOperStatusFlags._bitfield;
                // hardware, not a filter driver, connector present
                if f & 1 == 0 || f & 2 != 0 || f & 4 == 0 {
                    continue;
                }
                let idx = r.InterfaceIndex;
                let mut a = match self.list.iter().position(|a| a.index == idx) {
                    Some(i) => self.list.swap_remove(i),
                    None => Adapter {
                        index: idx,
                        name: String::new(),
                        speed: 0,
                        up: false,
                        util: 0.0,
                        total: Hist::new(),
                        sent: Hist::new(),
                        recv: Hist::new(),
                        prev_in: r.InOctets,
                        prev_out: r.OutOctets,
                    },
                };
                a.name = from_buf(&r.Alias);
                a.speed = r.ReceiveLinkSpeed.max(r.TransmitLinkSpeed);
                a.up = r.OperStatus == 1;
                let din = r.InOctets.saturating_sub(a.prev_in) as f64;
                let dout = r.OutOctets.saturating_sub(a.prev_out) as f64;
                a.prev_in = r.InOctets;
                a.prev_out = r.OutOctets;
                let cap = if a.speed > 0 && a.speed != u64::MAX { a.speed as f64 * dt } else { f64::MAX };
                let pct = |b: f64| ((b * 8.0 / cap) * 100.0).clamp(0.0, 100.0) as f32;
                a.util = pct(din + dout);
                push(&mut a.total, a.util);
                push(&mut a.sent, pct(dout));
                push(&mut a.recv, pct(din));
                next.push(a);
            }
            FreeMibTable(t as _);
            self.list = next;
        }
    }
}

pub fn speed_text(bps: u64) -> String {
    if bps == 0 || bps == u64::MAX {
        return String::new();
    }
    let (v, unit) = if bps >= 1_000_000_000 {
        (bps as f64 / 1e9, "Gbps")
    } else if bps >= 1_000_000 {
        (bps as f64 / 1e6, "Mbps")
    } else {
        (bps as f64 / 1e3, "Kbps")
    };
    if (v - v.round()).abs() < 0.05 {
        format!("{} {}", v.round(), unit)
    } else {
        format!("{:.1} {}", v, unit)
    }
}

pub fn util_text(v: f32) -> String {
    if v <= 0.0 {
        "0 %".into()
    } else if v < 1.0 {
        format!("{:.2} %", v)
    } else {
        format!("{:.0} %", v)
    }
}
