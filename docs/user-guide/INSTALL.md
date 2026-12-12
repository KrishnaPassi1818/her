# Installing HER

## Option 1: Non-Root Install Script (Recommended)

```bash
./scripts/install.sh
```

`scripts/install.sh` refuses to run as root (`id -u == 0`), builds `her`, `aanya` (optional compatibility shim), and `her-tui` with `--release --locked` (`CARGO_BUILD_JOBS=2`), verifies SHA-256 checksums (`sha256sum -c SHA256SUMS`), installs into `${HER_INSTALL_DIR:-$HOME/.local/bin}`, writes Bash/Zsh/Fish completions under `${XDG_DATA_HOME:-$HOME/.local/share}`, and prints `PATH` instructions without modifying shell startup files.

## Option 2: Cargo Install

```bash
CARGO_BUILD_JOBS=2 cargo install --path crates/her-cli --locked
```

Ensure `~/.cargo/bin` (or `~/.local/bin`) is on `PATH`:

```bash
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
```

## Shell Completions

Generate manually anytime via:

```bash
her completions bash > ~/.local/share/bash-completion/completions/her
her completions zsh  > ~/.local/share/zsh/site-functions/_her
her completions fish > ~/.config/fish/completions/her.fish
```

## Verify Installation

```bash
her --version
her doctor
```

## Legacy `~/.aanya` / XDG Migration

If legacy directories (`~/.aanya`, `~/.fam`, `~/.config/aanya`, `~/.local/share/aanya`, `~/.cache/aanya`) exist, HER performs a non-destructive one-time migration (`ensure_all_migrated_dirs`) backing up source TOML configs to `backup-pre-her`, never overwriting existing HER configuration, and validating migrated TOML configs and SQLite memory DB (`memory.sqlite`). You can also invoke migration explicitly:

```bash
# Auto-detect and migrate all legacy home & XDG directories
her migrate --dry-run
her migrate

# Or migrate a specific directory pair
her migrate --from ~/.aanya --to ~/.her --dry-run
her migrate --from ~/.aanya --to ~/.her
```
