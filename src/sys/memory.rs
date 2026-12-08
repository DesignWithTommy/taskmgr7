use crate::win::w;
use windows_sys::Win32::System::Performance::*;
use windows_sys::Win32::System::ProcessStatus::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

pub struct Mem {
    pub total_mb: u64,
    pub cached_mb: u64,
    pub avail_mb: u64,
    pub free_mb: u64,
    pub paged_mb: u64,
    pub nonpaged_mb: u64,
    pub commit_mb: u64,
    pub commit_limit_mb: u64,
    pub handles: u32,
    pub threads: u32,
    pub processes: u32,
    pub uptime: u64,
    pub used_mb: u64,
    pub pct: f32,
    query: isize,
    counter: isize,
}

impl Mem {
    pub fn new() -> Self {
        let mut m = Mem {
            total_mb: 0,
            cached_mb: 0,
            avail_mb: 0,
            free_mb: 0,
            paged_mb: 0,
            nonpaged_mb: 0,
            commit_mb: 0,
            commit_limit_mb: 0,
            handles: 0,
            threads: 0,
            processes: 0,
            uptime: 0,
            used_mb: 0,
            pct: 0.0,
            query: unsafe { std::mem::zeroed() },
            counter: unsafe { std::mem::zeroed() },
        };
        unsafe {
            if PdhOpenQueryW(std::ptr::null(), 0, &mut m.query) == 0 {
                PdhAddEnglishCounterW(m.query, w("\\Memory\\Free & Zero Page List Bytes").as_ptr(), 0, &mut m.counter);
                PdhCollectQueryData(m.query);
            }
        }
        m.sample();
        m
    }

    pub fn sample(&mut self) {
        unsafe {
            let mut pi: PERFORMANCE_INFORMATION = std::mem::zeroed();
            pi.cb = std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32;
            if GetPerformanceInfo(&mut pi, pi.cb) == 0 {
                return;
            }
            let page = pi.PageSize as u64;
            let mb = |p: usize| p as u64 * page / 1_048_576;
            self.total_mb = mb(pi.PhysicalTotal);
            self.avail_mb = mb(pi.PhysicalAvailable);
            self.cached_mb = mb(pi.SystemCache);
            self.paged_mb = mb(pi.KernelPaged);
            self.nonpaged_mb = mb(pi.KernelNonpaged);
            self.commit_mb = mb(pi.CommitTotal);
            self.commit_limit_mb = mb(pi.CommitLimit);
            self.handles = pi.HandleCount;
            self.threads = pi.ThreadCount;
            self.processes = pi.ProcessCount;
            self.used_mb = self.total_mb.saturating_sub(self.avail_mb);
            self.pct = if self.total_mb > 0 { self.used_mb as f32 / self.total_mb as f32 * 100.0 } else { 0.0 };
            self.uptime = GetTickCount64() / 1000;

            if PdhCollectQueryData(self.query) == 0 {
                let mut v: PDH_FMT_COUNTERVALUE = std::mem::zeroed();
                if PdhGetFormattedCounterValue(self.counter, PDH_FMT_LARGE, std::ptr::null_mut(), &mut v) == 0 {
                    self.free_mb = v.Anonymous.largeValue as u64 / 1_048_576;
                }
            }
        }
    }
}
