# Repository `fam` -> `aanya` Occurrence Audit

Classification of all remaining `fam` / `.fam` occurrences across the codebase after completing the rename and adding the compatibility shim (`§10`):

## 1. Intentional Compatibility & Migration Code (Kept)

- **`crates/aanya-cli/Cargo.toml` & `crates/aanya-cli/src/fam_shim.rs`**: `[[bin]] name = "fam"` compatibility wrapper forwarding arguments and exit status cleanly to `aanya` (installed alongside `aanya` by `scripts/install.sh` during the transition period).
- **`crates/aanya-memory/src/migrate.rs` & `crates/aanya-cli/src/main.rs` (`ensure_migrated_home`, `migrate_fam_home`, `SubCmd::Migrate`)**: One-time non-destructive `~/.fam` -> `~/.aanya` migration (backing up TOML configs to `backup-pre-aanya` and writing `.migrated-from-fam`).
- **`crates/aanya-agent/src/hooks.rs`**: `load_project_instructions` checks `["AANYA.md", "FAM.md", "AGENTS.md"]` so legacy project instruction files continue loading cleanly.
- **`crates/aanya-config/src/lib.rs` & `crates/aanya-trace/src/lib.rs`**: Fallback support for legacy `FAM_*` environment variables when `AANYA_*` equivalents are unset, plus `.fam` fallback if `.aanya` does not exist yet.
- **`crates/aanya-platform/src/linux/mod.rs`**: Process protection guard (`comm == "aanya" || comm == "fam"`) prevents killing an active `aanya` or compatibility `fam` process.

## 2. Internal Test Fixtures & Pre-Migration Archives (Preserved Immutable)

- **`tests/oracle/` & `docs/audit/` & `docs/engineering/` & `docs/benchmarks/runs/` pre-rename records**: Pre-migration oracle transcripts, SQLite test data, baseline audit docs, and engineering reports are kept unchanged as historical baselines.
- **`crates/aanya-eval/src/fixture.rs`, `crates/aanya-platform/tests/fixtures/`, `servers/desktop/src/lib.rs`, `crates/aanya-tui/tests/tui_tests.rs`**: Synthetic test fixtures (`"FAM Test Fixture Index"`, `"fam - VS Code"`, mock TUI chat prompt `"How do I build fam?"`) retained for deterministic regression compatibility with existing integration tests.

## 3. Code Docstrings (Non-User-Facing)

- Crate doc comments (`//!`) in `aanya-types`, `aanya-config`, `aanya-sys`, `aanya-testkit`, `aanya-session`, `aanya-platform`, `aanya-trace`, `aanya-cli` still reference historical `fam` in a few internal `//!` lines and legacy subcommand examples; all user-facing CLI `--help`, `config/*.toml`, `scripts/install.sh`, `scripts/ci-desktop.sh`, `aanya-tui` CLI metadata, and primary docs use `aanya` / `Aanya`.
