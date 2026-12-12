# Release Checklist

1. **Verify Clean Workspace & Code Quality:**
   ```bash
   cargo fmt --all -- --check
   CARGO_BUILD_JOBS=2 cargo clippy --workspace --all-targets -- -D warnings
   CARGO_BUILD_JOBS=2 cargo xtask ci
   ./scripts/run-all-tests.sh --layer all
   ```
2. **Verify Release Binary Build & Clean-Shell Smoke Checks:**
   ```bash
   CARGO_BUILD_JOBS=2 cargo build --workspace --release --locked
   ./scripts/install.sh
   env -i PATH="$HOME/.local/bin:/usr/bin:/bin" HOME="$(mktemp -d)" aanya --version
   env -i PATH="$HOME/.local/bin:/usr/bin:/bin" HOME="$(mktemp -d)" aanya doctor --json
   ```
3. **Verify Benchmark & Holdout Gates (`docs/benchmarks/RESULTS.md` & `HOLDOUT_RESULTS.md`):**
   - Primary 30/30 pass, 100% security assertions, >=90% tool selection (>=85% hard), >=80% recovery, >=90% evidence, >=80% untouched holdouts, 0 unauthorized T3/T4, 0 secret leaks, 0 workspace escapes, 0 orphan child processes.
4. **Verify Git & Secrets Hygiene:**
   - Ensure `.env`, credentials, model files, `target/`, `*.sqlite-shm`, and `*.sqlite-wal` are untracked (`git status`, `git diff --check`).
   - Confirm repository URL / remote `KrishnaPassi1818/aanya` matches after GitHub rename before publishing release artifacts.
