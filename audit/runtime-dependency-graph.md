# Runtime Dependency Graph & Startup Flow

```
User invokes `fam`
  |
  +--> [CURRENT BROKEN PATH]
  |      /home/krishna/.local/bin/fam -> scripts/fam.sh
  |      -> exec node packages/cli/dist/bin/fam.js
  |      -> ERR_MODULE_NOT_FOUND: @fam/shared/index.js
  |
  +--> [INTENDED RUST PATH]
         target/release/fam (crates/fam-cli/src/main.rs)
           |
           +--> Cli::parse() (clap)
           +--> Subcommands: doctor | config | trace | migrate | panic | memory
           +--> Headless (-p):
                  OllamaProvider::new() -> Session::spawn(provider, registry, cfg)
                  -> AgentLoop::run_turn() (crates/fam-agent/src/lib.rs)
                  -> AgentStateMachine -> Provider::chat_stream()
                  -> ToolRegistry + PermissionGate -> execute_tool_call()
```

## Stage Audit

1. **Launcher:** Broken (`/home/krishna/.local/bin/fam` -> `scripts/fam.sh` -> Node.js).
2. **CLI (`crates/fam-cli/src/main.rs`):** Compiles and parses args, but `run_headless` ignores `fam_config::load_config` and passes `ToolRegistry::new()` (0 tools).
3. **Config (`crates/fam-config/src/lib.rs`):** Loads TOML files, but `fam config show` uses relative `"config"` path.
4. **Provider (`crates/fam-provider/`):** `OllamaProvider` implemented with `reqwest` + `rustls-tls`.
5. **Agent Loop (`crates/fam-agent/src/lib.rs`):** Explicit `AgentStateMachine`, `ContextManager`, `StuckDetector`, `HookManager`.
6. **Tool Registry & Policy (`crates/fam-tools/`, `crates/fam-policy/`):** `execute_tool_call` pipeline exists and has unit tests, but is not populated by `fam-cli`.
7. **MCP (`crates/fam-mcp/`):** `McpStdioClient` & `McpSupervisor` exist, but `fam-cli` does not connect to `config/servers.toml` or ANARC.
