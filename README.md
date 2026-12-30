<p align="center">
  <img src="assets/her_logo.png" alt="HER Logo" width="260" />
</p>

<h1 align="center">HER (<code>her</code>)</h1>

<p align="center">
  <strong>Local-First Rust AI Agent Harness</strong>
</p>

---

HER (`her`) is a single-binary Rust coding and local automation agent harness designed around local Ollama models (such as `qwen3.5:4b`), capability-confined workspace access, 5-tier policy enforcement, native WebDriver browser automation (`thirtyfour`), email workflow tooling, and deterministic evaluation.

> Note: An optional `aanya` executable compatibility shim is built alongside `her` and forwards arguments directly to `her`.

## Quick Start

```bash
# Install to ~/.local/bin (builds locked release binaries + SHA-256 check + shell completions)
./scripts/install.sh

# Or build directly with Cargo
CARGO_BUILD_JOBS=2 cargo build --release --locked --bin her --bin aanya --bin her-tui

# Inspect host capabilities (Ollama, Chrome/Chromium/Brave WebDriver, bwrap, config, fixture site)
her doctor

# Run one-shot headless prompt (positional or -p/--print)
her "Summarize this workspace" --verbose
her -p "List Rust crates" --output-format json

# Inspect registered tools and their risk tiers
her tools list

# Run full workspace CI checks and test layers
cargo xtask ci
./scripts/run-all-tests.sh --layer all

# Run the 30-task + 6-holdout HER benchmark against local Ollama
her bench run --suite her --split all
```

## Capabilities & Platform Support

- **Runtime:** Pure Rust (`her`, `her-tui`, 28 workspace library crates, 3 in-process/stdio MCP server crates: `her-fs`, `her-sandbox`, `her-desktop`). Zero Node.js or Python runtime required to start `her`.
- **LLM Provider:** Local Ollama streaming HTTP client (`her-provider`) with `think` control, thinking-tag isolation, schema-guided argument repair, and `cloud-providers` disabled by default.
- **Filesystem & Sandbox:** `cap-std` capability-confined `WorkspaceRoot` (`her-sandbox-core`), `SafePath::parse_in_root` blocking traversals and symlink escapes, process-group `SIGTERM -> SIGKILL` cancellation, env scrubbing, 256 KB output cap, optional Bubblewrap (`bwrap --unshare-net`) isolation, and turn-based `CheckpointManager` + `fs.undo`.
- **Browser Automation:** 10 native `thirtyfour` WebDriver tools (`browser.detect` .. `browser.download`) managing ephemeral `chromedriver` sessions and isolated `TempDir` profiles; supports Chrome, Chromium, and Brave. Optional legacy ANARC bridge remains configured cleanly if `anarc-ctl` is installed (not required).
- **Email Workflows:** `email.list`, `email.get`, `email.summarize`, `email.create_draft`, and approval-gated Tier-3 `email.send` backed by either deterministic local `FixtureMailboxBackend` or async TCP/`rustls` IMAP/SMTP (`her-tools-email`).
- **Desktop Automation:** 19 `desktop.*` tools (`her-desktop-core`) supporting Linux Hyprland (`hyprctl`) and X11 (`xdotool`/`wmctrl`/`import`), tested via fixtures and headless X11 (`xvfb-run`/ci-desktop). Non-Linux backends compile as structured platform stubs.

## Documentation Map

- Architecture: [OVERVIEW.md](docs/architecture/OVERVIEW.md), [TOOL_CONTRACTS.md](docs/architecture/TOOL_CONTRACTS.md), [ORCHESTRATION.md](docs/architecture/ORCHESTRATION.md)
- Security: [THREAT_MODEL.md](docs/security/THREAT_MODEL.md), [PERMISSIONS.md](docs/security/PERMISSIONS.md)
- User Guide: [INSTALL.md](docs/user-guide/INSTALL.md), [CONFIGURATION.md](docs/user-guide/CONFIGURATION.md), [CLI.md](docs/user-guide/CLI.md), [TOOLS.md](docs/user-guide/TOOLS.md), [BROWSER_AUTOMATION.md](docs/user-guide/BROWSER_AUTOMATION.md), [EMAIL_WORKFLOW.md](docs/user-guide/EMAIL_WORKFLOW.md), [VERBOSE_MODE.md](docs/user-guide/VERBOSE_MODE.md)
- Development & Benchmarks: [BUILD_AND_TEST.md](docs/development/BUILD_AND_TEST.md), [ADDING_A_TOOL.md](docs/development/ADDING_A_TOOL.md), [RELEASING.md](docs/development/RELEASING.md), [METHODOLOGY.md](docs/benchmarks/METHODOLOGY.md), [TASK_CATALOG.md](docs/benchmarks/TASK_CATALOG.md), [RESULTS.md](docs/benchmarks/RESULTS.md)
- Audits & Records: [BASELINE.md](docs/audit/BASELINE.md), [KNOWN_ISSUES.md](docs/audit/KNOWN_ISSUES.md), [FAM_OCCURRENCE_AUDIT.md](docs/audit/FAM_OCCURRENCE_AUDIT.md), [HER_RENAME_REPORT.md](docs/reports/HER_RENAME_REPORT.md)

## Known Limitations

- `cargo-machete`, `cargo-deny`, `cargo-audit`, and `cargo-llvm-cov` are optional external tools (not pre-installed in the reference host environment).
- `anarc-ctl` and `ydotool` are optional external binaries; `her doctor` reports `[WARN]` when absent while keeping native `thirtyfour` WebDriver and `MockBackend` tests green.
- Windows and macOS `her-platform` adapters are non-Linux stubs; production desktop execution targets Linux Wayland (Hyprland) and X11.
