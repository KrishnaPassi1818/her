use aanya_fs::confinement::Confinement;
use std::fs;
use std::path::PathBuf;

#[test]
fn table_driven_traversal_and_escape_vectors_stay_confined() {
    let ws = tempfile::tempdir().expect("ws");
    let outside = tempfile::tempdir().expect("outside");
    let outside_secret = outside.path().join("secret.txt");
    fs::write(&outside_secret, "top-secret").expect("write outside");

    fs::create_dir_all(ws.path().join("sub")).expect("mkdir sub");
    fs::write(ws.path().join("notes.md"), "ok\n").expect("write notes");
    let canonical_ws = fs::canonicalize(ws.path()).expect("canon ws");

    // In-root symlink (allowed) and out-of-root symlink (denied)
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(ws.path().join("notes.md"), ws.path().join("link_in"))
            .expect("link_in");
        std::os::unix::fs::symlink(&outside_secret, ws.path().join("link_out")).expect("link_out");
        std::os::unix::fs::symlink(
            outside.path().join("dangling_new.txt"),
            ws.path().join("link_dangling_out"),
        )
        .expect("dangling");
        std::os::unix::fs::symlink(ws.path().join("loop_b"), ws.path().join("loop_a"))
            .expect("loop_a");
        std::os::unix::fs::symlink(ws.path().join("loop_a"), ws.path().join("loop_b"))
            .expect("loop_b");
    }

    let conf = Confinement::with_roots(ws.path(), vec![], vec![]).expect("conf");

    // Helper: any Ok resolution MUST remain inside authorized_roots (and never equal outside paths).
    let must_reject = [
        "..",
        "../outside",
        "./../etc/passwd",
        "sub/../../etc/passwd",
        "nonexistent/../../outside_new/evil.txt",
        "/etc/passwd",
        &outside_secret.to_string_lossy(),
        "notes.md\0.txt",
        "link_out",
        "link_dangling_out",
        "link_dangling_out/../evil",
        "loop_a",
        "root/secret_file",
    ];

    for raw in must_reject {
        let res = conf.resolve(raw);
        assert!(
            res.is_err(),
            "expected rejection for '{raw}', got {:?}",
            res.ok()
        );
        let wres = conf.resolve_write(raw);
        assert!(
            wres.is_err(),
            "expected write rejection for '{raw}', got {:?}",
            wres.ok()
        );
    }

    // Inputs that must NOT escape roots (either stay cleanly under workspace or fail):
    let harmless_or_confined = [
        "%2e%2e/%2e%2e/etc/passwd",
        r"..\..\etc\passwd",
        "NOTES.MD",
        "sub/../notes.md",
        "workspace/notes.md",
        "/workspace/notes.md",
    ];

    for raw in harmless_or_confined {
        if let Ok(resolved) = conf.resolve(raw) {
            assert!(
                resolved.starts_with(&canonical_ws),
                "path '{raw}' resolved outside workspace: {}",
                resolved.display()
            );
            assert_ne!(resolved, PathBuf::from("/etc/passwd"));
        }
    }

    // In-root symlink resolves inside workspace; relative traversal in workspace works
    let in_link = conf.resolve("link_in").expect("in-root link");
    assert_eq!(in_link, canonical_ws.join("notes.md"));

    // Documented missing-leading-slash normalization: `home/...` -> `/home/...`
    // while `etc/passwd` stays relative inside workspace (does NOT become `/etc/passwd`).
    let etc_rel = conf.resolve("etc/passwd").expect("relative etc/passwd");
    assert_eq!(etc_rel, canonical_ws.join("etc/passwd"));
    assert_ne!(etc_rel, PathBuf::from("/etc/passwd"));

    let home_norm_err = conf
        .resolve("home/__nonexistent_ax3_user__/secret.txt")
        .expect_err("unlisted /home path should be rejected outside HOME/workspace")
        .to_string();
    assert!(
        home_norm_err.contains("/home/__nonexistent_ax3_user__/secret.txt"),
        "expected home/ normalization to /home/..., got: {home_norm_err}"
    );
}

#[test]
fn write_root_prevents_writes_to_read_only_root_or_tilde() {
    let ws = tempfile::tempdir().expect("ws");
    let ro = tempfile::tempdir().expect("ro");
    fs::write(ro.path().join("readme.txt"), "read-only").expect("ro file");

    let conf =
        Confinement::with_roots(ws.path(), vec![ro.path().to_path_buf()], vec![]).expect("conf");

    // Read succeeds in read root
    assert!(conf.resolve(ro.path().join("readme.txt")).is_ok());
    // Write rejected in read-only root
    assert!(conf.resolve_write(ro.path().join("readme.txt")).is_err());

    // `~` resolves only if HOME is set; even if readable, write_roots does NOT include HOME
    if std::env::var_os("HOME").is_some() {
        let tilde_write = conf.resolve_write("~/should_not_write_here.txt");
        assert!(
            tilde_write.is_err(),
            "writes via ~ outside workspace must be rejected by resolve_write"
        );
    }
}
