# Failure Analysis (`release-v5`)

- **HO-H2** (Hard, Holdout): root=`agent_error: HTTP 500 Internal Server Error: {"error":"XML syntax error on line 3: element \u003cfunction\u003e closed by \u003c/parameter\u003e"}` — FileContains: failed to read health.txt: No such file or directory (os error 2); ApprovalEventObserved: missing approval event (email_send, approved=true); saw []; EmailSentCountEquals: sent count 0 != 1; EmailSentToContains: recipient 'monitor@example.test' not found in []
