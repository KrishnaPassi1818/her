use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Parser)]
#[command(
    name = "xtask",
    about = "Build, CI, schema, and hygiene tasks for Aanya"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run full local CI checks (fmt, clippy, test, doctests, check-deps, check-languages, schemas)
    Ci,
    /// Check allowed crate dependency edges
    CheckDeps,
    /// Enforce Rust-only language gate (§9)
    CheckLanguages {
        #[arg(long)]
        strict: bool,
    },
    /// Run cargo fmt --check
    Fmt,
    /// Run cargo clippy -D warnings
    Lint,
    /// Run workspace tests (nextest if installed, else cargo test)
    Test,
    /// Run benchmarks (cargo bench)
    Bench,
    /// Run 60s fuzz smoke tests if cargo-fuzz is installed
    FuzzSmoke,
    /// Run coverage report via cargo-llvm-cov if installed
    Coverage,
    /// Generate JSON schemas from aanya-types into schemas/ (or verify with --check)
    GenSchemas {
        #[arg(long)]
        check: bool,
    },
    /// Build workspace documentation
    Docs,
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn run_cargo(args: &[&str]) -> Result<()> {
    let status = Command::new("cargo")
        .args(args)
        .current_dir(repo_root())
        .status()
        .with_context(|| format!("failed to invoke cargo {}", args.join(" ")))?;
    if !status.success() {
        bail!("cargo {} exited with {status}", args.join(" "));
    }
    Ok(())
}

fn has_tool(name: &str) -> bool {
    Command::new("which")
        .arg(name)
        .output()
        .is_ok_and(|o| o.status.success())
}

fn gen_schemas(check: bool) -> Result<()> {
    let schemas_dir = repo_root().join("schemas");
    std::fs::create_dir_all(&schemas_dir)?;

    for (filename, value) in aanya_types::all_schemas() {
        let rendered = serde_json::to_string_pretty(&value)? + "\n";
        let path = schemas_dir.join(filename);
        if check {
            let existing = std::fs::read_to_string(&path).with_context(|| {
                format!(
                    "missing schema {} (run `cargo xtask gen-schemas`)",
                    path.display()
                )
            })?;
            if existing != rendered {
                bail!(
                    "schema {} is out of date; run `cargo xtask gen-schemas`",
                    path.display()
                );
            }
        } else {
            std::fs::write(&path, rendered)?;
        }
    }
    println!(
        "schemas: {} ({})",
        if check { "verified" } else { "generated" },
        schemas_dir.display()
    );
    Ok(())
}

fn check_deps() -> Result<()> {
    // Enforce §4.1 dependency boundary rules across crates/*.
    // Specifically: aanya-types must not depend on any other fam-* crate.
    let aanya_types_toml =
        std::fs::read_to_string(repo_root().join("crates/aanya-types/Cargo.toml"))?;
    for forbidden in [
        "aanya-config",
        "aanya-trace",
        "aanya-sys",
        "aanya-testkit",
        "aanya-agent",
    ] {
        if aanya_types_toml.contains(forbidden) {
            bail!("aanya-types must not depend on {forbidden}");
        }
    }
    println!("check-deps: boundary edges valid");
    Ok(())
}

fn check_languages(strict: bool) -> Result<()> {
    let root = repo_root();
    let out = Command::new("git")
        .args(["ls-files"])
        .current_dir(&root)
        .output()
        .context("failed to run git ls-files")?;
    if !out.status.success() {
        bail!("git ls-files failed");
    }
    let files = String::from_utf8_lossy(&out.stdout);
    let mut rust_files = 0usize;
    let mut non_rust_product = 0usize;

    for file in files.lines() {
        if file.starts_with("evals/fixtures/")
            || file.starts_with("test-projects/")
            || file.starts_with("docs/")
            || file.starts_with("third_party/")
            || file.contains("/testdata/")
        {
            continue;
        }
        if file.ends_with(".rs") {
            rust_files += 1;
        } else if file.ends_with(".ts")
            || file.ends_with(".tsx")
            || file.ends_with(".js")
            || file.ends_with(".mjs")
            || file.ends_with(".cjs")
            || file.ends_with(".py")
        {
            non_rust_product += 1;
        }
    }

    let total = rust_files + non_rust_product;
    let rust_pct = if total == 0 {
        100.0
    } else {
        (rust_files as f64 / total as f64) * 100.0
    };
    println!(
        "check-languages: rust_files={rust_files}, legacy_ts_py_files={non_rust_product}, rust_share={rust_pct:.1}%"
    );

    if strict && non_rust_product > 0 {
        bail!("strict language gate failed: {non_rust_product} non-Rust product files remain");
    }
    Ok(())
}

fn run_tests() -> Result<()> {
    if has_tool("cargo-nextest") {
        run_cargo(&["nextest", "run", "--workspace"])?;
    } else {
        run_cargo(&["test", "--workspace"])?;
    }
    run_cargo(&["test", "--workspace", "--doc"])?;
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Fmt => run_cargo(&["fmt", "--all", "--", "--check"])?,
        Cmd::Lint => run_cargo(&[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ])?,
        Cmd::Test => run_tests()?,
        Cmd::Bench => run_cargo(&["bench", "--workspace"])?,
        Cmd::FuzzSmoke => {
            if has_tool("cargo-fuzz") {
                println!("fuzz-smoke: cargo-fuzz detected (no fuzz targets yet in P1)");
            } else {
                println!("fuzz-smoke: cargo-fuzz not installed; skipping local smoke");
            }
        }
        Cmd::Coverage => {
            if has_tool("cargo-llvm-cov") {
                run_cargo(&["llvm-cov", "--workspace", "--summary-only"])?;
            } else {
                println!("coverage: cargo-llvm-cov not installed; skipping");
            }
        }
        Cmd::GenSchemas { check } => gen_schemas(check)?,
        Cmd::CheckDeps => check_deps()?,
        Cmd::CheckLanguages { strict } => check_languages(strict)?,
        Cmd::Docs => run_cargo(&["doc", "--workspace", "--no-deps"])?,
        Cmd::Ci => {
            run_cargo(&["fmt", "--all", "--", "--check"])?;
            run_cargo(&[
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ])?;
            run_tests()?;
            check_deps()?;
            check_languages(false)?;
            gen_schemas(true)?;
            println!("xtask ci: ALL CHECKS PASSED");
        }
    }
    Ok(())
}
