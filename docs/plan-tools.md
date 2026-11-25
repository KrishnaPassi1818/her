# plan-tools.md — OS Control, Apps, Admin Commands, Deep Browser/DOM Tools for fam

> Goal: give fam (a ≤8B-model-first agent harness) a full "computer-use" toolbox —
> launch system and user applications, control windows and the OS, run
> administrative commands safely, and browse the web in depth with full DOM access and
> precise element selection — **without breaking the MCP boundary, the 5-tier
> permission gate, or small-context limits.**

## 0. Assumptions (confirmed)

| # | Assumption | Decision | Notes |
|---|-----------|----------|-------|
| A1 | **Linux + Windows** via a `PlatformBackend` trait | Confirmed: support both Linux (Arch/Omarchy, Hyprland/Wayland, X11) and Windows via `#[cfg]` backends behind `PlatformBackend` | macOS later if needed |
| A2 | Browser engine | **Keep ANARC (`@fam/browser`) only** | Skip Playwright/CDP browser phases (Phases 2–3 in original draft) |
| A3 | **Admin commands are never auto-approved**, not even with `-y` | Confirmed | Root access is irreversible |
| A4 | Verify real class/file names in `packages/core` and `packages/mcp-host` before Phase 0 | Verified | `McpHost` (`packages/mcp-host/src/host.ts`), `McpRegistryBridge` (`packages/mcp-host/src/registry.ts`), `PermissionGate` (`packages/core/src/tools/permission.ts`), `ToolRetriever` (`packages/core/src/tools/retriever.ts`), `ContextManager` (`packages/core/src/context/manager.ts`), `PrivacyGate` (`packages/core/src/privacy/index.ts`), `Tracer` (`packages/core/src/trace/index.ts`), `PrivilegeBroker` (`packages/core/src/tools/privilege-broker.ts`) |

---

## 1. Design principles

1. **New capability = new MCP server.** Never put these in the orchestration core.
2. **Few, high-level tools beat many low-level tools** for small models. Raw click-at-pixel is the last resort.
3. **References, not selectors.** The model picks elements by short stable refs (`e12`) from a compact snapshot; it never writes CSS/XPath unless it has to.
4. **Progressive disclosure.** Tool groups load lazily through the existing `ToolRetriever` so only 3–6 relevant tools sit in the 4k–8k context.
5. **Untrusted by default.** Anything from a web page, window title, clipboard or file is data, never instructions (see §6).
6. **Privilege separation.** The agent never runs as root. Root actions go through a separate, tiny, audited helper.
7. **Everything is traceable and killable.** Every action is logged to the JSONL tracer and can be stopped instantly.

---

## 2. Server layout

```
servers/
├── desktop/     (Rust)  apps, windows, input, clipboard, screenshots, processes, system settings
├── admin/       (Rust)  privileged helper: audited, allowlisted root actions via polkit / UAC
└── vision/      (TS)    optional: OCR + screenshot-to-text fallback (Tesseract / small VLM)
crates/
└── fam-platform/        PlatformBackend trait + linux (Hyprland/X11) and windows impls
packages/
└── browser/     (TS)    Existing ANARC browser controller (kept per A2)
```

`fam-platform` is a shared Rust crate so `desktop` and `admin` use one abstraction.

---

## 3. Tool catalog

Tier = existing permission tier (0 read-only … 4 critical). `U` = also requires a taint check (§6).

### 3.1 `desktop` — apps and OS control

| Tool | What it does | Tier |
|------|--------------|------|
| `apps_list` / `apps_search(query)` | Discover **system apps** and **user apps**. Returns id, name, exec, categories. Semantic-searchable via the existing embedder | 0 |
| `app_open(app, args?, files?)` | Launch by registry id (`gtk-launch`/`xdg-open`/`Start-Process`); argv array only, never shell strings | 2 |
| `app_open_with(app, path)` / `open_url(url, browser?)` | Open file/URL in a chosen app | 1–2 |
| `app_focus` / `app_close(app, force?)` | Focus or gracefully close; `force` = kill | 2 / 3 |
| `windows_list` / `window_info(id)` | Titles, class, workspace, geometry (`hyprctl` / `wmctrl` / Win32) | 0 |
| `window_focus/move/resize/workspace` | Window management | 1 |
| `processes_list` / `process_info` | Read-only process view | 0 |
| `process_kill(pid, signal)` | Only user-owned processes; protected-process denylist | 3 |
| `clipboard_read` / `clipboard_write` | `wl-paste`/`wl-copy` or Win32 clipboard; read treated as sensitive | 1 / 1 |
| `screenshot(target, region?)` | `grim`/Win32 capture; stored as blob, returns blob id + OCR text on request | 1 |
| `ui_tree(window)` | Accessibility tree via AT-SPI (Linux) / UIA (Windows) → compact refs | 1 |
| `ui_act(ref, action)` | Click/focus/set-text on an accessibility element by ref | 3 |
| `input_type/key/click/scroll` | Raw synthetic input (`wtype`/`ydotool`/`xdotool` / `SendInput`). **Last resort** | 3 |
| `system_info` | CPU/GPU/RAM/disk/battery/network, read-only | 0 |
| `system_set(volume/brightness/wifi/bluetooth/dnd)` | User-level settings | 2 |
| `notify(title, body)` | Desktop notification | 1 |
| `service_user(name, action)` | `systemctl --user` / user services status/start/stop/restart | 2 |
| `file_manager_reveal(path)` | Show file in file manager | 1 |

