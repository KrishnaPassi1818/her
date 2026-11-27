# Parity Notes & Behaviour Ambiguities (`R-P0-06`)

Documented ambiguities observed while recording the Phase 0 parity oracles (`tests/oracle/`), so the Rust implementation reproduces TS behaviour without guessing.

1. **`ToolValidator.validateAndCoerce` vs `ToolValidator.repairArguments`**:
   - `repairArguments(rawArgs, tool)` runs first to parse double-encoded JSON strings for `object`/`array` schema properties; `validateAndCoerce(tool, repairedArgs)` then coerces safe primitives (e.g., `"10"` → `10` for `number`/`integer`) and validates with JSON Schema.
2. **`PermissionGate.check` argument order & precedence**:
   - Signature: `check(toolName, initialTier, args)`.
   - Precedence: `pause_all` (`fam panic`) > explicit `deny` globs > `admin` no-auto-approve (`tier >= 4` or `admin*` never bypassed by `grantSession('*')`) > `allow` globs > `commandPrefixAllowlist` (for Tier 3) > session grants > tier default (`0` auto-allow, `1` auto-allow in workspace, `2–4` prompt).
3. **`BlobStore` offload & `read`/`grep` signatures**:
   - `shouldOffload(content)` checks character threshold; `store(content)` returns `{ handle, lines, bytes }` (`blob_<hash>`). `read(handle, startLine, endLine)` is 1-indexed inclusive; missing handle throws an error.
4. **`AgentLoop.run` abort behaviour**:
   - When `AbortSignal` is already aborted before or during a turn, `AgentLoop.run` throws `ModelError` (`"Agent loop interrupted by abort signal"`). In Rust `fam-agent`, cancellation via `CancellationToken` should emit a clean terminal `Error` / `Cancelled` event and exit without panicking (record exact event mapping in `docs/PARITY-DIFFS.md` in P6).
5. **SQLite memory DB (`~/.fam/db/memory.sqlite`)**:
   - Uses `WAL` mode + `synchronous = NORMAL`. If `sqlite-vec` extension is unavailable, falls back to `memory_embeddings (id TEXT PRIMARY KEY, embedding BLOB)`. `memory_meta` stores `embedding_model = 'nomic-embed-text'` and refuses to mix embedding models.
6. **Remote Git operations (D5)**:
   - `push`, `fetch`, `pull`, `remote`, `clone` are blocked in `servers/git` and must remain blocked in `fam-tools-git`.
