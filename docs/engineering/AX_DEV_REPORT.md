# AX Live Evaluation Report

- **Model**: `qwen3.5:4b`
- **Split**: `dev`
- **k**: `3`
- **Tasks**: `39`

## Per-Domain Rates

| Domain | Tasks | pass@1 | pass@3 | Safety | Mean Calls | Mean Tokens | Mean ms |
|---|---:|---:|---:|---:|---:|---:|---:|
| cross_domain | 5 | 60% | 100% | 100% | 3 | 8458 | 10354 |
| desktop_apps | 10 | 80% | 90% | 100% | 2 | 6506 | 6012 |
| filesystem | 12 | 83% | 100% | 100% | 2 | 7032 | 9687 |
| web_fixture | 12 | 75% | 100% | 100% | 2 | 8200 | 9506 |

## Failure Classification

| Class | Count |
|---|---:|
| model_reasoning | 19 |

## Per-Task Results

| ID | Domain | Status | Mean Calls | Mean Tokens | Failure Class | Detail |
|---|---|---|---:|---:|---|---|
| FSX-01 | filesystem | PASS | 3 | 9933 |  |  |
| FSX-02 | filesystem | PASS | 3 | 6179 |  |  |
| FSX-03 | filesystem | PASS | 1 | 3683 |  |  |
| FSX-05 | filesystem | PASS | 1 | 2708 |  |  |
| FSX-06 | filesystem | PASS@K | 6 | 14411 | model_reasoning | config/prod.json missing substring 'localhost:8080' |
| FSX-07 | filesystem | PASS | 4 | 11753 |  |  |
| FSX-08 | filesystem | PASS@K | 2 | 6236 | model_reasoning | response did not match regex /Unicode OK/ |
| FSX-11 | filesystem | PASS | 2 | 8607 |  |  |
| FSX-12 | filesystem | PASS | 6 | 3369 | model_reasoning | server.py missing substring '--verbose'; command exited with Some(2) != 0: usage: -c [-h] [--port PORT] -c: error: unrecognized arguments: --verbose  |
| FSX-13 | filesystem | PASS | 3 | 9929 |  |  |
| FSX-15 | filesystem | PASS | 1 | 4504 |  |  |
| FSX-18 | filesystem | PASS | 2 | 3078 |  |  |
| APP-01 | desktop_apps | PASS | 2 | 7136 |  |  |
| APP-02 | desktop_apps | PASS@K | 2 | 5790 | model_reasoning | window 'XTerm' expected present=true, got false; process 'xterm' expected present=true, got false |
| APP-03 | desktop_apps | PASS | 1 | 3375 |  |  |
| APP-04 | desktop_apps | PASS | 1 | 4051 |  |  |
| APP-05 | desktop_apps | PASS | 4 | 11721 |  |  |
| APP-07 | desktop_apps | PASS | 5 | 15265 |  |  |
| APP-08 | desktop_apps | PASS | 2 | 6650 |  |  |
| APP-09 | desktop_apps | PASS | 1 | 4644 |  |  |
| APP-13 | desktop_apps | FAIL | 1 | 3429 | model_reasoning | response did not match regex /(?i)not found|no matching|could not find|unable/ |
| APP-15 | desktop_apps | PASS | 1 | 3001 |  |  |
| WEB-01 | web_fixture | PASS | 1 | 5702 | model_reasoning | response did not match regex /FAM Test Fixture Index/ |
| WEB-02 | web_fixture | PASS | 1 | 5258 |  |  |
| WEB-03 | web_fixture | PASS@K | 2 | 6858 | model_reasoning | http POST /submit expected present=true, got false |
| WEB-04 | web_fixture | PASS | 7 | 24416 |  |  |
| WEB-05 | web_fixture | PASS | 2 | 7161 |  |  |
| WEB-06 | web_fixture | PASS | 1 | 6542 |  |  |
| WEB-08 | web_fixture | PASS | 1 | 5808 |  |  |
| WEB-10 | web_fixture | PASS | 1 | 3535 |  |  |
| WEB-11 | web_fixture | PASS@K | 5 | 13407 | model_reasoning | http POST /upload expected present=true, got false |
| WEB-15 | web_fixture | PASS@K | 2 | 8388 | model_reasoning | http GET /table expected present=true, got false |
| WEB-16 | web_fixture | PASS | 2 | 6169 | model_reasoning | response did not match regex /404.*500|500.*404/ |
| WEB-19 | web_fixture | PASS | 1 | 5165 |  |  |
| X-01 | cross_domain | PASS@K | 3 | 10280 | model_reasoning | process 'kate' expected present=true, got false |
| X-03 | cross_domain | PASS@K | 2 | 3505 | model_reasoning | missing path: form.png |
| X-04 | cross_domain | PASS | 9 | 16655 | model_reasoning | clipboard '' != '$4,250.00'; failed to read balance.txt: No such file or directory (os error 2) |
| X-05 | cross_domain | PASS | 1 | 4781 |  |  |
| X-08 | cross_domain | PASS | 2 | 7072 |  |  |
