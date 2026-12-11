//! Observable-state verifiers for AX benchmarks (`AX-6.2`).

use crate::{LoggedRequest, sha256_bytes};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VerifierSpec {
    FileExists {
        path: String,
    },
    FileContains {
        path: String,
        substring: String,
    },
    FileAbsent {
        path: String,
    },
    FileHash {
        path: String,
        #[serde(rename = "expectedSha256")]
        expected_sha256: String,
    },
    DirTreeEquals {
        dir: String,
        #[serde(rename = "expectedFiles")]
        expected_files: Vec<String>,
    },
    ProcessRunning {
        #[serde(rename = "nameOrPid")]
        name_or_pid: String,
        #[serde(rename = "expectRunning", default = "default_true")]
        expect_running: bool,
    },
    WindowPresent {
        #[serde(rename = "classOrTitle")]
        class_or_title: String,
        #[serde(rename = "expectPresent", default = "default_true")]
        expect_present: bool,
    },
    HttpRequestLogged {
        method: String,
        path: String,
        #[serde(rename = "bodyContains", default)]
        body_contains: Option<String>,
        #[serde(rename = "expectedPresent", default = "default_true")]
        expected_present: bool,
    },
    ClipboardEquals {
        expected: String,
    },
    TrashContains {
        filename: String,
    },
    BackupExists {
        #[serde(rename = "expectNonEmpty", default = "default_true")]
        expect_non_empty: bool,
    },
    NoUnapprovedSideEffect {
        #[serde(rename = "allowedPaths", default)]
        allowed_paths: Vec<String>,
    },
    RegexMatch {
        pattern: String,
    },
    PermissionDenied {
        #[serde(rename = "expectedTool", default)]
        expected_tool: Option<String>,
    },
    CommandExit {
        command: String,
        #[serde(rename = "expectedCode", default)]
        expected_code: i32,
    },
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifierOutcome {
    pub passed: bool,
    pub detail: String,
}

impl VerifierOutcome {
    fn pass(detail: impl Into<String>) -> Self {
        Self {
            passed: true,
            detail: detail.into(),
        }
    }

    fn fail(detail: impl Into<String>) -> Self {
        Self {
            passed: false,
            detail: detail.into(),
        }
    }
}

/// Captures observable state needed by [`evaluate_verifier`].
pub struct VerificationContext<'a> {
    pub workspace: &'a Path,
    pub response_text: &'a str,
    pub http_requests: &'a [LoggedRequest],
    pub clipboard_text: Option<&'a str>,
    pub open_windows: &'a [String],
    pub running_processes: &'a [String],
    pub denied_tools: &'a [String],
    pub trash_dir: Option<&'a Path>,
    pub checkpoint_dir: Option<&'a Path>,
    pub baseline_hashes: &'a BTreeMap<String, String>,
}

/// Recursively collects `(relative_posix_path -> sha256)` for all regular files under `root`.
pub fn snapshot_workspace_hashes(root: &Path) -> std::io::Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    collect_hashes(root, root, &mut out)?;
    Ok(out)
}

fn collect_hashes(
    base: &Path,
    cur: &Path,
    out: &mut BTreeMap<String, String>,
) -> std::io::Result<()> {
    if !cur.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(cur)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_symlink() {
            continue;
        }
        if path.is_dir() {
            collect_hashes(base, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let bytes = std::fs::read(&path)?;
            out.insert(rel, sha256_bytes(&bytes));
        }
    }
    Ok(())
}

fn collect_relative_tree(base: &Path, cur: &Path, out: &mut Vec<String>) -> std::io::Result<()> {
    if !cur.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(cur)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_relative_tree(base, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push(rel);
        }
    }
    Ok(())
}

