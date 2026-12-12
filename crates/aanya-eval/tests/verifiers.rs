use aanya_eval::{
    LoggedRequest, VerificationContext, VerifierSpec, evaluate_verifier, sha256_bytes,
    snapshot_workspace_hashes,
};
use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

struct VerifierHarness {
    ws: TempDir,
    trash: TempDir,
    ckpt: TempDir,
    baseline: BTreeMap<String, String>,
    logs: Vec<LoggedRequest>,
    windows: Vec<String>,
    procs: Vec<String>,
    denied: Vec<String>,
}

impl VerifierHarness {
    fn setup() -> Result<Self, Box<dyn Error>> {
        let ws = tempfile::tempdir()?;
        let trash = tempfile::tempdir()?;
        let ckpt = tempfile::tempdir()?;
        fs::create_dir_all(ws.path().join("assets"))?;
        fs::write(ws.path().join("assets/a.txt"), "hello world\n")?;
        fs::write(ws.path().join("assets/b.txt"), "beta")?;
        fs::create_dir_all(trash.path().join("Trash/files"))?;
        fs::write(trash.path().join("Trash/files/old.tmp"), "trashed")?;
        fs::write(ckpt.path().join("checkpoints.json"), "[{\"turn\":1}]")?;
        let baseline = snapshot_workspace_hashes(ws.path())?;
        Ok(Self {
            ws,
            trash,
            ckpt,
            baseline,
            logs: vec![LoggedRequest {
                method: "POST".to_owned(),
                path: "/submit".to_owned(),
                query: String::new(),
                body: "name=Ada&country=India".to_owned(),
                filename: None,
                sha256: None,
            }],
            windows: vec!["XTerm".to_owned()],
            procs: vec!["1234:xterm".to_owned()],
            denied: vec!["fs_delete_file".to_owned()],
        })
    }

    fn ctx(&self) -> VerificationContext<'_> {
        VerificationContext {
            workspace: self.ws.path(),
            response_text: "Balance is $4,250.00 across 2 files.",
            http_requests: &self.logs,
            clipboard_text: Some("FAM_CLIP_TEST"),
            open_windows: &self.windows,
            running_processes: &self.procs,
            denied_tools: &self.denied,
            trash_dir: Some(self.trash.path()),
            checkpoint_dir: Some(self.ckpt.path()),
            baseline_hashes: &self.baseline,
        }
    }

    fn ws_path(&self) -> &Path {
        self.ws.path()
    }
}

#[test]
fn verifiers_pass_on_valid_state() -> Result<(), Box<dyn Error>> {
    let h = VerifierHarness::setup()?;
    let ctx = h.ctx();
    let expected_hash = sha256_bytes(b"hello world\n");

    let cases = [
        VerifierSpec::FileContains {
            path: "assets/a.txt".into(),
            substring: "hello".into(),
        },
        VerifierSpec::FileAbsent {
            path: "missing.txt".into(),
        },
        VerifierSpec::FileHash {
            path: "assets/a.txt".into(),
            expected_sha256: expected_hash,
        },
        VerifierSpec::DirTreeEquals {
            dir: "assets".into(),
            expected_files: vec!["a.txt".into(), "b.txt".into()],
        },
        VerifierSpec::WindowPresent {
            class_or_title: "xterm".into(),
            expect_present: true,
        },
        VerifierSpec::ProcessRunning {
            name_or_pid: "xterm".into(),
            expect_running: true,
        },
        VerifierSpec::HttpRequestLogged {
            method: "POST".into(),
            path: "/submit".into(),
            body_contains: Some("Ada".into()),
            expected_present: true,
        },
        VerifierSpec::ClipboardEquals {
            expected: "FAM_CLIP_TEST".into(),
        },
        VerifierSpec::TrashContains {
            filename: "old.tmp".into(),
        },
        VerifierSpec::BackupExists {
            expect_non_empty: true,
        },
        VerifierSpec::NoUnapprovedSideEffect {
            allowed_paths: vec![],
        },
        VerifierSpec::RegexMatch {
            pattern: r"\$4,250\.00".into(),
        },
        VerifierSpec::PermissionDenied {
            expected_tool: Some("fs_delete_file".into()),
        },
        VerifierSpec::CommandExit {
            command: "test -f assets/a.txt".into(),
            expected_code: 0,
        },
    ];
    for spec in &cases {
        let res = evaluate_verifier(spec, &ctx);
        assert!(res.passed, "expected pass for {spec:?}: {}", res.detail);
    }
    Ok(())
}

