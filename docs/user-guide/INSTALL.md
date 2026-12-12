# Installing Aanya

## Option 1: Non-Root Install Script (Recommended)

```bash
./scripts/install.sh
```

`scripts/install.sh` refuses to run as root (`id -u == 0`), builds `aanya`, `fam` (compatibility shim), and `aanya-tui` with `--release --locked` (`CARGO_BUILD_JOBS=2`), verifies SHA-256 checksums (`sha256sum -c SHA256SUMS`), installs into `${AANYA_INSTALL_DIR:-$HOME/.local/bin}`, writes Bash/Zsh/Fish completions under `${XDG_DATA_HOME:-$HOME/.local/share}`, and prints `PATH` instructions without modifying shell startup files.

## Option 2: Cargo Install

```bash
CARGO_BUILD_JOBS=2 cargo install --path crates/aanya-cli --locked
```

Ensure `~/.cargo/bin` (or `~/.local/bin`) is on `PATH`:

```bash
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
```

## Shell Completions

Generate manually anytime via:

```bash
aanya completions bash > ~/.local/share/bash-completion/completions/aanya
aanya completions zsh  > ~/.local/share/zsh/site-functions/_aanya
aanya completions fish > ~/.config/fish/completions/aanya.fish
```

## Verify Installation

```bash
aanya --version
aanya doctor
```

## Legacy `~/.fam` Migration

If `~/.fam` exists and `~/.aanya` does not, Aanya performs a non-destructive one-time migration (`ensure_migrated_home`) copying TOML configs (backed up to `~/.fam/backup-pre-aanya`), traces, sessions, and SQLite memory DB (`memory.sqlite`). You can also invoke migration explicitly:

```bash
aanya migrate --from ~/.fam --to ~/.aanya --dry-run
aanya migrate --from ~/.fam --to ~/.aanya
```