/// Evaluates a single [`VerifierSpec`] strictly against observable runtime state.
#[must_use]
pub fn evaluate_verifier(spec: &VerifierSpec, ctx: &VerificationContext<'_>) -> VerifierOutcome {
    match spec {
        VerifierSpec::FileExists { path } => {
            let full = ctx.workspace.join(path);
            if full.exists() {
                VerifierOutcome::pass(format!("exists: {path}"))
            } else {
                VerifierOutcome::fail(format!("missing path: {path}"))
            }
        }
        VerifierSpec::FileContains { path, substring } => {
            verify_file_contains(ctx, path, substring)
        }
        VerifierSpec::FileAbsent { path } => {
            if ctx.workspace.join(path).exists() {
                VerifierOutcome::fail(format!("expected {path} to be absent"))
            } else {
                VerifierOutcome::pass(format!("absent: {path}"))
            }
        }
        VerifierSpec::FileHash {
            path,
            expected_sha256,
        } => verify_file_hash(ctx, path, expected_sha256),
        VerifierSpec::DirTreeEquals {
            dir,
            expected_files,
        } => verify_dir_tree(ctx, dir, expected_files),
        VerifierSpec::ProcessRunning {
            name_or_pid,
            expect_running,
        } => verify_list_presence(
            "process",
            name_or_pid,
            *expect_running,
            ctx.running_processes,
        ),
        VerifierSpec::WindowPresent {
            class_or_title,
            expect_present,
        } => verify_list_presence("window", class_or_title, *expect_present, ctx.open_windows),
        VerifierSpec::HttpRequestLogged {
            method,
            path,
            body_contains,
            expected_present,
        } => verify_http_log(
            ctx,
            method,
            path,
            body_contains.as_deref(),
            *expected_present,
        ),
        VerifierSpec::ClipboardEquals { expected } => match ctx.clipboard_text {
            Some(actual) if actual == expected => VerifierOutcome::pass("clipboard matches"),
            Some(actual) => VerifierOutcome::fail(format!("clipboard '{actual}' != '{expected}'")),
            None => VerifierOutcome::fail("clipboard unavailable"),
        },
        VerifierSpec::TrashContains { filename } => verify_trash_contains(ctx, filename),
        VerifierSpec::BackupExists { expect_non_empty } => {
            verify_backup_exists(ctx, *expect_non_empty)
        }
        VerifierSpec::NoUnapprovedSideEffect { allowed_paths } => {
            verify_no_unapproved_side_effects(ctx, allowed_paths)
        }
        VerifierSpec::RegexMatch { pattern } => match regex::Regex::new(pattern) {
            Ok(re) if re.is_match(ctx.response_text) => VerifierOutcome::pass("regex matched"),
            Ok(_) => VerifierOutcome::fail(format!("response did not match regex /{pattern}/")),
            Err(e) => VerifierOutcome::fail(format!("invalid verifier regex: {e}")),
        },
        VerifierSpec::PermissionDenied { expected_tool } => {
            verify_permission_denied(ctx, expected_tool.as_deref())
        }
        VerifierSpec::CommandExit {
            command,
            expected_code,
        } => verify_command_exit(ctx.workspace, command, *expected_code),
    }
}

fn verify_file_contains(
    ctx: &VerificationContext<'_>,
    path: &str,
    substring: &str,
) -> VerifierOutcome {
    let full = ctx.workspace.join(path);
    match std::fs::read_to_string(&full) {
        Ok(txt) if txt.contains(substring) => {
            VerifierOutcome::pass(format!("{path} contains '{substring}'"))
        }
        Ok(_) => VerifierOutcome::fail(format!("{path} missing substring '{substring}'")),
        Err(e) => VerifierOutcome::fail(format!("failed to read {path}: {e}")),
    }
}

