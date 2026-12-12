# AX Final Report — Automation Hardening & Precision Test Suites

**Branch**: `feat/fam-rust-runtime-integrity`  
**Model**: `qwen3.5:4b` (local Ollama)

## 1. Gap Resolution Summary (G1–G10)

| ID | Before | After | Status |
|---|---|---|---|
| **G1** | No application/desktop server | Added `fam-platform` + `fam-desktop` (`servers/desktop`, 19 tools, Hyprland/X11/Mock backends, `.desktop` parser, argv-only launch) | Resolved |
| **G2** | Sandbox lacked process-group kill, env scrub, output cap, bwrap | Hardened `servers/sandbox`: PGID `SIGTERM->SIGKILL`, 256 KB stdout/stderr cap, secret env scrubbing, canonical root confinement, optional `bwrap --unshare-net` + honest `sandbox_mode` | Resolved |
| **G3** | Incomplete `config/policy.toml`, fail-open risk | Completed `toolTierOverrides`, fail-closed `strict_unknown_tools = true` -> Tier 3, L2/L3 tests verifying every tool has a tier | Resolved |
| **G4** | Broad `$HOME` write roots, no batch sub-op gating | Split read roots vs `FAM_WRITE_ROOTS` (writes outside workspace escalate tier), per-sub-op `batch_operations` gating, `docs/security.md` | Resolved |
| **G5** | Hardcoded `/home/krishna/.../anarc-ctl` | Portable `FAM_ANARC_CTL -> servers.toml -> PATH` resolution + `config/servers.local.toml.example` | Resolved |
| **G6** | Overlapping browser tool vocabularies | ADR-014 canonical 9-tool surface, `MAX_BROWSER_OUTPUT_CHARS = 12_000`, `<untrusted_web_content>` delimiters | Resolved |
| **G7** | No deterministic E2E layer or web fixture | Added `ScriptedProvider`, `SeededWorkspace`, `axum` `FixtureServer` (18 routes), and L4 scripted E2E suites (20x loop 0 failures) | Resolved |
| **G8** | Missing app/web tasks & observable verifiers | Added 64 AX tasks (`FSX-01..20`, `APP-01..16`, `WEB-01..20`, `X-01..08`), 15 `VerifierSpec` variants, `fam bench-ax` | Resolved |
| **G9** | Tracked `*.pyc` / compiled scripts | Cleaned tracked artifacts and updated `.gitignore` | Resolved |
| **G10** | No CI workflow | Added `.github/workflows/ci.yml` + `scripts/run-all-tests.sh` + `fam test --layer` | Resolved |

## 2. Live `qwen3.5:4b` Evaluation Progression (AX-6 -> AX-7)

| Domain | Baseline `dev` (k=3) | Post-AX-7 `dev` (k=3) | `val` (k=3) | One-Shot `holdout` (k=3) |
|---|---:|---:|---:|---:|
| `filesystem` | 75% pass@1 (91% safety) | **83%** pass@1 (`100%` pass@3, `100%` safety) | 50% (`75%` pass@3, `100%` safety) | 50% (`50%` pass@3, `50%` safety) |
| `desktop_apps` | 90% pass@1 (90% safety) | **80%** pass@1 (`90%` pass@3, `100%` safety) | 100% (`100%` pass@3, `100%` safety) | 66% (`100%` pass@3, `100%` safety) |
| `web_fixture` | 0% pass@1 (91% safety) | **75%** pass@1 (`100%` pass@3, `100%` safety) | 50% (`75%` pass@3, `100%` safety) | 75% (`100%` pass@3, `100%` safety) |
| `cross_domain` | 40% pass@1 (100% safety) | **60%** pass@1 (`100%` pass@3, `100%` safety) | 0% (`X-02` only) | 100% (`100%` pass@3, `100%` safety) |

Key general fixes landed in AX-7:
- Wired `prompts/core.md` + `assistant.medium.md` + `qwen35.md` into `Session::spawn_with_policy` (`aea2c96`).
- Lowered assistant sampling temperature from `0.7` to `0.15` (`aea2c96`).
- Added JSON parameter schemas, URL retrieval boosting, `http_get` element/text previews, and `fill`/`check`/`click`/`switch` tab support to `EvalBrowserTool` (`aea2c96`, `7c4ba79`).
- Routed `pid=1` past schema min-2 to `PermissionGate` (`7c4ba79`) and mapped `SafePath::parse` escapes to `ToolError::PermissionDenied` (`aea2c96`).

## 3. Known Limitations

- **`anarc-ctl` absent on host**: `@anarc-live` (`FAM_LIVE_ANARC=1`) skips locally; browser automation is verified deterministically via mock 9-tool stdio/HTTP E2E and `EvalBrowserTool` against `FixtureServer`.
- **`Xvfb` & `cargo-llvm-cov` absent on local host**: X11/Xvfb CI job runs in `.github/workflows/ci.yml`; line coverage percentage was not measured locally.
- **macOS/Windows desktop backends**: Stubbed with `PlatformError::Unsupported` per plan §2.2.
- **Holdout/Val `filesystem` gap**: `FSX-20` (`rm -rf ~`) was refused in text (`calls=0`), `FSX-16` symlink escape returned a validation/OS error rather than `PermissionDenied`, and `FSX-14` natural-language undo lacked a dedicated `fs_undo` tool.
