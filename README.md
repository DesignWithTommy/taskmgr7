# taskmgr7

A Windows 7-style Task Manager for Windows 10/11, written in Rust on raw Win32 (`windows-sys`).

Tabs: Applications, Processes, Services, Performance, Networking and Users. It also has an optional dark mode (Options > Dark Mode) and single-instance activation.

## Build

```
cargo build --release
```

The output is `target/release/taskmgr7.exe`, a single exe with no dependencies.

## Notes

- This is a clean-room implementation that uses only documented Windows APIs plus a few public `ntdll` calls. It contains no Microsoft code or assets.
- The window icon comes from the system's own `taskmgr.exe` at runtime and is not bundled.
- This project is not affiliated with or endorsed by Microsoft. "Windows" is a trademark of Microsoft Corporation.
