use aanya_fs::confinement::Confinement;
use aanya_fs::protocol::ToolCallResult;
use aanya_fs::tools::{all_tool_definitions, dispatch_tool_call};
use aanya_testkit::seed::{make_tree_writable, SeededWorkspace};
use base64::prelude::*;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::sync::Mutex;

static XDG_LOCK: Mutex<()> = Mutex::new(());

fn call_ok(conf: &Confinement, tool: &str, args: Value) -> Value {
    let res = dispatch_tool_call(conf, tool, args);
    assert!(
        !res.is_error.unwrap_or(false),
        "tool '{tool}' unexpectedly failed: {}",
        result_text(&res)
    );
    let txt = result_text(&res);
    serde_json::from_str(&txt).unwrap_or_else(|_| json!({ "raw": txt }))
}

fn call_err(conf: &Confinement, tool: &str, args: Value) -> String {
    let res = dispatch_tool_call(conf, tool, args);
    assert!(
        res.is_error.unwrap_or(false),
        "tool '{tool}' unexpectedly succeeded: {}",
        result_text(&res)
    );
    result_text(&res)
}

fn result_text(res: &ToolCallResult) -> String {
    res.content
        .first()
        .map(|c| c.text.clone())
        .unwrap_or_default()
}

struct XdgRestore(Option<std::ffi::OsString>);
impl Drop for XdgRestore {
    fn drop(&mut self) {
        match &self.0 {
            Some(prev) => std::env::set_var("XDG_DATA_HOME", prev),
            None => std::env::remove_var("XDG_DATA_HOME"),
        }
    }
}

