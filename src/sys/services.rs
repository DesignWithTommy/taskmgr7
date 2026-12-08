use crate::win::{from_ptr, w};
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Services::*;

#[derive(Clone)]
pub struct Svc {
    pub name: String,
    pub display: String,
    pub pid: u32,
    pub state: u32,
    pub group: String,
}

impl Svc {
    pub fn status(&self) -> &'static str {
        match self.state {
            SERVICE_RUNNING => "Running",
            SERVICE_STOPPED => "Stopped",
            SERVICE_START_PENDING => "Start Pending",
            SERVICE_STOP_PENDING => "Stop Pending",
            SERVICE_PAUSED => "Paused",
            SERVICE_PAUSE_PENDING => "Pause Pending",
            SERVICE_CONTINUE_PENDING => "Continue Pending",
            _ => "",
        }
    }
}

pub struct Services {
    pub list: Vec<Svc>,
    groups: HashMap<String, String>,
}

impl Services {
    pub fn new() -> Self {
        Services { list: Vec::new(), groups: HashMap::new() }
    }

    pub fn sample(&mut self) {
        unsafe {
            let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE);
            if scm.is_null() {
                return;
            }
            let mut needed = 0u32;
            let mut count = 0u32;
            let mut resume = 0u32;
            let mut buf: Vec<u64> = Vec::new();
            loop {
                let size = (buf.len() * 8) as u32;
                let ok = EnumServicesStatusExW(
                    scm,
                    SC_ENUM_PROCESS_INFO,
                    SERVICE_WIN32,
                    SERVICE_STATE_ALL,
                    if buf.is_empty() { null_mut() } else { buf.as_mut_ptr() as _ },
                    size,
                    &mut needed,
                    &mut count,
                    &mut resume,
                    null(),
                );
                if ok != 0 {
                    break;
                }
                if GetLastError() != ERROR_MORE_DATA {
                    CloseServiceHandle(scm);
                    return;
                }
                resume = 0;
                buf = vec![0u64; (size + needed) as usize / 8 + 64];
            }
            let items = std::slice::from_raw_parts(buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize);
            let mut list = Vec::with_capacity(items.len());
            for it in items {
                let name = from_ptr(it.lpServiceName);
                let group = match self.groups.get(&name) {
                    Some(g) => g.clone(),
                    None => {
                        let g = svchost_group(scm, &name);
                        self.groups.insert(name.clone(), g.clone());
                        g
                    }
                };
                list.push(Svc {
                    display: from_ptr(it.lpDisplayName),
                    pid: it.ServiceStatusProcess.dwProcessId,
                    state: it.ServiceStatusProcess.dwCurrentState,
                    group,
                    name,
                });
            }
            CloseServiceHandle(scm);
            self.list = list;
        }
    }
}

/// The svchost group ("-k Name") from the service's binary path; empty otherwise.
unsafe fn svchost_group(scm: SC_HANDLE, name: &str) -> String {
    let svc = OpenServiceW(scm, w(name).as_ptr(), SERVICE_QUERY_CONFIG);
    if svc.is_null() {
        return String::new();
    }
    let mut buf = vec![0u64; 1024];
    let mut needed = 0;
    let ok = QueryServiceConfigW(svc, buf.as_mut_ptr() as _, 8192, &mut needed);
    CloseServiceHandle(svc);
    if ok == 0 {
        return String::new();
    }
    let cfg = &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW);
    let path = from_ptr(cfg.lpBinaryPathName);
    let lower = path.to_lowercase();
    if let Some(i) = lower.find(" -k ") {
        return path[i + 4..].split_whitespace().next().unwrap_or("").to_string();
    }
    String::new()
}

pub unsafe fn control(name: &str, start: bool) -> Result<(), u32> {
    let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
    if scm.is_null() {
        return Err(GetLastError());
    }
    let svc = OpenServiceW(scm, w(name).as_ptr(), if start { SERVICE_START } else { SERVICE_STOP });
    if svc.is_null() {
        let e = GetLastError();
        CloseServiceHandle(scm);
        return Err(e);
    }
    let ok = if start {
        StartServiceW(svc, 0, null())
    } else {
        let mut st: SERVICE_STATUS = std::mem::zeroed();
        ControlService(svc, SERVICE_CONTROL_STOP, &mut st)
    };
    let e = GetLastError();
    CloseServiceHandle(svc);
    CloseServiceHandle(scm);
    if ok == 0 {
        Err(e)
    } else {
        Ok(())
    }
}
