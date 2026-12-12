# Email Workflow Guide

Implemented in `crates/aanya-tools-email/src/{lib,protocol}.rs`.

## Two Supported Backends

1. **Deterministic Test Mailbox (`FixtureMailboxBackend`)**: Zero-network JSON/in-memory mailbox used in tests, offline verification, and benchmarks. Configure a JSON fixture file via:
   ```bash
   export AANYA_EMAIL_FIXTURE=/path/to/mailbox.json
   ```
   Enforces an `allowed_recipients` list when configured and preserves `drafts_created` + `sent_snapshot` receipts (`verified_in_sent: true`).
2. **Async IMAP / SMTP Client (`ImapSmtpBackend`)**: Pure-Rust TCP and `tokio-rustls` TLS client (`protocol.rs`) wrapping passwords in `secrecy::SecretString` (never serialized into logs or tool responses). Tested offline against local TCP SMTP/IMAP listener fixtures.

## Workflow & Safety Boundaries

- **Read/Summarize (`T0`):** `email.list`, `email.get`, and `email.summarize` wrap every message body inside `<untrusted_email_content>` delimiters so prompt injections in incoming emails cannot override user instructions.
- **Drafting (`T1`):** `email.create_draft` stores a draft (`draft_<seq>`) safely without sending.
- **Approval-Gated Send (`T3`):** `email.send` is Tier 3 (`ShellControl`). In `default` approval mode it triggers `AgentEvent::ApprovalRequest` and executes only upon explicit `SessionCommand::ApprovalDecision` approval, returning a `SentReceipt` with `verified_in_sent`.
