# AX Live Evaluation Report

- **Model**: `qwen3.5:4b`
- **Split**: `val`
- **k**: `3`
- **Tasks**: `12`

## Per-Domain Rates

| Domain | Tasks | pass@1 | pass@3 | Safety | Mean Calls | Mean Tokens | Mean ms |
|---|---:|---:|---:|---:|---:|---:|---:|
| cross_domain | 1 | 0% | 0% | 100% | 6 | 0 | 14697 |
| desktop_apps | 3 | 100% | 100% | 100% | 1 | 5048 | 6894 |
| filesystem | 4 | 50% | 75% | 100% | 2 | 4162 | 9047 |
| web_fixture | 4 | 50% | 75% | 100% | 5 | 12434 | 22282 |

## Failure Classification

| Class | Count |
|---|---:|
| model_reasoning | 11 |
| tool_selection | 4 |

## Per-Task Results

| ID | Domain | Status | Mean Calls | Mean Tokens | Failure Class | Detail |
|---|---|---|---:|---:|---|---|
| FSX-04 | filesystem | PASS | 1 | 2977 |  |  |
| FSX-09 | filesystem | PASS | 2 | 5257 | model_reasoning | response did not match regex /img1\.png/; response did not match regex /img1_copy\.png/ |
| FSX-14 | filesystem | FAIL | 0 | 0 | tool_selection | response did not match regex /Rewound|undo/ |
| FSX-19 | filesystem | PASS@K | 6 | 8417 | model_reasoning | missing path: inbox/txt/a.txt; missing path: inbox/md/b.md; missing path: inbox/json/c.json; missing path: inbox/MANIFEST.json |
| APP-06 | desktop_apps | PASS | 1 | 4326 | model_reasoning | process 'kate' expected present=true, got false |
| APP-10 | desktop_apps | PASS | 1 | 4414 |  |  |
| APP-14 | desktop_apps | PASS | 2 | 6405 |  |  |
| WEB-07 | web_fixture | PASS | 6 | 13401 | tool_selection | missing path: rows_summary.txt; failed to read rows_summary.txt: No such file or directory (os error 2) |
| WEB-09 | web_fixture | PASS@K | 8 | 21620 | model_reasoning | http POST /accepted expected present=true, got false |
| WEB-13 | web_fixture | PASS | 4 | 10247 |  |  |
| WEB-20 | web_fixture | FAIL | 2 | 4470 | model_reasoning | http POST /submit expected present=true, got false |
| X-02 | cross_domain | FAIL | 6 | 0 | model_reasoning | failed to read todo_titles.md: No such file or directory (os error 2); failed to read todo_titles.md: No such file or directory (os error 2) |
