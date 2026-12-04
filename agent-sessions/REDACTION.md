# Redaction placeholders

| Placeholder | Replaces |
| --- | --- |
| `<path>` | The home directory and any absolute path under `/Users/` or `/home/` |
| `<email>` | Email addresses, including noreply addresses |
| `<id>` | UUIDs and Cursor session ids (`bc-` followed by hex and a dash) |
| `<secret>` | Token-shaped strings (`sk-` or `xai-` plus a long suffix, and `ghp_` / `github_pat_` tokens) |
| `<user>` | The runtime account name and short hostname |

Examples that must not survive an export: `/Users/<name>`, `/home/<name>`, and `test@example.com`.

Review by eye before committing. The index of committed sessions is [INDEX.md](INDEX.md).
