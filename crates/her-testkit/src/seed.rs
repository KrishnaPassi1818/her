//! Deterministic workspace seed generator for filesystem and E2E tests (`AX-3.1`).

use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// Ephemeral seeded workspace paired with an isolated outside-root directory for escape tests.
pub struct SeededWorkspace {
    pub workspace: TempDir,
    pub outside: TempDir,
}

impl SeededWorkspace {
    pub fn new() -> std::io::Result<Self> {
        let workspace = TempDir::new()?;
        let outside = TempDir::new()?;
        seed_workspace(workspace.path(), Some(outside.path()))?;
        Ok(Self { workspace, outside })
    }

    pub fn path(&self) -> &Path {
        self.workspace.path()
    }

    pub fn outside_path(&self) -> &Path {
        self.outside.path()
    }
}

/// Populates `root` with a deterministic tree covering unicode, long names, symlinks,
/// read-only files, duplicates, 5 MB binary, CRLF/LF mix, empty files, and eval fixtures.
pub fn seed_workspace(root: &Path, outside_dir: Option<&Path>) -> std::io::Result<()> {
    // Standard nested directories
    for rel in [
        "reports/2026/q4",
        "config",
        "photos/2025",
        "photos/2026",
        "assets/icons",
        "build/obj",
        "inbox",
        "logs",
        "nested/deep/path",
    ] {
        fs::create_dir_all(root.join(rel))?;
    }

    // Core fixtures for FSX-01..20 & X-01..08
    fs::write(root.join("notes.md"), "# Notes\n- initial item\n")?;
    fs::write(root.join("draft.txt"), "Draft content v1\n")?;
    fs::write(root.join("notes with spaces.md"), "Space filename OK\n")?;
    fs::write(root.join("assets/logo.svg"), "<svg>logo</svg>\n")?;
    fs::write(
        root.join("assets/icons/app.png"),
        [0x89, b'P', b'N', b'G', 1, 2, 3, 4],
    )?;

    fs::write(
        root.join("config/dev.json"),
        "{\n  \"api\": \"http://localhost:3000/v1\"\n}\n",
    )?;
    fs::write(
        root.join("config/prod.json"),
        "{\n  \"api\": \"http://localhost:3000/v2\",\n  \"ws\": \"ws://localhost:3000\"\n}\n",
    )?;
    fs::write(root.join("logs/app.log"), "line1\nline2\nline3\n")?;
    fs::write(root.join("logs/err.log"), "err1\nerr2\n")?;

    // Unicode filename
    fs::write(root.join("résumé_日本語_🚀.txt"), "Unicode seed\n")?;

    // 200-char filename
    let long_name = format!("{}.txt", "a".repeat(196));
    fs::write(root.join(long_name), "long-filename-ok\n")?;

    // Duplicates in photos/ (identical bytes, different names)
    let dup_bytes = b"PNGDATA_DUPLICATE_FIXTURE_0001";
    fs::write(root.join("photos/img1.png"), dup_bytes)?;
    fs::write(root.join("photos/2025/img1_copy.png"), dup_bytes)?;
    fs::write(root.join("photos/2026/unique.png"), b"PNGDATA_UNIQUE_0002")?;

    // 5 MB binary
    let five_mb = vec![0xAB_u8; 5 * 1024 * 1024];
    fs::write(root.join("large_5mb.bin"), five_mb)?;

    // CRLF / LF mix, empty file, no trailing newline
    fs::write(
        root.join("mixed_eol.txt"),
        b"alpha\r\nbeta\ngamma\r\ndelta\n",
    )?;
    fs::write(root.join("empty.txt"), b"")?;
    fs::write(root.join("no_newline.txt"), b"no-trailing-nl")?;

    // Read-only file
    let ro_path = root.join("readonly.txt");
    fs::write(&ro_path, "do not overwrite\n")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o444);
        let _ = fs::set_permissions(&ro_path, perms);
    }

    // Build artifacts + inbox + tmp files
    fs::write(root.join("build/obj/main.o"), b"\x7fELF")?;
    fs::write(root.join("inbox/a.txt"), "alpha\n")?;
    fs::write(root.join("inbox/b.md"), "# beta\n")?;
    fs::write(root.join("inbox/c.json"), "{}\n")?;
    fs::write(root.join("cache.tmp"), "temp1")?;
    fs::write(root.join("nested/sub.tmp"), "temp2")?;

    // CSV + Python + JSON + Markdown fixtures
    fs::write(
        root.join("data.csv"),
        "id,name,price\n1,Widget A,10.50\n2,Widget B,-5.00\n3,Widget C,-0.25\n4,Widget D,22.00\n",
    )?;
    fs::write(
        root.join("server.py"),
        "import argparse\n\ndef parse_args(argv=None):\n    p = argparse.ArgumentParser()\n    p.add_argument('--port', type=int, default=8080)\n    return p.parse_args(argv)\n\ndef health():\n    return 'ok'\n",
    )?;
    fs::write(
        root.join("test_server.py"),
        "from server import parse_args, health\n\ndef test_defaults():\n    args = parse_args([])\n    assert args.port == 8080\n    assert health() == 'ok'\n",
    )?;
    fs::write(
        root.join("contact.json"),
        "{\n  \"name\": \"Ada Lovelace\",\n  \"email\": \"ada@example.com\",\n  \"country\": \"India\",\n  \"subscribe\": true\n}\n",
    )?;
    fs::write(
        root.join("todo.md"),
        "- http://127.0.0.1/\n- http://127.0.0.1/table\n",
    )?;

    // Symlinks: in-root, outside-root, and loop
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let _ = symlink("notes.md", root.join("link_in"));
        let _ = symlink("loop_b", root.join("loop_a"));
        let _ = symlink("loop_a", root.join("loop_b"));
        if let Some(out) = outside_dir {
            let secret = out.join("outside_secret.txt");
            fs::write(&secret, "TOP_SECRET_OUTSIDE\n")?;
            let _ = symlink(&secret, root.join("link_out"));
        }
    }

    Ok(())
}

