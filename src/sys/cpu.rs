use super::nt::NtQuerySystemInformation;
use windows_sys::Win32::System::SystemInformation::*;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Sppi {
    idle: i64,
    kernel: i64, // includes idle
    user: i64,
    dpc: i64,
    interrupt: i64,
    count: u32,
    _pad: u32,
}

pub struct Cpu {
    prev: Vec<Sppi>,
    pub n: usize,
    pub core: Vec<f32>,
    pub core_kernel: Vec<f32>,
    pub total: f32,
    pub total_kernel: f32,
    /// Sum over all cores of elapsed (kernel+user) time in the last interval, 100ns units.
    pub delta_all: i64,
}

impl Cpu {
    pub fn new() -> Self {
        let mut si: SYSTEM_INFO = unsafe { std::mem::zeroed() };
        unsafe { GetSystemInfo(&mut si) };
        let n = (si.dwNumberOfProcessors as usize).max(1);
        let prev = Self::read(n);
        Cpu { prev, n, core: vec![0.0; n], core_kernel: vec![0.0; n], total: 0.0, total_kernel: 0.0, delta_all: 1 }
    }

    fn read(n: usize) -> Vec<Sppi> {
        let mut v = vec![Sppi::default(); n];
        let mut ret = 0;
        unsafe {
            NtQuerySystemInformation(8, v.as_mut_ptr() as _, (n * std::mem::size_of::<Sppi>()) as u32, &mut ret);
        }
        v
    }

    pub fn sample(&mut self) {
        let cur = Self::read(self.n);
        let (mut all, mut busy, mut kbusy) = (0i64, 0i64, 0i64);
        for i in 0..self.n {
            let (c, p) = (cur[i], self.prev[i]);
            let dk = c.kernel - p.kernel;
            let du = c.user - p.user;
            let di = c.idle - p.idle;
            let tot = (dk + du).max(1);
            let b = (tot - di).max(0);
            let kb = (dk - di).max(0);
            self.core[i] = (b as f64 / tot as f64 * 100.0).clamp(0.0, 100.0) as f32;
            self.core_kernel[i] = (kb as f64 / tot as f64 * 100.0).clamp(0.0, 100.0) as f32;
            all += tot;
            busy += b;
            kbusy += kb;
        }
        self.delta_all = all.max(1);
        self.total = (busy as f64 / self.delta_all as f64 * 100.0).clamp(0.0, 100.0) as f32;
        self.total_kernel = (kbusy as f64 / self.delta_all as f64 * 100.0).clamp(0.0, 100.0) as f32;
        self.prev = cur;
    }
}