### 3.2 `admin` — administrative commands

| Tool | What it does | Tier |
|------|--------------|------|
| `admin_explain(command)` | Dry-run analysis: parse, classify risk, show what would change. No execution | 0 |
| `admin_run(command_spec)` | Execute a **structured** privileged command | 4 |
| `pkg_install/remove/update(pkg)` | pacman/apt/dnf/winget wrappers with dry-run preview of the transaction | 4 |
| `service_system(name, action)` | System units: status is Tier 0; start/stop/enable/disable Tier 4 | 0 / 4 |
| `net_admin(action)` | Firewall/interface/DNS changes | 4 |
| `user_admin` / `mount` / `disk` | Account, mount, disk operations (disk-destructive ops hard-blocked in v1) | 4 / blocked |
| `admin_audit_tail(n)` | Read the audit log | 0 |

---

## 4. Small-model strategy

- **Tool groups:** `desktop.apps`, `desktop.windows`, `desktop.input`, `admin.*`, `browser.*`. `ToolRetriever` loads only relevant groups.
- **Snapshot budget:** hard cap per snapshot, pruned by visibility, interactivity and relevance.
- **Action results are diffs:** return what changed rather than a fresh full snapshot.

---

## 5. Integration with existing fam parts

| Component | Change |
|-----------|--------|
| `mcp-host` (`McpHost`, `McpRegistryBridge`) | Register servers, tool-group tags (`toolGroup`), taint metadata, timeouts, restart policy |
| `PermissionGate` | Add taint rules, `admin` never auto-approved (even with `-y`), session `pause_all` + panic lock |
| `ToolRetriever` | Group-aware retrieval; embed app names for `apps_search` |
| `ContextManager` | Snapshots and DOM dumps go to blobs with a short stub |
| `PrivacyGate` | Screenshots/clipboard/DOM text scanned for secrets; `local_only` taint blocks cloud models |
| `Tracer` | Log tool, args (redacted), target window/URL, result hash, screenshot blob id |
| `fam-tui` | Approval modal variants, `pause_all` / `/panic` |

---

## 6. Security model

- **Taint tracking:** once untrusted content enters the context, any Tier ≥2 action requires explicit confirmation with provenance, even if previously auto-approved.
- **`admin_*` never auto-approved:** `-y` / `grantSession('*')` never covers `admin.*` / `admin_*`.
- **Global kill switch (`pause_all` / `fam panic`):** checked before every tool execution in `PermissionGate`.

---

## 7. Implementation phases (adjusted for A1–A4)

- **Phase 0 — Foundations:** verify code layout (A4); add `toolGroup` and `tainted` metadata to `packages/shared` and `mcp-host`; add taint & `pause_all` to `PermissionGate`; create `crates/fam-platform` with `PlatformBackend` trait (Linux + Windows); add `fam panic` CLI command.
- **Phase 1 — `desktop` read-only + launch:** app discovery (system + user), `apps.toml`, `apps_search`, `windows_list`, `system_info`, `app_open/open_url` with allowlist.
- *(Phases 2–3 Playwright browser phases skipped per A2 — ANARC `@fam/browser` is already integrated.)*
- **Phase 4 — Security layer:** taint tracking and provenance in the approval modal, secret-field redaction, focus guard, injection fixtures.
- **Phase 5 — `admin` helper:** separate binary, polkit/UAC, structured `command_spec`, explain/classify/preview/typed-confirm pipeline, audit log, rollback hints, package-manager wrappers.
- **Phase 6 — Advanced desktop control:** AT-SPI / UIA `ui_tree`/`ui_act`, raw input as last resort with focus guard, per-app adapters, clipboard, notifications.
- **Phase 7 — Vision, recipes, scheduler (optional):** OCR/VLM fallback, `fam recipe save/run`, scheduled tasks.
- **Phase 8 — TUI, handoff integration, docs, evals:** modals, indicators, `docs/tools.md`, ADR-006/007.