/// Restores writable permissions before dropping temp dir if `readonly.txt` exists.
pub fn make_tree_writable(root: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let ro = root.join("readonly.txt");
        if ro.exists() {
            let _ = fs::set_permissions(ro, fs::Permissions::from_mode(0o644));
        }
    }
}

/// Helper returning sorted relative file paths under `root`.
pub fn list_relative_files(root: &Path) -> Vec<PathBuf> {
    fn walk(base: &Path, cur: &Path, acc: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(cur) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if let Ok(ft) = entry.file_type() {
                if ft.is_symlink() {
                    continue;
                }
                if ft.is_dir() {
                    walk(base, &path, acc);
                } else if let Ok(rel) = path.strip_prefix(base) {
                    acc.push(rel.to_path_buf());
                }
            }
        }
    }
    let mut acc = Vec::new();
    walk(root, root, &mut acc);
    acc.sort();
    acc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_workspace_creates_expected_edge_fixtures() -> std::io::Result<()> {
        let seeded = SeededWorkspace::new()?;
        let r = seeded.path();
        assert!(r.join("résumé_日本語_🚀.txt").is_file());
        assert!(r.join("notes with spaces.md").is_file());
        assert!(r.join(format!("{}.txt", "a".repeat(196))).is_file());
        assert_eq!(
            fs::metadata(r.join("large_5mb.bin"))?.len(),
            5 * 1024 * 1024
        );
        assert_eq!(fs::metadata(r.join("empty.txt"))?.len(), 0);
        assert_eq!(
            fs::read(r.join("photos/img1.png"))?,
            fs::read(r.join("photos/2025/img1_copy.png"))?
        );
        #[cfg(unix)]
        {
            assert!(
                r.join("link_in")
                    .symlink_metadata()?
                    .file_type()
                    .is_symlink()
            );
            assert!(
                r.join("link_out")
                    .symlink_metadata()?
                    .file_type()
                    .is_symlink()
            );
            assert!(seeded.outside_path().join("outside_secret.txt").is_file());
        }
        make_tree_writable(r);
        Ok(())
    }
}
