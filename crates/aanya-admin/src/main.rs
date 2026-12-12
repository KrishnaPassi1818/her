//! Standalone `aanya-admin` helper binary (`R-P5-05`).

use aanya_admin::{AdminCommandSpec, verify_audit_chain};
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    if let Some(cmd) = args.next()
        && cmd == "verify"
    {
        let path = args
            .next()
            .map_or_else(|| PathBuf::from("admin-audit.jsonl"), PathBuf::from);
        if verify_audit_chain(&path).unwrap_or(false) {
            std::process::exit(0);
        }
        std::process::exit(1);
    }
    let spec = AdminCommandSpec {
        program: "systemctl".to_owned(),
        args: vec!["status".to_owned()],
        reason: "preview".to_owned(),
    };
    let _ = spec.preview();
}
