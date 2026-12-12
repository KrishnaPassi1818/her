# Adding a Tool to Aanya

Follow this checklist whenever adding a new tool so policy coverage, retrieval, and validation stay consistent:

1. **Implement `aanya_tools::Tool`** in the domain crate (`crates/aanya-tools-*`):
   - Define static `ToolSpec` with canonical dotted `name` (e.g. `my_domain.action`) and model alias (`my_domain_action`).
   - Provide an accurate JSON Schema (`input_schema`) with explicit `properties` and `required` fields.
   - Confine any workspace path argument using `SafePath::parse_in_root(self.root.root_path(), raw)` rather than raw `PathBuf::join`.
   - Wrap any untrusted external output using domain delimiters (`<untrusted_web_content>` or `<untrusted_email_content>`).
   - Return typed `ToolError` variants (`Validation`, `PermissionDenied`, `Execution`, `Timeout`, `Cancelled`).
2. **Assign an Explicit Policy Tier** in `config/policy.toml` under `[policy.toolTierOverrides]` (`0`..`4`).
   - `crates/aanya-cli/tests/policy_coverage.rs` (`l2_every_registered_and_server_tool_has_explicit_policy_tier`) fails CI if any registered tool lacks an explicit policy tier.
3. **Register the Tool** in `build_tool_registry` (`crates/aanya-cli/src/main.rs`) and, if benchmark-visible, in `build_task_registry` (`crates/aanya-cli/src/bench_aanya.rs`).
4. **Update Retrieval Hints** (if domain-specific) in `active_tool_aliases_for_query` inside `crates/aanya-agent/src/lib.rs`.
5. **Write Tests** covering validation errors, confined paths/escapes, happy path, and cancellation (`cargo test`, `cargo clippy --workspace --all-targets -- -D warnings`, and `policy_coverage`).
