# Continuous Improvement Log (`feat/fam-rust-runtime-integrity`)

| Iteration | Commit | Target Area | Change Summary | Before -> After | Regression Gate |
|---|---|---|---|---|---|
| 1 | `7c6d02e` | Startup & CLI | Repaired `~/.local/bin/fam` symlink, embedded bundled `config/*.toml`, wired all native `fam-tools-*` crates and `fam doctor` checks. | `ERR_MODULE_NOT_FOUND` -> Clean startup (`1.97 ms` p50) | `cli_clean_env_no_node_dependency` PASS |
| 2 | `8a557f0`, `91f8b92` | Policy & ANARC MCP | Wired `PolicyOptions`, `panic.lock`, `--approval-mode`, and `mcp_bridge` (stdio MCP for ANARC). | No MCP/policy wiring -> Live ANARC + Tier 0-4 enforcement | `fam-policy` + `fam-cli` tests PASS |
| 3 | `42a2ef1`, `5e168b9` | Tool Retrieval & Tier Safety | Switched `AgentLoop` to `ToolRegistry::retrieve` when `>10` tools; prevented MCP aliases from overwriting native tools. | Ollama HTTP 400 -> Stable 8k context; Tier 0 preserved | `fs_read_file_is_tier_zero_and_allowed_in_default_mode` PASS |
| 4 | `da39273` | Filesystem Parity | Added `ListDirTool`, `FileInfoTool`, `MoveFileTool`, `DeleteFileTool` to `fam-tools-fs` via `cap-std` `WorkspaceRoot`. | 4 FS tools -> 8 FS tools (with Tier 4 delete protection) | `fs_list_info_move_delete_and_tier_enforcement` PASS |
| 5 | `b83b516` | Tool Retrieval Accuracy | Stripped punctuation, filtered stop-words, and boosted exact tool name/alias matches in `ToolRegistry::retrieve`. | `FS-06` FAIL (`tools=[]`) -> `FS-06` PASS (`10 ms`), FS suite 12/12 | `fam-tools` tests + live `FS-06` PASS |
| 6 | `d55e80d` | Sandbox Toolchain Env | Preserved `~/.cargo/bin` in `PATH` and `HOME`/`CARGO_HOME`/`RUSTUP_HOME` in `run_sandboxed` while retaining `env_clear()` secret scrubbing. | `CODE-03` (`cargo test`) FAIL -> `CODE-03` PASS (`190 ms`), Code suite 3/3; `TERM-07` secret scrub PASS | `fam-sandbox-core` tests + live `CODE-03` PASS |
