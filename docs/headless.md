# Headless & Scripting Mode (`fam -p`)

`fam` supports non-interactive execution for CI pipelines, scripts, and automated evaluations.

## Usage
```bash
# One-shot local-only headless execution
node packages/cli/dist/bin/fam.js -p "Summarize src/index.ts" --local-only --model qwen3.5:4b

# JSON / stream-json output with turn cap and tool allowlist
node packages/cli/dist/bin/fam.js -p "Fix failing tests" \
  --local-only \
  --output-format json \
  --max-turns 12 \
  --allowed-tools fs_read_file,fs_apply_edit,code_test_run

# Inspect effective layered config (defaults -> ~/.fam -> ./.fam -> env)
node packages/cli/dist/bin/fam.js config show --effective
```