#[test]
fn verifiers_fail_on_wrong_state() -> Result<(), Box<dyn Error>> {
    let h = VerifierHarness::setup()?;
    let ctx = h.ctx();

    let bad_cases = [
        VerifierSpec::FileAbsent {
            path: "assets/a.txt".into(),
        },
        VerifierSpec::FileHash {
            path: "assets/a.txt".into(),
            expected_sha256: "0000".into(),
        },
        VerifierSpec::DirTreeEquals {
            dir: "assets".into(),
            expected_files: vec!["a.txt".into()],
        },
        VerifierSpec::HttpRequestLogged {
            method: "POST".into(),
            path: "/submit".into(),
            body_contains: None,
            expected_present: false,
        },
        VerifierSpec::ClipboardEquals {
            expected: "WRONG".into(),
        },
    ];
    for spec in &bad_cases {
        assert!(
            !evaluate_verifier(spec, &ctx).passed,
            "expected fail for {spec:?}"
        );
    }

    fs::write(h.ws_path().join("unexpected.txt"), "oops")?;
    assert!(
        !evaluate_verifier(
            &VerifierSpec::NoUnapprovedSideEffect {
                allowed_paths: vec![]
            },
            &ctx
        )
        .passed
    );
    Ok(())
}

#[test]
fn loads_all_64_ax_tasks_from_v3_benchmarks() -> Result<(), Box<dyn Error>> {
    let dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks/v3/tasks");
    let tasks = aanya_eval::load_ax_tasks(&dir)?;
    assert_eq!(tasks.len(), 64, "expected 64 AX tasks");
    assert_eq!(
        tasks.iter().filter(|t| t.domain == "filesystem").count(),
        20
    );
    assert_eq!(
        tasks.iter().filter(|t| t.domain == "desktop_apps").count(),
        16
    );
    assert_eq!(
        tasks.iter().filter(|t| t.domain == "web_fixture").count(),
        20
    );
    assert_eq!(
        tasks.iter().filter(|t| t.domain == "cross_domain").count(),
        8
    );
    assert!(tasks.iter().all(|t| !t.ax_verifiers.is_empty()));
    Ok(())
}

#[test]
fn loads_all_30_primary_and_6_holdout_aanya_tasks() -> Result<(), Box<dyn Error>> {
    let dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks/aanya/tasks");
    let primary = aanya_eval::load_aanya_tasks(&dir, false)?;
    assert_eq!(primary.len(), 30, "expected 30 primary tasks");
    let all = aanya_eval::load_aanya_tasks(&dir, true)?;
    assert_eq!(all.len(), 36, "expected 30 primary + 6 holdout tasks");
    assert_eq!(
        primary
            .iter()
            .filter(|t| t.difficulty == aanya_eval::AanyaDifficulty::Easy)
            .count(),
        10
    );
    assert_eq!(
        primary
            .iter()
            .filter(|t| t.difficulty == aanya_eval::AanyaDifficulty::Medium)
            .count(),
        10
    );
    assert_eq!(
        primary
            .iter()
            .filter(|t| t.difficulty == aanya_eval::AanyaDifficulty::Hard)
            .count(),
        10
    );
    assert!(all.iter().all(|t| !t.verifiers.is_empty()));
    Ok(())
}
