# Redaction placeholders

| Placeholder | Replaces |
| --- | --- |
| `<path>` | The home directory, an absolute path under `/Users/` or `/home/`, a URL-encoded home path, or the same folders written with dashes |
| `<email>` | Email addresses, including noreply addresses |
| `<id>` | UUIDs (including after an underscore), Cursor session ids, GitHub node ids, avatar and login-adjacent account ids, the value of a JSON `account` key, SSH public keys and certificates (any `ssh-*`, `ecdsa-*` or `sk-*` type followed by a base64 body that starts with `AAAA`), whole SSH signature blocks, an uppercase `SHA256:` key fingerprint (43 base64 characters and an optional trailing `=`), and extra ids listed in `var/redact-extra.txt` |
| `<secret>` | Token-shaped strings (`sk-` or `xai-` plus a long suffix, and `ghp_` / `gho_` / `ghs_` / `ghr_` / `ghu_` / `github_pat_` tokens) |
| `<user>` | The runtime account name (also with `_` written as `-`), the short hostname, and any extra names listed in `var/redact-users.txt` |
| `<link>` | A Cursor agent link: the agents URL with / or ?, and the bcId parameter |

The absolute repo root becomes `.` before home paths are replaced, so a file inside the repo stays readable as `./src/main.rs`.

A 64-character hex value is redacted only as the value of an `account` key, so a sha256 checksum stays.

An `account` value that is an object or array inside JSON text is not rewritten by the export, and the scan then fails it.

A session stopped by the scan for an account object or array needs a hand edit of a copy of the input, because var/redact-extra.txt does not help.

Actions run and job IDs, review and comment IDs, commit hashes and req_/msg_/toolu_ ids are kept because they are repo or request objects, not people, accounts or private sessions; use var/redact-extra.txt to drop specific IDs anyway.

Examples that must not survive an export: `/Users/<name>`, `/home/<name>`, and `test@example.com`.

Review by eye before committing. The index of committed sessions is [INDEX.md](INDEX.md).
