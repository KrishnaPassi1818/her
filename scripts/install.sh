#!/usr/bin/env bash
set -euo pipefail

# Non-root local installer for Aanya CLI + optional legacy `fam` compatibility shim.

if [ "$(id -u)" -eq 0 ]; then
  echo "Refusing to run as root. Run as an unprivileged user." >&2
  exit 1
fi

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
INSTALL_DIR="${AANYA_INSTALL_DIR:-$HOME/.local/bin}"
DATA_SHARE="${XDG_DATA_HOME:-$HOME/.local/share}"

mkdir -p "$INSTALL_DIR"

echo "[install] Building locked release binaries (aanya, aanya-tui, fam compat shim)..."
CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}" cargo build \
  --manifest-path "$ROOT_DIR/Cargo.toml" \
  --release --locked \
  --bin aanya --bin fam --bin aanya-tui

STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "$STAGE_DIR"' EXIT

for bin in aanya fam aanya-tui; do
  cp "$ROOT_DIR/target/release/$bin" "$STAGE_DIR/$bin"
done

(
  cd "$STAGE_DIR"
  sha256sum aanya fam aanya-tui > SHA256SUMS
  sha256sum -c SHA256SUMS
)

for bin in aanya fam aanya-tui; do
  install -m 0755 "$STAGE_DIR/$bin" "$INSTALL_DIR/$bin"
done

mkdir -p "$DATA_SHARE/bash-completion/completions" \
         "$DATA_SHARE/zsh/site-functions" \
         "$DATA_SHARE/fish/vendor_completions.d"

"$INSTALL_DIR/aanya" completions bash > "$DATA_SHARE/bash-completion/completions/aanya"
"$INSTALL_DIR/aanya" completions zsh > "$DATA_SHARE/zsh/site-functions/_aanya"
"$INSTALL_DIR/aanya" completions fish > "$DATA_SHARE/fish/vendor_completions.d/aanya.fish"

echo "[install] Installed binaries to $INSTALL_DIR and shell completions to $DATA_SHARE"
case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *)
    echo "[install] NOTE: '$INSTALL_DIR' is not on PATH."
    echo "          Add this line manually to your shell rc if desired:"
    echo "          export PATH=\"$INSTALL_DIR:\$PATH\""
    ;;
esac
"$INSTALL_DIR/aanya" --version
