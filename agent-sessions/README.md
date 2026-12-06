# Agent sessions

One file per session, in the tool's native JSONL format, named by the session start date (UTC):

`YYYY-MM-DD_batch-<n>_<tool>.jsonl`

`<tool>` is `claude` or `cursor`. Pass `--date` to set the date. Sessions with the same date, batch and tool get `_2`, `_3`, and so on. Export oldest first.

## Export

```bash
scripts/export-session.sh --tool cursor --batch 2 --input session.jsonl
scripts/export-session.sh --tool claude --batch setup --input session.jsonl
```

Prefer `--input`. `--batch` is `setup` or a number with an optional single letter (`2a`). `--out-dir` defaults to `agent-sessions`. Without `--date`, the name uses the earliest timestamp in the session, or today's UTC date when there is none.

An export fails when the output is over 12 MB (12000000 bytes, or `SKILLPATH_EXPORT_MAX_BYTES`); split the input at a line boundary.

With `--tool claude` and no `--input`, the script reads the newest `*.jsonl` in the Claude Code project folder for this repo. The folder name replaces every character that is not a letter or digit with `-`.

The script replaces home and macOS temp paths (`/Users/<name>`, `/home/<name>`, the Claude Code scratchpad), Claude project folder names, email addresses, ids, and tokens with `<path>`, `<email>`, `<id>`, and `<secret>`. See [REDACTION.md](REDACTION.md).

Review by eye before committing.
