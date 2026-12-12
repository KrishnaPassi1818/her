# Browser Automation (`thirtyfour` WebDriver)

Implemented in `crates/aanya-browser/src/{webdriver,tools}.rs`.

## Overview

Aanya automates real Chromium-family browsers (`chrome`, `chromium`, `brave`) using `thirtyfour = "0.38"` WebDriver over local ephemeral ports (`127.0.0.1`). Check driver readiness anytime:

```bash
aanya doctor
```

On startup, no browser is launched until a task invokes `browser.launch`.

## Isolation & Security Controls

- **Isolated Profile:** Every `browser.launch` allocates an ephemeral `TempDir` `--user-data-dir` cleanly separate from your personal browser profile, cookies, and saved passwords.
- **Scheme Guard:** `browser.navigate` and `browser.download` accept only `http://` and `https://` URLs (`file://`, `chrome://`, `javascript:` rejected).
- **Safe Output Paths:** `browser.screenshot` and `browser.download` confine destination paths to the active workspace via `SafePath::parse_in_root`.
- **Blocked Executables:** `browser.download` blocks dangerous extensions (`.sh`, `.exe`, `.bat`, `.deb`, `.rpm`, `.AppImage`, `.msi`, etc.).
- **Prompt Injection Wrapping:** `browser.extract` and `browser.search` truncate output (`MAX_BROWSER_OUTPUT_CHARS`) and wrap page text in `<untrusted_web_content>` delimiters.
- **Timeout & Cancellation:** Screenshot capture is bounded (`6s` timeout) cleanly, stale DOM element clicks retry automatically (`click_with_retry`), and dropping/shutting down `BrowserSessionManager` terminates the managed `chromedriver` process.

## Workflow Example

```text
browser.detect -> browser.launch(headless=true) -> browser.navigate -> browser.search / browser.extract / browser.click / browser.type -> browser.screenshot
```
