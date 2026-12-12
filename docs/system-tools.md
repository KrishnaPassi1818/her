# Desktop & System Automation Tools (`fam-desktop` / `servers/desktop`)

`fam` provides desktop, application, window, input, clipboard, notification, screenshot, and process automation via `servers/desktop` (`fam-desktop`) and its in-process core crate `crates/fam-desktop`.

## Tool Surface & Permission Tiers

| Tool | Canonical Alias | Purpose | Tier |
|---|---|---|---|
| `list_apps` | `desktop.list_apps` | List installed `.desktop` applications | 0 (`ReadOnly`) |
| `find_app` | `desktop.find_app` | Fuzzy-rank installed applications without launching | 0 (`ReadOnly`) |
| `list_windows` | `desktop.list_windows` | List open windows (`id`, `pid`, `class`, `title`, `workspace`, `focused`) | 0 (`ReadOnly`) |
| `list_processes` | `desktop.list_processes` | List running processes (cmdlines redacted for secrets) | 0 (`ReadOnly`) |
| `sysinfo` | `desktop.sysinfo` | OS, kernel, memory, session type, and compositor | 0 (`ReadOnly`) |
| `wait_for` | `desktop.wait_for` | Poll for window, process, or file readiness | 0 (`ReadOnly`) |
| `clipboard_read` | `desktop.clipboard_read` | Read clipboard text (`wl-paste` / X11 fallback) | 0 (`ReadOnly`) |
| `notify` | `desktop.notify` | Send desktop notification (`notify-send`) | 0 (`ReadOnly`) |
| `focus_window` | `desktop.focus_window` | Focus a window by id or title substring | 1 (`WriteSafe`) |
| `screenshot` | `desktop.screenshot` | Capture screen/window/region PNG into workspace temp path (8 MP cap) | 1 (`WriteSafe`) |
| `clipboard_write` | `desktop.clipboard_write` | Write text to system clipboard (`wl-copy` / X11 fallback) | 1 (`WriteSafe`) |
| `app_open` / `open_app` | `desktop.open_app` | Launch an installed `.desktop` app or allowlisted binary using argv only | 2 (`WriteRisky`) |
| `open_path` | `desktop.open_path` | Open a workspace path with default or named app (`xdg-open` / `gtk-launch`) | 2 (`WriteRisky`) |
| `open_url` | `desktop.open_url` | Open URL in default browser (use browser/ANARC tools for DOM automation) | 2 (`WriteRisky`) |
| `close_window` | `desktop.close_window` | Gracefully close window (escalates to Tier 3 when `force=true`) | 2 / 3 |
| `type_text` | `desktop.type_text` | Type text into targeted/focused window (4 KB cap; `wtype`/`ydotool`/`xdotool`) | 3 (`ShellControl`) |
| `press_keys` | `desktop.press_keys` | Send key chord (max 5 keys) to targeted/focused window | 3 (`ShellControl`) |
| `mouse_click` | `desktop.mouse_click` | Click at coordinates in targeted/focused window | 3 (`ShellControl`) |
| `kill_process` | `desktop.kill_process` | Send `TERM` (Tier 3) or `KILL` (Tier 4) to non-protected PID | 3 / 4 |

## Safety Rules Enforced in `fam-desktop` / `fam-platform`

1. **Argv-only app launching**: `open_app` expands `.desktop` `Exec` field codes (`%f`, `%u`, `%F`, `%U`) and spawns via `Command` argv without invoking `sh -c`. Unknown app names return `ok: false, not_found` with suggestions and never fall back to a shell.
2. **Configurable `[system]` denylist (`config/policy.toml`)**:
   - Denylisted executables (`sudo`, `pkexec`, `sh`, `bash`, `pacman`, `yay`, `paru`, password managers) are blocked at launch.
   - `type_text` / `press_keys` refuse windows whose class matches `denylist_window_classes` (password managers, polkit agents, lock screens).
   - `type_text` / `press_keys` require an explicit `window_id` or an earlier `focus_window` target (`no_target_window` otherwise).
3. **Hard caps**: `type_text` <= 4 KB per call, `press_keys` <= 5 keys, `screenshot` <= 8 MP and confined to workspace paths.
4. **Protected PIDs**: `kill_process` refuses PID 1, `self`, parent process chain, and fam/ANARC processes (`PermissionDenied`).
5. **Tracked child registry**: Apps launched by `fam` are tracked by PID so tests and cleanup reap only `fam`-started children.

## OS & Backend Support Matrix

| Platform / Compositor | Status | Implementation |
|---|---|---|
| Linux — Hyprland (Wayland) | Primary (supported) | `hyprctl -j`, `wtype`, `ydotool` (mouse), `grim`, `wl-copy`/`wl-paste`, `notify-send` |
| Linux — X11 / `Xvfb` (CI) | Fallback (supported) | `xdotool`, `wmctrl`, `xclip`/`xsel` |
| In-memory `MockBackend` | Unit / L4 E2E (supported) | Deterministic in-process state in `fam-platform::mock` |
| macOS / Windows | Stubbed (`Unsupported`) | `cfg`-gated stubs in `fam-platform` returning `PlatformError::Unsupported` |
