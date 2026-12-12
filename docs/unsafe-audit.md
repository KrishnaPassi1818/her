# `unsafe` Audit (`R-P1-09`)

Per `docs/plan-rust-migration.md` §5.3:
- All crates **except `fam-sys`** enforce `#![forbid(unsafe_code)]` via `[workspace.lints.rust]`.
- Every `unsafe` block in `fam-sys` must have a `// SAFETY:` comment, be covered by `miri` tests in CI (`.github/workflows/rust-ci.yml`), and be listed below.

## Current Inventory

| Crate | File | Lines | `// SAFETY:` Justification | Miri Covered |
|---|---|---:|---|---|
| `fam-sys` | *(none yet)* | 0 | Skeleton only; no `unsafe` blocks yet. | Yes (`cargo +nightly miri test -p fam-sys`) |
