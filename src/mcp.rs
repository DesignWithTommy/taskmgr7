//! MCP server: `taskmgr7.exe --mcp` speaks JSON-RPC over stdio (one message
//! per line) so AI agents can audit running processes. Read-only by design:
//! no tool ends, suspends or changes anything.
use crate::sys::handles::{self, Resolver};
use crate::sys::process::{version_value, Procs};
use crate::sys::{self, cpu::Cpu, memory::Mem, modules, procinfo, services::Services, verify};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::time::Duration;

struct Server {
    cpu: Cpu,
    procs: Procs,
    mem: Mem,
    resolver: Resolver,
}

impl Server {
    /// Two samples half a second apart so CPU percentages are meaningful.
    fn sample(&mut self, watch: Option<u32>) {
        self.procs.watch = watch.into_iter().collect();
        self.cpu.sample();
        self.procs.sample(self.cpu.delta_all);
        std::thread::sleep(Duration::from_millis(500));
        self.cpu.sample();
        self.procs.sample(self.cpu.delta_all);
        self.mem.sample();
    }
}

fn tools() -> Value {
    let pid = json!({"type": "object", "properties": {"pid": {"type": "integer", "description": "Process id"}}, "required": ["pid"]});
    json!([
        {"name": "system_info", "description": "CPU, memory, commit, handle/thread/process counts and uptime.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "list_processes", "description": "Running processes with CPU %, RAM (private working set), user, parent, path and flags (suspended, .NET, service host).",
         "inputSchema": {"type": "object", "properties": {
            "filter": {"type": "string", "description": "Case-insensitive substring of name, path, user or command line"},
            "sort": {"type": "string", "enum": ["cpu", "ram", "name", "pid"], "description": "Sort order (default cpu)"},
            "limit": {"type": "integer", "description": "Max rows (default 100)"}}}},
        {"name": "get_process", "description": "Full detail for one process: image, version info, signature, command line, current directory, parent, token (user, integrity, groups, privileges). Environment variables only on request because they can hold secrets.",
         "inputSchema": {"type": "object", "properties": {"pid": {"type": "integer"}, "include_environment": {"type": "boolean"}}, "required": ["pid"]}},
        {"name": "list_threads", "description": "Threads of a process with start address (module+offset), priority, state and context switches.", "inputSchema": pid},
        {"name": "list_modules", "description": "DLLs loaded in a process. verify=true also checks each file's Authenticode signature (slower).",
         "inputSchema": {"type": "object", "properties": {"pid": {"type": "integer"}, "verify": {"type": "boolean"}}, "required": ["pid"]}},
        {"name": "list_handles", "description": "Named open handles of a process (files, registry keys, mutants, sections, processes, threads...).",
         "inputSchema": {"type": "object", "properties": {"pid": {"type": "integer"}, "type": {"type": "string", "description": "Only this handle type, e.g. File, Key, Process"}}, "required": ["pid"]}},
        {"name": "list_connections", "description": "TCP/UDP endpoints (IPv4 and IPv6) with owning process. Omit pid for all processes.",
         "inputSchema": {"type": "object", "properties": {"pid": {"type": "integer"}}}},
        {"name": "list_services", "description": "Windows services with state and hosting PID.", "inputSchema": {"type": "object", "properties": {"running_only": {"type": "boolean"}}}},
        {"name": "find_handle_or_dll", "description": "Search every process for an open handle or loaded DLL whose name contains the text.",
         "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]}},
        {"name": "verify_signature", "description": "Authenticode check of a file (embedded signature, then system catalogs). Offline: no revocation lookup.",
         "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}}
    ])
}

fn r2(v: f32) -> f64 {
    (v as f64 * 100.0).round() / 100.0
}

fn arg_u32(a: &Value, k: &str) -> Option<u32> {
    a.get(k).and_then(|v| v.as_u64()).map(|v| v as u32)
}

unsafe fn call(s: &mut Server, name: &str, a: &Value) -> Result<Value, String> {
    match name {
        "system_info" => {
            s.sample(None);
            let m = &s.mem;
            Ok(json!({
                "cpu_percent": r2(s.cpu.total),
                "logical_cpus": s.cpu.n,
                "memory": {"total_mb": m.total_mb, "used_mb": m.used_mb, "available_mb": m.avail_mb, "cached_mb": m.cached_mb, "percent": r2(m.pct)},
                "commit_mb": m.commit_mb, "commit_limit_mb": m.commit_limit_mb,
                "kernel_paged_mb": m.paged_mb, "kernel_nonpaged_mb": m.nonpaged_mb,
                "handles": m.handles, "threads": m.threads, "processes": s.procs.list.len(),
                "uptime_seconds": m.uptime
            }))
        }
        "list_processes" => {
            s.sample(None);
            let mut svcs = Services::new();
            svcs.sample();
            let hosts: std::collections::HashSet<u32> = svcs.list.iter().map(|x| x.pid).filter(|&p| p != 0).collect();
            let f = a.get("filter").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
            let mut v: Vec<_> = s
                .procs
                .list
                .iter()
                .filter(|p| p.pid != 0)
                .filter(|p| f.is_empty() || [&p.name, &p.path, &p.full_user, &p.cmdline].iter().any(|x| x.to_lowercase().contains(&f)))
                .collect();
            match a.get("sort").and_then(|v| v.as_str()).unwrap_or("cpu") {
                "ram" => v.sort_by(|x, y| y.private_ws.cmp(&x.private_ws)),
                "name" => v.sort_by_key(|p| p.name.to_lowercase()),
                "pid" => v.sort_by_key(|p| p.pid),
                _ => v.sort_by(|x, y| y.cpu.partial_cmp(&x.cpu).unwrap_or(std::cmp::Ordering::Equal)),
            }
            let limit = a.get("limit").and_then(|v| v.as_u64()).unwrap_or(100) as usize;
            let total = v.len();
            let rows: Vec<Value> = v
                .iter()
                .take(limit)
                .map(|p| {
                    json!({
                        "pid": p.pid, "ppid": p.ppid, "name": p.name, "user": p.full_user,
                        "cpu_percent": r2(p.cpu), "ram_kb": p.private_ws / 1024,
                        "threads": p.threads, "handles": p.handles, "session": p.session,
                        "path": p.path, "description": p.desc,
                        "suspended": p.suspended, "dotnet": p.dotnet, "service_host": hosts.contains(&p.pid), "wow64": p.wow64
                    })
                })
                .collect();
            Ok(json!({"total_matching": total, "processes": rows}))
        }
        "get_process" => {
            let pid = arg_u32(a, "pid").ok_or("pid is required")?;
            s.sample(None);
            let p = s.procs.list.iter().find(|p| p.pid == pid).ok_or("no such process")?.clone();
            let parent = s.procs.list.iter().find(|q| q.pid == p.ppid && q.create <= p.create).map(|q| q.name.clone());
            let v = |k: &str| if p.path.is_empty() { String::new() } else { version_value(&p.path, k) };
            let (env, cwd) = procinfo::environment(pid);
            let sec: serde_json::Map<String, Value> = procinfo::security(pid).into_iter().map(|(k, v)| (k, Value::String(v))).collect();
            let mut out = json!({
                "pid": p.pid, "name": p.name, "path": p.path, "command_line": p.cmdline, "current_directory": cwd,
                "description": v("FileDescription"), "company": v("CompanyName"), "version": v("FileVersion"),
                "signature": if p.path.is_empty() { String::new() } else { verify::verify_now(&p.path) },
                "parent": {"pid": p.ppid, "name": parent},
                "user": p.full_user, "session": p.session, "architecture": if p.wow64 { "32-bit" } else { "64-bit" },
                "cpu_percent": r2(p.cpu), "ram_kb": p.private_ws / 1024, "working_set_kb": p.ws / 1024, "commit_kb": p.commit / 1024,
                "threads": p.threads, "handles": p.handles, "gdi_objects": p.gdi_objs, "user_objects": p.user_objs,
                "io": {"reads": p.io[0], "writes": p.io[1], "other": p.io[2], "read_bytes": p.io[3], "write_bytes": p.io[4], "other_bytes": p.io[5]},
                "suspended": p.suspended, "dotnet": p.dotnet,
                "token": sec
            });
            if a.get("include_environment").and_then(|v| v.as_bool()).unwrap_or(false) {
                out["environment"] = env.into_iter().map(|(k, v)| (k, Value::String(v))).collect::<serde_json::Map<_, _>>().into();
            }
            Ok(out)
        }
        "list_threads" => {
            let pid = arg_u32(a, "pid").ok_or("pid is required")?;
            s.sample(Some(pid));
            let mods = modules::list(pid);
            let ts = s.procs.threads.get(&pid).cloned().ok_or("no such process")?;
            let rows: Vec<Value> = ts
                .iter()
                .map(|t| {
                    json!({"tid": t.tid, "start": modules::symbol(&mods, procinfo::thread_start(t.tid)), "priority": t.prio, "base_priority": t.base_prio,
                           "context_switches": t.switches, "state": t.state, "wait_reason": t.wait_reason, "cpu_time_ms": t.time / 10_000})
                })
                .collect();
            Ok(json!({"pid": pid, "threads": rows}))
        }
        "list_modules" => {
            let pid = arg_u32(a, "pid").ok_or("pid is required")?;
            let check = a.get("verify").and_then(|v| v.as_bool()).unwrap_or(false);
            let ms = modules::list(pid);
            if ms.is_empty() {
                return Err("no modules (process gone, protected, or access denied)".into());
            }
            let rows: Vec<Value> = ms
                .iter()
                .map(|m| {
                    let mut r = json!({"name": m.name, "path": m.path, "base": format!("0x{:X}", m.base), "size": m.size,
                                       "description": s.procs.desc_of(&m.path)});
                    if check {
                        r["signature"] = verify::verify_now(&m.path).into();
                    }
                    r
                })
                .collect();
            Ok(json!({"pid": pid, "modules": rows}))
        }
        "list_handles" => {
            let pid = arg_u32(a, "pid").ok_or("pid is required")?;
            let want = a.get("type").and_then(|v| v.as_str()).map(|t| t.to_lowercase());
            let snap = handles::process_handles(pid);
            let rows: Vec<Value> = s
                .resolver
                .handles(pid, &snap)
                .into_iter()
                .filter(|h| want.as_deref().map_or(true, |t| h.type_name.to_lowercase() == t))
                .filter(|h| !h.named.name.is_empty() || h.named.ref_pid != 0)
                .map(|h| {
                    let mut r = json!({"handle": format!("0x{:X}", h.value), "type": h.type_name, "access": format!("0x{:08X}", h.access)});
                    if h.named.ref_pid != 0 {
                        r["target_pid"] = h.named.ref_pid.into();
                        if h.named.ref_tid != 0 {
                            r["target_tid"] = h.named.ref_tid.into();
                        }
                    } else {
                        r["name"] = h.named.name.into();
                    }
                    r
                })
                .collect();
            Ok(json!({"pid": pid, "handles": rows}))
        }
        "list_connections" => {
            s.sample(None);
            let names: std::collections::HashMap<u32, String> = s.procs.list.iter().map(|p| (p.pid, p.name.clone())).collect();
            let rows: Vec<Value> = procinfo::connections(arg_u32(a, "pid"))
                .into_iter()
                .map(|c| json!({"pid": c.pid, "process": names.get(&c.pid), "protocol": c.proto, "local": c.local, "remote": c.remote, "state": c.state}))
                .collect();
            Ok(json!({"connections": rows}))
        }
        "list_services" => {
            let only = a.get("running_only").and_then(|v| v.as_bool()).unwrap_or(false);
            let mut svcs = Services::new();
            svcs.sample();
            let rows: Vec<Value> = svcs
                .list
                .iter()
                .filter(|x| !only || x.pid != 0)
                .map(|x| json!({"name": x.name, "display_name": x.display, "status": x.status(), "pid": x.pid, "group": x.group}))
                .collect();
            Ok(json!({"services": rows}))
        }
        "find_handle_or_dll" => {
            let q = a.get("query").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
            if q.is_empty() {
                return Err("query is required".into());
            }
            s.sample(None);
            let mut rows = Vec::new();
            for p in s.procs.list.clone() {
                if p.pid <= 4 {
                    continue;
                }
                for m in modules::list(p.pid) {
                    if m.path.to_lowercase().contains(&q) {
                        rows.push(json!({"pid": p.pid, "process": p.name, "type": "DLL", "name": m.path}));
                    }
                }
                for h in s.resolver.handles(p.pid, &handles::process_handles(p.pid)) {
                    if h.named.name.to_lowercase().contains(&q) {
                        rows.push(json!({"pid": p.pid, "process": p.name, "type": h.type_name, "name": h.named.name}));
                    }
                }
                if rows.len() >= 500 {
                    break;
                }
            }
            Ok(json!({"matches": rows}))
        }
        "verify_signature" => {
            let path = a.get("path").and_then(|v| v.as_str()).ok_or("path is required")?;
            Ok(json!({"path": path, "signature": verify::verify_now(path)}))
        }
        _ => Err(format!("unknown tool {}", name)),
    }
}

/// Runs until stdin closes.
pub fn run() {
    unsafe {
        if windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 {
            sys::enable_debug_privilege();
        }
    }
    let mut s = Server { cpu: Cpu::new(), procs: Procs::new(), mem: Mem::new(), resolver: Resolver::new() };
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            let _ = writeln!(out, "{}", json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}}));
            let _ = out.flush();
            continue;
        };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let result: Result<Value, (i64, String)> = match method {
            "initialize" => {
                let ver = params.get("protocolVersion").and_then(|v| v.as_str()).unwrap_or("2025-06-18").to_string();
                Ok(json!({
                    "protocolVersion": ver,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "taskmgr7", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": "Read-only process auditing for this Windows machine. Run elevated to see every process."
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tools()})),
            "tools/call" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                Ok(match unsafe { call(&mut s, name, &args) } {
                    Ok(v) => json!({"content": [{"type": "text", "text": v.to_string()}]}),
                    Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
                })
            }
            m if m.starts_with("notifications/") => continue,
            _ => Err((-32601, format!("method not found: {}", method))),
        };
        let Some(id) = id else { continue };
        let reply = match result {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((code, m)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": m}}),
        };
        let _ = writeln!(out, "{}", reply);
        let _ = out.flush();
    }
}
