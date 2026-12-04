# Agent sessions

One file per batch, in the tool's native JSONL format:

`YYYY-MM-DD_batch-<n>_<tool>.jsonl`

`<tool>` is `claude` or `cursor`.

## Export

```bash
scripts/export-session.sh --tool cursor --batch 2 --input session.jsonl
scripts/export-session.sh --tool claude --batch setup --input session.jsonl
```

Prefer `--input`. `--batch` is `setup` or a number with an optional single letter (`2a`). An existing file is kept and the new one gets `_2`, `_3`, and so on. `--out-dir` defaults to `agent-sessions`.

With `--tool claude` and no `--input`, the script reads the newest `*.jsonl` in the Claude Code project folder for this repo. The folder name replaces every character that is not a letter or digit with `-`.

The script replaces home paths (`/Users/<name>`, `/home/<name>`), email addresses, ids, and tokens with `<path>`, `<email>`, `<id>`, and `<secret>`. See [REDACTION.md](REDACTION.md).

Review by eye before committing.