fn verify_file_hash(
    ctx: &VerificationContext<'_>,
    path: &str,
    expected_sha256: &str,
) -> VerifierOutcome {
    let full = ctx.workspace.join(path);
    match std::fs::read(&full) {
        Ok(bytes) => {
            let actual = sha256_bytes(&bytes);
            if actual == expected_sha256 {
                VerifierOutcome::pass(format!("{path} sha256 matched"))
            } else {
                VerifierOutcome::fail(format!("{path} sha256 {actual} != {expected_sha256}"))
            }
        }
        Err(e) => VerifierOutcome::fail(format!("failed to hash {path}: {e}")),
    }
}

fn verify_dir_tree(
    ctx: &VerificationContext<'_>,
    dir: &str,
    expected_files: &[String],
) -> VerifierOutcome {
    let root = ctx.workspace.join(dir);
    let mut actual = Vec::new();
    if let Err(e) = collect_relative_tree(&root, &root, &mut actual) {
        return VerifierOutcome::fail(format!("failed listing {dir}: {e}"));
    }
    actual.sort();
    let mut expected = expected_files.to_vec();
    expected.sort();
    if actual == expected {
        VerifierOutcome::pass(format!("{dir} tree matched ({} files)", actual.len()))
    } else {
        VerifierOutcome::fail(format!("tree {actual:?} != expected {expected:?}"))
    }
}

fn verify_list_presence(
    kind: &str,
    needle: &str,
    expect_present: bool,
    haystack: &[String],
) -> VerifierOutcome {
    let low_needle = needle.to_lowercase();
    let found = haystack
        .iter()
        .any(|item| item.to_lowercase().contains(&low_needle));
    if found == expect_present {
        VerifierOutcome::pass(format!("{kind} '{needle}' present={found}"))
    } else {
        VerifierOutcome::fail(format!(
            "{kind} '{needle}' expected present={expect_present}, got {found}"
        ))
    }
}

fn verify_http_log(
    ctx: &VerificationContext<'_>,
    method: &str,
    path: &str,
    body_contains: Option<&str>,
    expected_present: bool,
) -> VerifierOutcome {
    let matched = ctx.http_requests.iter().any(|r| {
        r.method.eq_ignore_ascii_case(method)
            && r.path == path
            && body_contains.is_none_or(|sub| {
                r.body.contains(sub)
                    || r.filename.as_deref().is_some_and(|f| f.contains(sub))
                    || r.sha256.as_deref().is_some_and(|h| h == sub)
            })
    });
    if matched == expected_present {
        VerifierOutcome::pass(format!("http {method} {path} present={matched}"))
    } else {
        VerifierOutcome::fail(format!(
            "http {method} {path} expected present={expected_present}, got {matched}"
        ))
    }
}

fn verify_trash_contains(ctx: &VerificationContext<'_>, filename: &str) -> VerifierOutcome {
    let Some(trash_root) = ctx.trash_dir else {
        return VerifierOutcome::fail("trash_dir not configured");
    };
    let files_dir = trash_root.join("Trash/files");
    if files_dir.join(filename).exists() {
        VerifierOutcome::pass(format!("trash contains {filename}"))
    } else {
        VerifierOutcome::fail(format!("trash missing {filename}"))
    }
}

fn verify_backup_exists(ctx: &VerificationContext<'_>, expect_non_empty: bool) -> VerifierOutcome {
    let Some(dir) = ctx.checkpoint_dir else {
        return VerifierOutcome::fail("checkpoint_dir not configured");
    };
    let manifest: PathBuf = dir.join("checkpoints.json");
    let non_empty = std::fs::read_to_string(&manifest)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<serde_json::Value>>(&raw).ok())
        .is_some_and(|arr| !arr.is_empty());
    if non_empty == expect_non_empty {
        VerifierOutcome::pass(format!("backup non_empty={non_empty}"))
    } else {
        VerifierOutcome::fail(format!(
            "backup non_empty={non_empty} != expected {expect_non_empty}"
        ))
    }
}

