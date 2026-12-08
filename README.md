# taskmgr7

A Windows 7-style Task Manager for Windows 10/11, written in Rust on raw Win32 (`windows-sys`).

Tabs: Applications, Processes, Services, Performance, Networking and Users. It also has an optional dark mode (Options > Dark Mode) and single-instance activation.

<p>
  <img src="docs/applications-light.png" width="32%" alt="Applications tab, light mode">
  <img src="docs/applications-dark.png" width="32%" alt="Applications tab, dark mode">
  <img src="docs/processes-dark.png" width="32%" alt="Processes tab with highlighting, dark mode">
</p>

## Process Explorer-style extras

- **Process tree**: View > Show Process Tree.
- **Highlighting**: Options > Highlight Processes. Colors mark new, exiting, suspended, .NET, service and own processes.
- **Lower pane**: View > Show Lower Pane, then View > Lower Pane View to pick Handles or DLLs for the selected process.
- **Find Handle or DLL**: File > Find Handle or DLL...
- **Properties**: double-click a process (or right-click > Properties...). Tabs: Image, Threads, TCP/IP, Environment and Security.
- **Suspend / Resume**: on the process context menu.
- **Verified Signer column**: View > Select Columns. Authenticode is checked offline, with no revocation lookups.
- **I/O graphs**: on the Performance tab, View > Show I/O and GPU Graphs adds Disk, Network and GPU graphs.

Run elevated to see every process's handles, modules and details.

## MCP server (for AI agents)

`taskmgr7.exe --mcp` runs a stdio MCP server, so AI agents can audit running processes. It is **read-only**: it cannot kill, suspend or change anything.

Tools: `system_info`, `list_processes`, `get_process`, `list_threads`, `list_modules`, `list_handles`, `list_connections`, `list_services`, `find_handle_or_dll` and `verify_signature`.

Example client config:

```json
{
  "mcpServers": {
    "taskmgr7": { "command": "C:\\path\\to\\taskmgr7.exe", "args": ["--mcp"] }
  }
}
```

Environment variables are returned only when `get_process` is called with `include_environment: true`, because they often hold secrets.

## Build

```
cargo build --release
```

The output is `target/release/taskmgr7.exe`, a single exe with no dependencies.

## Notes

- This is a clean-room implementation that uses only documented Windows APIs plus a few public `ntdll` calls. It contains no Microsoft code or assets.
- The window icon comes from the system's own `taskmgr.exe` at runtime and is not bundled.
- This project is not affiliated with or endorsed by Microsoft. "Windows" is a trademark of Microsoft Corporation.
