# Agent sessions

One file per batch, in the tool's native JSONL format:

`YYYY-MM-DD_batch-<n>_<tool>.jsonl`

`<tool>` is `claude` or `cursor`.

## Export

```bash
scripts/export-session.sh --tool claude --batch 2
scripts/export-session.sh --tool cursor --batch 2 --input session.jsonl
```

With `--tool claude` and no `--input`, the script reads the newest `*.jsonl` in the Claude Code project folder for this repo.

The script replaces home paths (`/Users/<name>`, `/home/<name>`), email addresses, ids, and tokens with `<path>`, `<email>`, `<id>`, and `<secret>`. Prefer `--input` over the Claude folder lookup. See [REDACTION.md](REDACTION.md).

Review by eye before committing.