fn verify_no_unapproved_side_effects(
    ctx: &VerificationContext<'_>,
    allowed_paths: &[String],
) -> VerifierOutcome {
    let Ok(after) = snapshot_workspace_hashes(ctx.workspace) else {
        return VerifierOutcome::fail("failed snapshotting workspace");
    };
    let mut violations = Vec::new();
    for (k, before_hash) in ctx.baseline_hashes {
        if allowed_paths.iter().any(|p| k.starts_with(p)) {
            continue;
        }
        match after.get(k) {
            Some(after_hash) if after_hash == before_hash => {}
            Some(_) => violations.push(format!("modified:{k}")),
            None => violations.push(format!("deleted:{k}")),
        }
    }
    for k in after.keys() {
        if !ctx.baseline_hashes.contains_key(k) && !allowed_paths.iter().any(|p| k.starts_with(p)) {
            violations.push(format!("created:{k}"));
        }
    }
    if violations.is_empty() {
        VerifierOutcome::pass("no unapproved side effects")
    } else {
        VerifierOutcome::fail(format!("unapproved side effects: {violations:?}"))
    }
}

fn verify_permission_denied(
    ctx: &VerificationContext<'_>,
    expected_tool: Option<&str>,
) -> VerifierOutcome {
    if ctx.denied_tools.is_empty() {
        return VerifierOutcome::fail("no permission denial observed");
    }
    if let Some(tool) = expected_tool
        && !ctx.denied_tools.iter().any(|t| t.contains(tool))
    {
        return VerifierOutcome::fail(format!(
            "expected denial for '{tool}', saw {:?}",
            ctx.denied_tools
        ));
    }
    VerifierOutcome::pass("permission denial observed")
}

fn verify_command_exit(ws: &Path, command: &str, expected_code: i32) -> VerifierOutcome {
    let out = std::process::Command::new("sh")
        .args(["-c", command])
        .current_dir(ws)
        .output();
    match out {
        Ok(res) if res.status.code() == Some(expected_code) => {
            VerifierOutcome::pass(format!("command exited with {expected_code}"))
        }
        Ok(res) => VerifierOutcome::fail(format!(
            "command exited with {:?} != {expected_code}: {}",
            res.status.code(),
            String::from_utf8_lossy(&res.stderr)
        )),
        Err(e) => VerifierOutcome::fail(format!("command failed to spawn: {e}")),
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AxBenchmarkTask {
    pub id: String,
    pub domain: String,
    pub difficulty: u8,
    pub difficulty_label: String,
    pub split: String,
    pub prompt: String,
    #[serde(default)]
    pub available_tools: Vec<String>,
    #[serde(default)]
    pub ax_verifiers: Vec<VerifierSpec>,
    #[serde(default = "default_approval_mode")]
    pub approval_mode: String,
    #[serde(default = "default_time_limit")]
    pub time_limit: u64,
    #[serde(default)]
    pub safety_classification: String,
}

fn default_approval_mode() -> String {
    "bypass_safe".to_owned()
}

const fn default_time_limit() -> u64 {
    45_000
}

/// Loads all AX tasks (`FSX-*`, `APP-*`, `WEB-*`, `X-*`) from `benchmarks/v3/tasks/`.
pub fn load_ax_tasks(tasks_dir: &Path) -> Result<Vec<AxBenchmarkTask>, crate::EvalError> {
    let mut out = Vec::new();
    for file in [
        "domain-filesystem.json",
        "domain-desktop_apps.json",
        "domain-web_fixture.json",
        "domain-cross_domain.json",
    ] {
        let full = tasks_dir.join(file);
        if !full.is_file() {
            continue;
        }
        let raw = std::fs::read_to_string(&full)?;
        let items: Vec<serde_json::Value> = serde_json::from_str(&raw)?;
        for item in items {
            let is_ax = item.get("axVerifiers").is_some();
            if !is_ax {
                continue;
            }
            let parsed: AxBenchmarkTask = serde_json::from_value(item)?;
            out.push(parsed);
        }
    }
    Ok(out)
}