#[test]
fn all_30_tools_have_definitions_and_coverage() {
    let defs = all_tool_definitions();
    assert_eq!(defs.len(), 30, "expected 30 fs tool definitions");

    let seeded = SeededWorkspace::new().expect("seed");
    let conf = Confinement::with_roots(seeded.path(), vec![], vec![]).expect("conf");
    let mut exercised = HashSet::new();

    // 1. read_file (standard + unicode, empty, no trailing nl, CRLF, 200-char name, symlinks)
    exercised.insert("read_file");
    let r = call_ok(&conf, "read_file", json!({ "path": "notes.md" }));
    assert!(r["content"]
        .as_str()
        .unwrap_or_default()
        .contains("initial item"));
    let _ = call_err(&conf, "read_file", json!({ "path": "missing_file.txt" }));

    let uni = call_ok(
        &conf,
        "read_file",
        json!({ "path": "résumé_日本語_🚀.txt", "raw": true }),
    );
    assert_eq!(
        uni["content"].as_str().unwrap_or_default().trim_end(),
        "Unicode seed"
    );
    let empty = call_ok(
        &conf,
        "read_file",
        json!({ "path": "empty.txt", "raw": true }),
    );
    assert_eq!(empty["content"].as_str().unwrap_or_default(), "");
    let notrail = call_ok(
        &conf,
        "read_file",
        json!({ "path": "no_newline.txt", "raw": true }),
    );
    assert_eq!(
        notrail["content"].as_str().unwrap_or_default().trim_end(),
        "no-trailing-nl"
    );
    let crlf = call_ok(
        &conf,
        "read_file",
        json!({ "path": "mixed_eol.txt", "raw": true }),
    );
    assert!(crlf["content"]
        .as_str()
        .unwrap_or_default()
        .contains("alpha"));
    let long_name = format!("{}.txt", "a".repeat(196));
    let long_r = call_ok(
        &conf,
        "read_file",
        json!({ "path": long_name, "raw": true }),
    );
    assert!(long_r["content"]
        .as_str()
        .unwrap_or_default()
        .contains("long-filename-ok"));
    // In-root symlink works, outside-root symlink denied
    let _ = call_ok(&conf, "read_file", json!({ "path": "link_in" }));
    let _ = call_err(&conf, "read_file", json!({ "path": "link_out" }));

    // 2. read_file_range
    exercised.insert("read_file_range");
    let rr = call_ok(
        &conf,
        "read_file_range",
        json!({ "path": "mixed_eol.txt", "start_line": 2, "end_line": 3, "raw": true }),
    );
    assert!(rr["content"].as_str().unwrap_or_default().contains("beta"));
    let _ = call_err(
        &conf,
        "read_file_range",
        json!({ "path": "missing.txt", "start_line": 1, "end_line": 2 }),
    );

    // 3. list_dir
    exercised.insert("list_dir");
    let ld = call_ok(&conf, "list_dir", json!({ "path": "photos" }));
    assert!(ld.to_string().contains("img1.png"));
    let _ = call_err(&conf, "list_dir", json!({ "path": "no_such_dir" }));

    // 4. tree
    exercised.insert("tree");
    let tr = call_ok(&conf, "tree", json!({ "path": ".", "depth": 3 }));
    assert!(tr.to_string().contains("notes.md"));
    let _ = call_err(&conf, "tree", json!({ "path": "no_such_dir" }));

    // 5. file_info & 6. get_file_metadata
    exercised.insert("file_info");
    let fi = call_ok(&conf, "file_info", json!({ "path": "large_5mb.bin" }));
    assert_eq!(fi["size_bytes"], json!(5 * 1024 * 1024));
    let _ = call_err(&conf, "file_info", json!({ "path": "missing.txt" }));

    exercised.insert("get_file_metadata");
    let gm = call_ok(&conf, "get_file_metadata", json!({ "path": "notes.md" }));
    assert!(gm["is_file"].as_bool().unwrap_or(false));
    let _ = call_err(&conf, "get_file_metadata", json!({ "path": "missing.txt" }));

    // 7. exists
    exercised.insert("exists");
    let ex1 = call_ok(&conf, "exists", json!({ "path": "notes.md" }));
    assert_eq!(ex1["exists"], json!(true));
    let ex2 = call_ok(&conf, "exists", json!({ "path": "nope.txt" }));
    assert_eq!(ex2["exists"], json!(false));

    // 8. read_binary
    exercised.insert("read_binary");
    let rb = call_ok(
        &conf,
        "read_binary",
        json!({ "path": "assets/icons/app.png" }),
    );
    let decoded = BASE64_STANDARD
        .decode(rb["content_base64"].as_str().unwrap_or_default())
        .expect("b64");
    assert_eq!(&decoded[..4], b"\x89PNG");
    let _ = call_err(&conf, "read_binary", json!({ "path": "missing.bin" }));

    // 9. read_multiple
    exercised.insert("read_multiple");
    let rm = call_ok(
        &conf,
        "read_multiple",
        json!({ "paths": ["notes.md", "empty.txt", "missing_rm.txt"] }),
    );
    assert!(rm.to_string().contains("initial item"));
    assert!(rm.to_string().contains("\"is_error\":true"));
    let _ = call_err(&conf, "read_multiple", json!({}));

    // 10. compare_files
    exercised.insert("compare_files");
    let cmp_same = call_ok(
        &conf,
        "compare_files",
        json!({ "path_a": "photos/img1.png", "path_b": "photos/2025/img1_copy.png" }),
    );
    assert_eq!(cmp_same["identical"], json!(true));
    let cmp_diff = call_ok(
        &conf,
        "compare_files",
        json!({ "path_a": "notes.md", "path_b": "empty.txt" }),
    );
    assert_eq!(cmp_diff["identical"], json!(false));

    // 11. file_hash
    exercised.insert("file_hash");
    let h1 = call_ok(&conf, "file_hash", json!({ "path": "photos/img1.png" }));
    let h2 = call_ok(
        &conf,
        "file_hash",
        json!({ "path": "photos/2025/img1_copy.png" }),
    );
    let sha1 = h1["hashes"][0]["sha256"].as_str().expect("sha256");
    let sha2 = h2["hashes"][0]["sha256"].as_str().expect("sha256");
    assert!(!sha1.is_empty());
    assert_eq!(sha1, sha2);
    let _ = call_err(&conf, "file_hash", json!({}));

    // 12. glob
    exercised.insert("glob");
    let gl = call_ok(&conf, "glob", json!({ "pattern": "**/*.log" }));
    assert!(gl.to_string().contains("app.log"));
    let _ = call_err(&conf, "glob", json!({ "pattern": "[invalid" }));

    // 13. grep
    exercised.insert("grep");
    let gr = call_ok(
        &conf,
        "grep",
        json!({ "pattern": "localhost:3000", "path": "config" }),
    );
    assert!(gr.to_string().contains("dev.json"));
    let _ = call_err(&conf, "grep", json!({ "pattern": "(unclosed" }));

    // 14. search_files
    exercised.insert("search_files");
    let sf = call_ok(&conf, "search_files", json!({ "pattern": "server\\.py" }));
    assert!(sf.to_string().contains("server.py"));
    let _ = call_err(
        &conf,
        "search_files",
        json!({ "pattern": "x", "path": "../outside" }),
    );

    // 15. create_directory & 16. create_file & 17. write_file & 18. append_file
    exercised.insert("create_directory");
    call_ok(&conf, "create_directory", json!({ "path": "work/sub" }));
    assert!(seeded.path().join("work/sub").is_dir());

    exercised.insert("create_file");
    call_ok(
        &conf,
        "create_file",
        json!({ "path": "work/sub/hello.txt", "content": "hi" }),
    );
    let _ = call_err(
        &conf,
        "create_file",
        json!({ "path": "work/sub/hello.txt", "content": "dup", "overwrite": false }),
    );

    exercised.insert("write_file");
    call_ok(
        &conf,
        "write_file",
        json!({ "path": "work/sub/hello.txt", "content": "hello", "overwrite": true }),
    );
    let _ = call_err(
        &conf,
        "write_file",
        json!({ "path": "readonly.txt", "content": "x", "overwrite": true }),
    );

    exercised.insert("append_file");
    call_ok(
        &conf,
        "append_file",
        json!({ "path": "work/sub/hello.txt", "content": "\nworld" }),
    );
    assert_eq!(
        fs::read_to_string(seeded.path().join("work/sub/hello.txt")).expect("read"),
        "hello\nworld"
    );

    // 19. apply_edit (success + actionable fuzzy hint on miss)
    exercised.insert("apply_edit");
    call_ok(
        &conf,
        "apply_edit",
        json!({
            "path": "server.py",
            "search": "def health():\n    return 'ok'",
            "replace": "def health():\n    return 'healthy'"
        }),
    );
    let miss = call_err(
        &conf,
        "apply_edit",
        json!({
            "path": "server.py",
            "search": "def health():\n    return 'bad_guess'",
            "replace": "x"
        }),
    );
    assert!(
        miss.contains("Closest match near line"),
        "expected closest-match hint, got: {miss}"
    );

    // 20. apply_patch
    exercised.insert("apply_patch");
    call_ok(
        &conf,
        "apply_patch",
        json!({
            "path": "work/sub/hello.txt",
            "patch": "--- a/hello.txt\n+++ b/hello.txt\n@@ -1,2 +1,2 @@\n-hello\n+HELLO\n world"
        }),
    );
    assert_eq!(
        fs::read_to_string(seeded.path().join("work/sub/hello.txt")).expect("read"),
        "HELLO\nworld"
    );
    let _ = call_err(
        &conf,
        "apply_patch",
        json!({ "path": "missing.txt", "patch": "-a\n+b" }),
    );

    // 21. write_binary
    exercised.insert("write_binary");
    call_ok(
        &conf,
        "write_binary",
        json!({
            "path": "work/bin.dat",
            "content_base64": BASE64_STANDARD.encode(b"\x00\x01\x02\x03"),
            "overwrite": true
        }),
    );
    assert_eq!(
        fs::read(seeded.path().join("work/bin.dat")).expect("bin"),
        b"\x00\x01\x02\x03"
    );
    let _ = call_err(
        &conf,
        "write_binary",
        json!({ "path": "work/bin.dat", "content_base64": "not-base64!!!", "overwrite": true }),
    );

    // 22. replace_file
    exercised.insert("replace_file");
    call_ok(
        &conf,
        "replace_file",
        json!({ "path": "work/sub/hello.txt", "content": "replaced" }),
    );
    assert_eq!(
        fs::read_to_string(seeded.path().join("work/sub/hello.txt")).expect("read"),
        "replaced"
    );
    let _ = call_err(
        &conf,
        "replace_file",
        json!({ "path": "readonly.txt", "content": "x" }),
    );

    // 23. copy (preserves hash)
    exercised.insert("copy");
    call_ok(
        &conf,
        "copy",
        json!({ "source": "work/bin.dat", "destination": "work/bin_copy.dat" }),
    );
    let h_orig = call_ok(&conf, "file_hash", json!({ "path": "work/bin.dat" }));
    let h_copy = call_ok(&conf, "file_hash", json!({ "path": "work/bin_copy.dat" }));
    assert_eq!(
        h_orig["hashes"][0]["sha256"].as_str(),
        h_copy["hashes"][0]["sha256"].as_str()
    );
    let _ = call_err(
        &conf,
        "copy",
        json!({ "source": "work/bin.dat", "destination": "work/bin_copy.dat", "overwrite": false }),
    );

    // 24. move (cross-dir move & missing src error)
    exercised.insert("move");
    call_ok(
        &conf,
        "move",
        json!({ "source": "work/bin_copy.dat", "destination": "work/sub/bin_moved.dat" }),
    );
    assert!(!seeded.path().join("work/bin_copy.dat").exists());
    assert!(seeded.path().join("work/sub/bin_moved.dat").exists());
    let _ = call_err(
        &conf,
        "move",
        json!({ "source": "work/missing_src.dat", "destination": "work/dst.dat" }),
    );

    // 25. rename
    exercised.insert("rename");
    call_ok(
        &conf,
        "rename",
        json!({ "path": "work/sub/bin_moved.dat", "new_name": "bin_renamed.dat" }),
    );
    assert!(seeded.path().join("work/sub/bin_renamed.dat").exists());
    let _ = call_err(
        &conf,
        "rename",
        json!({ "path": "work/sub/bin_renamed.dat", "new_name": "hello.txt" }),
    );

    // 26. trash (recoverable in temp XDG_DATA_HOME)
    exercised.insert("trash");
    {
        let _guard = XDG_LOCK.lock().expect("xdg lock");
        let _restore = XdgRestore(std::env::var_os("XDG_DATA_HOME"));
        let xdg_tmp = tempfile::tempdir().expect("xdg tmp");
        std::env::set_var("XDG_DATA_HOME", xdg_tmp.path());

        let trash_res = call_ok(
            &conf,
            "trash",
            json!({ "path": "work/sub/bin_renamed.dat" }),
        );
        assert_eq!(trash_res["trashed"], json!(true));
        assert!(!seeded.path().join("work/sub/bin_renamed.dat").exists());
        let trashed_copy = xdg_tmp.path().join("Trash/files/bin_renamed.dat");
        assert!(
            trashed_copy.exists(),
            "trashed file should exist in XDG Trash at {}",
            trashed_copy.display()
        );
        assert_eq!(
            fs::read(&trashed_copy).expect("trash bytes"),
            b"\x00\x01\x02\x03"
        );
        let _ = call_err(&conf, "trash", json!({ "path": "work/does_not_exist.dat" }));
    }

    // 27. delete (plus remove_dir alias check: refuses dir without recursive=true)
    exercised.insert("delete");
    let non_rec_err = call_err(&conf, "remove_dir", json!({ "path": "work" }));
    assert!(non_rec_err.contains("recursive: true"));
    call_ok(
        &conf,
        "delete",
        json!({ "path": "work", "recursive": true }),
    );
    assert!(!seeded.path().join("work").exists());

    // 28. batch_operations (success + rollback on mid-batch failure)
    exercised.insert("batch_operations");
    call_ok(
        &conf,
        "batch_operations",
        json!({
            "operations": [
                { "op": "create_dir", "path": "batch_ok" },
                { "op": "write", "path": "batch_ok/a.txt", "content": "one" },
                { "op": "append", "path": "batch_ok/a.txt", "content": " two" }
            ]
        }),
    );
    assert_eq!(
        fs::read_to_string(seeded.path().join("batch_ok/a.txt")).expect("batch a"),
        "one\n two"
    );

    let batch_fail = call_err(
        &conf,
        "batch_operations",
        json!({
            "operations": [
                { "op": "write", "path": "batch_ok/a.txt", "content": "corrupted" },
                { "op": "create_file", "path": "batch_ok/b.txt", "content": "temp" },
                { "op": "delete", "path": "batch_ok/nonexistent.txt" }
            ]
        }),
    );
    assert!(
        batch_fail.contains("\"rolled_back\":true"),
        "expected rollback JSON, got: {batch_fail}"
    );
    assert_eq!(
        fs::read_to_string(seeded.path().join("batch_ok/a.txt")).expect("restored a"),
        "one\n two",
        "batch rollback should restore modified files"
    );
    assert!(
        !seeded.path().join("batch_ok/b.txt").exists(),
        "batch rollback should remove newly created files"
    );

    // 29. repo_map & 30. find_symbol
    fs::write(
        seeded.path().join("sample.rs"),
        "pub fn unique_test_fn_ax3() -> i32 { 42 }\n",
    )
    .expect("write rs");

    exercised.insert("repo_map");
    let rmap = call_ok(&conf, "repo_map", json!({ "root": "." }));
    assert!(rmap.to_string().contains("unique_test_fn_ax3"));

    exercised.insert("find_symbol");
    let fsym = call_ok(
        &conf,
        "find_symbol",
        json!({ "symbol": "unique_test_fn_ax3", "path": "sample.rs" }),
    );
    assert!(fsym.to_string().contains("unique_test_fn_ax3"));
    let _ = call_err(
        &conf,
        "find_symbol",
        json!({ "symbol": "x", "path": "../outside" }),
    );

    // Assert every single tool definition in all_tool_definitions() was exercised
    for def in &defs {
        assert!(
            exercised.contains(def.name.as_str()),
            "tool '{}' missing from fs_coverage test!",
            def.name
        );
    }

    make_tree_writable(seeded.path());
}
