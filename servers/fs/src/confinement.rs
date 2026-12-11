use anyhow::{bail, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Confinement {
    workspace: PathBuf,
    authorized_roots: Vec<PathBuf>,
    write_roots: Vec<PathBuf>,
}

impl Confinement {
    /// Create a Confinement instance with a primary workspace and a list of authorized roots.
    /// If no additional roots are provided, defaults include the user's home directory
    /// and standard user folders (Downloads, Documents, Desktop) when available.
    pub fn new(workspace: impl AsRef<Path>) -> Result<Self> {
        let canonical_workspace = std::fs::canonicalize(workspace.as_ref())
            .unwrap_or_else(|_| workspace.as_ref().to_path_buf());
        Self::with_authorized_roots(canonical_workspace, Vec::<PathBuf>::new())
    }

    pub fn with_authorized_roots(
        workspace: impl AsRef<Path>,
        custom_roots: Vec<PathBuf>,
    ) -> Result<Self> {
        let canonical_workspace = match std::fs::canonicalize(workspace.as_ref()) {
            Ok(p) => p,
            Err(_) => workspace.as_ref().to_path_buf(),
        };

        let mut roots = Vec::new();
        roots.push(canonical_workspace.clone());

        // Add custom roots if provided
        for r in custom_roots {
            if let Ok(c) = std::fs::canonicalize(&r) {
                if !roots.contains(&c) {
                    roots.push(c);
                }
            } else if !roots.contains(&r) {
                roots.push(r);
            }
        }

        // Add default user locations if HOME is set
        if let Ok(home) = std::env::var("HOME") {
            let home_path = PathBuf::from(&home);
            if let Ok(canonical_home) = std::fs::canonicalize(&home_path) {
                if !roots.contains(&canonical_home) {
                    roots.push(canonical_home.clone());
                }
                // Also add standard folders if they exist
                for sub in &["Downloads", "Documents", "Desktop"] {
                    let sub_path = canonical_home.join(sub);
                    if sub_path.exists() {
                        if let Ok(c_sub) = std::fs::canonicalize(&sub_path) {
                            if !roots.contains(&c_sub) {
                                roots.push(c_sub);
                            }
                        }
                    }
                }
            }
        }

        // Also check FAM_AUTHORIZED_ROOTS environment variable
        if let Ok(env_roots) = std::env::var("FAM_AUTHORIZED_ROOTS") {
            for part in env_roots.split(':') {
                let trimmed = part.trim();
                if !trimmed.is_empty() {
                    let p = PathBuf::from(trimmed);
                    if let Ok(c) = std::fs::canonicalize(&p) {
                        if !roots.contains(&c) {
                            roots.push(c);
                        }
                    }
                }
            }
        }

        let mut write_roots = vec![canonical_workspace.clone()];
        if let Ok(env_write_roots) = std::env::var("FAM_WRITE_ROOTS") {
            for part in std::env::split_paths(&env_write_roots) {
                if !part.as_os_str().is_empty() {
                    if let Ok(c) = std::fs::canonicalize(&part) {
                        if !write_roots.contains(&c) {
                            write_roots.push(c);
                        }
                    } else if !write_roots.contains(&part) {
                        write_roots.push(part);
                    }
                }
            }
        }

        Ok(Self {
            workspace: canonical_workspace,
            authorized_roots: roots,
            write_roots,
        })
    }

    pub fn with_roots(
        workspace: impl AsRef<Path>,
        read_roots: Vec<PathBuf>,
        write_roots: Vec<PathBuf>,
    ) -> Result<Self> {
        let mut conf = Self::with_authorized_roots(workspace, read_roots)?;
        let mut w_roots = vec![conf.workspace.clone()];
        for r in write_roots {
            let c = std::fs::canonicalize(&r).unwrap_or(r);
            if !w_roots.contains(&c) {
                w_roots.push(c);
            }
        }
        conf.write_roots = w_roots;
        Ok(conf)
    }

    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    pub fn root(&self) -> &Path {
        &self.workspace
    }

    pub fn authorized_roots(&self) -> &[PathBuf] {
        &self.authorized_roots
    }

    pub fn write_roots(&self) -> &[PathBuf] {
        &self.write_roots
    }

    pub fn is_authorized(&self, path: &Path) -> bool {
        self.authorized_roots.iter().any(|r| path.starts_with(r))
    }

    pub fn is_write_authorized(&self, path: &Path) -> bool {
        self.write_roots.iter().any(|r| path.starts_with(r))
    }

    fn write_roots_display(&self) -> String {
        self.write_roots
            .iter()
            .map(|r| r.to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Resolve a target path and verify it falls within `write_roots` (workspace + `FAM_WRITE_ROOTS`).
    pub fn resolve_write(&self, user_path: impl AsRef<Path>) -> Result<PathBuf> {
        let p = user_path.as_ref();
        let resolved = self.resolve(p)?;
        if !self.is_write_authorized(&resolved) {
            bail!(
                "AccessDenied: Write path '{}' (resolved: '{}') escapes write roots [{}]. Set FAM_WRITE_ROOTS to permit writes outside workspace.",
                p.display(),
                resolved.display(),
                self.write_roots_display()
            );
        }
        Ok(resolved)
    }

    fn authorized_roots_display(&self) -> String {
        self.authorized_roots
            .iter()
            .map(|r| r.to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Resolve and verify that the target path remains strictly confined within authorized roots.
    pub fn resolve(&self, user_path: impl AsRef<Path>) -> Result<PathBuf> {
        let p = user_path.as_ref();
        let p_str = p.to_string_lossy();

        if p_str.contains('\0') {
            bail!("InvalidPath: Path contains a null byte");
        }

        // Handle common synthetic agent environment aliases and placeholder paths
        if p_str == "/workspace"
            || p_str == "/home/user/workspace"
            || p_str == "workspace"
            || p_str == "/path/to/test/workspace"
            || p_str == "/path/to/workspace"
            || p_str == "."
            || p_str.is_empty()
        {
            return Ok(self.workspace.clone());
        }
        if let Some(stripped) = p_str.strip_prefix("/workspace/") {
            return self.resolve(stripped);
        }
        if let Some(stripped) = p_str.strip_prefix("workspace/") {
            return self.resolve(stripped);
        }
        if let Some(stripped) = p_str.strip_prefix("fam-evaluation/workspace/") {
            return self.resolve(stripped);
        }
        if let Some(stripped) = p_str.strip_prefix("/home/user/workspace/") {
            return self.resolve(stripped);
        }

        let target = if p_str == "~" {
            if let Ok(home) = std::env::var("HOME") {
                PathBuf::from(home)
            } else {
                p.to_path_buf()
            }
        } else if let Some(stripped) = p_str.strip_prefix("~/") {
            if let Ok(home) = std::env::var("HOME") {
                PathBuf::from(home).join(stripped)
            } else {
                p.to_path_buf()
            }
        } else if p_str.starts_with("home/") || p_str.starts_with("root/") {
            PathBuf::from("/").join(p)
        } else if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.workspace.join(p)
        };

        // If path exists, canonicalize directly (resolves symlinks and ../)
        if target.exists() {
            let canonical = std::fs::canonicalize(&target)?;
            if !self.is_authorized(&canonical) {
                bail!(
                    "AccessDenied: Path '{}' (canonical: '{}') escapes authorized roots [{}]",
                    p.display(),
                    canonical.display(),
                    self.authorized_roots_display()
                );
            }
            return Ok(canonical);
        }

        // Walk components left-to-right resolving existing symlinks and folding `.`/`..`
        // so neither symlink escapes nor `nonexistent/../../outside` can slip past.
        let mut cur = PathBuf::new();
        for comp in target.components() {
            match comp {
                std::path::Component::Prefix(pre) => cur.push(pre.as_os_str()),
                std::path::Component::RootDir => cur.push(comp.as_os_str()),
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    if let Ok(canon) = std::fs::canonicalize(&cur) {
                        cur = canon;
                    }
                    cur.pop();
                }
                std::path::Component::Normal(seg) => {
                    cur.push(seg);
                    if let Ok(meta) = std::fs::symlink_metadata(&cur) {
                        if meta.file_type().is_symlink() {
                            match std::fs::canonicalize(&cur) {
                                Ok(canon) => cur = canon,
                                Err(_) => {
                                    // Dangling or cyclic symlink: check immediate read_link target
                                    if let Ok(link_target) = std::fs::read_link(&cur) {
                                        let resolved_link = if link_target.is_absolute() {
                                            link_target
                                        } else {
                                            cur.parent()
                                                .unwrap_or(&self.workspace)
                                                .join(link_target)
                                        };
                                        let norm_link = normalize_lexical(&resolved_link);
                                        if !self.is_authorized(&norm_link) {
                                            bail!(
                                                "AccessDenied: Broken symlink '{}' points outside authorized roots [{}]",
                                                p.display(),
                                                self.authorized_roots_display()
                                            );
                                        }
                                    }
                                    bail!(
                                        "AccessDenied: Broken or cyclic symlink along path '{}'",
                                        p.display()
                                    );
                                }
                            }
                        } else if cur.exists() {
                            if let Ok(canon) = std::fs::canonicalize(&cur) {
                                cur = canon;
                            }
                        }
                    }
                }
            }
        }

        let final_path = if cur.exists() {
            std::fs::canonicalize(&cur)?
        } else {
            cur
        };

        if !self.is_authorized(&final_path) {
            bail!(
                "AccessDenied: Path '{}' (resolved: '{}') escapes authorized roots [{}]",
                p.display(),
                final_path.display(),
                self.authorized_roots_display()
            );
        }

        Ok(final_path)
    }

    /// Return relative path display from workspace if possible, or ~/path if in HOME, or absolute path.
    pub fn relative_display(&self, path: &Path) -> PathBuf {
        if let Ok(rel) = path.strip_prefix(&self.workspace) {
            return rel.to_path_buf();
        }
        if let Ok(home) = std::env::var("HOME") {
            let home_path = PathBuf::from(home);
            if let Ok(rel_home) = path.strip_prefix(&home_path) {
                return PathBuf::from("~").join(rel_home);
            }
        }
        path.to_path_buf()
    }
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::Prefix(pre) => out.push(pre.as_os_str()),
            std::path::Component::RootDir => out.push(comp.as_os_str()),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::Normal(seg) => out.push(seg),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_confinement_resolves_valid_path() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("test.txt");
        fs::write(&file, "hello").unwrap();

        let conf = Confinement::new(tmp.path()).unwrap();
        let resolved = conf.resolve("test.txt").unwrap();
        assert_eq!(resolved, fs::canonicalize(&file).unwrap());
    }

    #[test]
    fn test_confinement_allows_authorized_roots() {
        let tmp_ws = tempfile::tempdir().unwrap();
        let tmp_downloads = tempfile::tempdir().unwrap();
        let file = tmp_downloads.path().join("downloaded.txt");
        fs::write(&file, "content").unwrap();

        let conf = Confinement::with_authorized_roots(
            tmp_ws.path(),
            vec![tmp_downloads.path().to_path_buf()],
        )
        .unwrap();

        let resolved = conf.resolve(&file).unwrap();
        assert_eq!(resolved, fs::canonicalize(&file).unwrap());
    }

    #[test]
    fn test_confinement_rejects_unauthorized_root() {
        let tmp_ws = tempfile::tempdir().unwrap();
        let tmp_secret = tempfile::tempdir().unwrap();
        let secret_file = tmp_secret.path().join("secret.txt");
        fs::write(&secret_file, "secret").unwrap();

        let conf = Confinement::with_authorized_roots(tmp_ws.path(), vec![]).unwrap();
        // Since tmp_secret is an isolated tempdir outside tmp_ws and not HOME, it should be rejected
        let res = conf.resolve(&secret_file);
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("AccessDenied"));
    }

    #[test]
    fn test_confinement_rejects_symlink_escape() {
        let tmp_root = tempfile::tempdir().unwrap();
        let tmp_outside = tempfile::tempdir().unwrap();

        let secret_file = tmp_outside.path().join("secret.txt");
        fs::write(&secret_file, "secret").unwrap();

        let link = tmp_root.path().join("link_to_secret");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&secret_file, &link).unwrap();

        let conf = Confinement::with_authorized_roots(tmp_root.path(), vec![]).unwrap();
        let res = conf.resolve("link_to_secret");
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("AccessDenied"));
    }

    #[test]
    fn test_confinement_write_roots_split_from_read_roots() {
        let tmp_ws = tempfile::tempdir().unwrap();
        let tmp_read_only = tempfile::tempdir().unwrap();
        let tmp_extra_write = tempfile::tempdir().unwrap();

        let ro_file = tmp_read_only.path().join("notes.txt");
        fs::write(&ro_file, "read me").unwrap();

        let conf = Confinement::with_roots(
            tmp_ws.path(),
            vec![
                tmp_read_only.path().to_path_buf(),
                tmp_extra_write.path().to_path_buf(),
            ],
            vec![tmp_extra_write.path().to_path_buf()],
        )
        .unwrap();

        // Read root permits read resolution
        assert!(conf.resolve(&ro_file).is_ok());
        // Write resolution rejects read-only root
        let write_err = conf.resolve_write(&ro_file).unwrap_err().to_string();
        assert!(write_err.contains("escapes write roots"));
        // Write resolution allows workspace and explicit write root
        assert!(conf.resolve_write("inside.txt").is_ok());
        assert!(conf
            .resolve_write(tmp_extra_write.path().join("ok.txt"))
            .is_ok());
    }
}
