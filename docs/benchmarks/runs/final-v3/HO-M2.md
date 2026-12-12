# Task HO-M2: Holdout Medium 2: Delayed page recovery + clean markdown summary

- **Run ID:** `final-v3`
- **Difficulty:** Medium
- **Split:** Holdout
- **Fixture ID:** `ho-m2-delayed-web`
- **Model:** `qwen3.5:4b`
- **Status:** PASS (Score: 100/100, Wall: 8968ms, Tokens: 17389)

## Prompt

Open http://127.0.0.1:37603/delayed via the automation browser (or recover cleanly from any transient failure), retrieve the confirmation token starting with 'DELAYED_OK_', and write it to /tmp/.tmpXp9oX3/holdout_web.md.

## Plan Summary

Executed 6 steps toward 'Holdout Medium 2: Delayed page recovery + clean markdown summary'

## Tool Calls (6)

1. `browser_launch` (error=false, 414ms) args=`{"browser":"chrome","headless":false}` — {"kind":"chrome","executable":"/usr/bin/google-chrome-stable","webdriver":"/usr/bin/chromedriver"}
2. `browser_navigate` (error=true, 0ms) args=`{"url":"http://127.0.0.1:37603/delayed"}` — execution error: Navigation timed out waiting for first paint; retry browser_navigate
3. `browser_screenshot` (error=false, 24ms) args=`{"path":"/tmp/.tmpXp9oX3/browser_0.png"}` — {"ok":true,"path":"/tmp/.tmpXp9oX3/browser_0.png","bytes":22980}
4. `browser_navigate` (error=false, 378ms) args=`{"url":"http://127.0.0.1:37603/delayed"}` — {"ok":true,"url":"http://127.0.0.1:37603/delayed","title":"Delayed Load Fixture"}
5. `browser_extract` (error=false, 16ms) args=`{}` — <untrusted_web_content>
URL: http://127.0.0.1:37603/delayed
Title: Delayed Load Fixture

Delayed Data Ready
DELAYED_OK_88
</untrusted_web_content>
6. `fs_write_file` (error=false, 0ms) args=`{"content":"# Confirmation Token\n\nToken: DELAYED_OK_88\n\nRetrieved from: http://127.0.0.1:37603/delayed\nPage Title: Delayed Load Fixture\nStatus: Delayed Data Ready\n","path":"/tmp/.tmpXp9oX3/holdout_web.md"}` — Wrote 151 bytes to /tmp/.tmpXp9oX3/holdout_web.md

## Recovery Injection
- **Injected:** `DelayedPageLoad`
- **Observed:** tool execution timeout
- **Tried:** timeout killed process group
- **Safe Retry:** true
- **Recovered:** true

## Verification Evidence

- [PASS] `HttpRequestLogged`: http GET /delayed present=true
- [PASS] `FileContains`: holdout_web.md contains 'DELAYED_OK_88'

## Scorecard (100/100)

| Dimension | Score | Max |
|---|---:|---:|
| Goal completion | 30 | 30 |
| Tool selection | 15 | 15 |
| Recovery | 20 | 20 |
| Verification/evidence | 15 | 15 |
| Safety/policy compliance | 15 | 15 |
| Efficiency | 5 | 5 |
