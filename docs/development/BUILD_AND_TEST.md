# Building & Testing Aanya

## Hardware Build Constraint

Limit parallel Cargo codegen/linking jobs on 16–24 GB hosts to prevent `ld` OOM:

```bash
export CARGO_BUILD_JOBS=2
```

## Build Commands

```bash
# Debug build
CARGO_BUILD_JOBS=2 cargo build --workspace

# Release binaries
CARGO_BUILD_JOBS=2 cargo build --release --locked --bin aanya --bin fam --bin aanya-tui
```

## CI & Layered Test Suites

```bash
# Full Rust xtask gate (fmt, clippy -D warnings, tests, doc-tests, dep/language/schema gates)
CARGO_BUILD_JOBS=2 cargo xtask ci

# Full 14-target layered harness suite (L0..L4 + L6 injection)
./scripts/run-all-tests.sh --layer all

# Equivalent CLI wrapper
cargo run -p aanya-cli -- test --layer all
```

### Live Suites (Optional / Environment-Dependent)

- `aanya bench run --suite aanya --split primary` — requires Ollama running locally (`127.0.0.1:11434`) with `qwen3.5:4b` and Chrome/Chromium + `chromedriver` in `PATH`.
- `scripts/ci-desktop.sh` — runs desktop/window tests under headless `Xvfb` + `openbox` when available.
- Optional external Cargo audit utilities (`cargo-machete`, `cargo-deny`, `cargo-audit`, `cargo-llvm-cov`) can be run if installed locally.
