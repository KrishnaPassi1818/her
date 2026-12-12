#!/usr/bin/env bash
set -euo pipefail

LAYER="all"
LIVE_DESKTOP=0
LIVE_ANARC=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --layer)
      LAYER="${2:-all}"
      shift 2
      ;;
    --live-desktop)
      LIVE_DESKTOP=1
      shift
      ;;
    --live-anarc)
      LIVE_ANARC=1
      shift
      ;;
    -h|--help)
      echo "Usage: $0 [--layer all|L0|L1|L2|L3|L4|L5|L6] [--live-desktop] [--live-anarc]"
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 2
      ;;
  esac
done

export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
RESULTS=()
FAILURES=0

run_step() {
  local name="$1"
  shift
  echo "==> [$name] $*"
  if "$@"; then
    RESULTS+=("$name|PASS")
  else
    RESULTS+=("$name|FAIL")
    FAILURES=$((FAILURES + 1))
  fi
}

should_run() {
  [[ "$LAYER" == "all" || "$LAYER" == "$1" ]]
}

if should_run "L0"; then
  run_step "L0-fmt" cargo fmt --all -- --check
  run_step "L0-clippy" cargo clippy --workspace --all-targets -- -D warnings
  run_step "L0-langs" cargo xtask check-languages --strict
  run_step "L0-deps" cargo xtask check-deps
fi

if should_run "L1"; then
  run_step "L1-unit" cargo test --workspace --lib
fi

if should_run "L2"; then
  run_step "L2-contract" cargo test -p aanya-cli --test policy_coverage
  run_step "L2-mcp" cargo test -p aanya-mcp
fi

if should_run "L3"; then
  run_step "L3-policy" cargo test -p aanya-policy --test policy_matrix
fi

if should_run "L4"; then
  run_step "L4-desktop" cargo test -p aanya-cli --test desktop_e2e
  run_step "L4-fs" cargo test -p aanya-cli --test fs_e2e
  run_step "L4-browser" cargo test -p aanya-cli --test browser_resilience --test browser_live_anarc
  run_step "L4-cross" cargo test -p aanya-cli --test cross_e2e
  run_step "L4-sandbox" cargo test -p aanya-sandbox --test sandbox_hardening
fi

if should_run "L6"; then
  run_step "L6-inject" cargo test -p aanya-cli --test browser_resilience l6_prompt_injection
fi

if [[ "$LIVE_DESKTOP" == "1" ]]; then
  run_step "LIVE-desktop" env FAM_LIVE_DESKTOP=1 cargo test -p aanya-desktop -- --ignored
fi

if [[ "$LIVE_ANARC" == "1" ]]; then
  run_step "LIVE-anarc" env FAM_LIVE_ANARC=1 cargo test -p aanya-cli --test browser_live_anarc anarc_live_fixture_suite
fi

if [[ "$LAYER" == "L5" ]]; then
  run_step "L5-dev-k1" cargo run -q -p aanya-cli --bin aanya -- bench-ax --split dev --k 1
fi

echo ""
echo "=== Test Summary ==="
printf "%-18s | %s\n" "Layer/Suite" "Status"
printf "%-18s-+-%s\n" "------------------" "------"
for row in "${RESULTS[@]}"; do
  IFS='|' read -r k v <<< "$row"
  printf "%-18s | %s\n" "$k" "$v"
done

if [[ "$FAILURES" -gt 0 ]]; then
  echo "FAILED: $FAILURES suite(s) failed" >&2
  exit 1
fi
echo "ALL REQUESTED LAYERS PASSED"
