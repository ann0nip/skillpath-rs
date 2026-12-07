# Redaction placeholders

| Placeholder | Replaces |
| --- | --- |
| `<path>` | The home directory, an absolute path under `/Users/` or `/home/`, a URL-encoded home path, a macOS temp path (under `private/tmp`, `private/var` or `var/folders`, and the Claude Code `tmp/claude-<uid>` folder), a whole Claude project folder name (the repo path written with dashes), and the name of the folder that holds the repo |
| `<email>` | Email addresses, including noreply addresses |
| `<id>` | UUIDs (including after an underscore), Cursor session ids, Claude Code session ids (a claude.ai/code link keeps `session_<id>`), GitHub node ids, avatar and login-adjacent account ids, the value of a JSON `account` key, SSH public keys and certificates (any `ssh-*`, `ecdsa-*` or `sk-*` type followed by a base64 body that starts with `AAAA`), whole SSH signature blocks, an uppercase `SHA256:` key fingerprint (43 base64 characters and an optional trailing `=`), and extra ids listed in `var/redact-extra.txt` |
| `<secret>` | Token-shaped strings (`sk-` or `xai-` plus a long suffix, and `ghp_` / `gho_` / `ghs_` / `ghr_` / `ghu_` / `github_pat_` tokens) |
| `<user>` | The runtime account name (also with `_` written as `-`), the short hostname, and any extra names listed in `var/redact-users.txt` |
| `<link>` | A Cursor agent link: the agents URL with / or ?, and the bcId parameter |

The absolute repo root becomes `.` before home paths are replaced, so a file inside the repo stays readable as `./src/main.rs`.

The folder that holds the repo is named at run time by `scripts/lib/local-folder.sh`, and matched with any `-`, `_` or `.` between its parts. The rule is off when that folder is not under the home folder, has the repo's own name (as in CI), is a common name such as Documents, or is shorter than four letters and digits. The scan uses the same rule.

A 64-character hex value is redacted only as the value of an `account` key, so a sha256 checksum stays.

An `account` value that is an object or array inside JSON text is not rewritten by the export, and the scan then fails it.

A session stopped by the scan for an account object or array needs a hand edit of a copy of the input, because var/redact-extra.txt does not help.

Screenshots never reach an export: a session that has them is exported from a hand-edited copy in which each image is the text `[screenshot omitted]`. In the copies for the 2j and 2k work sessions, tool outputs that showed an unrelated session file or the list of local capture devices became `[output omitted: ...]`, which names what was dropped.

The copy for the 2m work session starts after an opening exchange that was not about this repo and ends before an unrelated status line setup. A search output that listed files from other projects is `[output omitted: ...]`, and two phrases in its plan that pointed at the opening exchange were reworded.

The copy for the 2n session starts after an exchange that was not about this repo and ends after the D10 hash-fill commit. It leaves out a later exchange about which sessions to include, with a first export of them that was redone; in that exchange the developer also approved D10 and its two-year threshold. Where the rest of the session dealt with content left out of the sessions, the text, the reasoning, the command or its output is `[... omitted: it dealt with content left out of the sessions]`. A search output that listed files from other projects is `[output omitted: ...]`.

Actions run and job IDs, review and comment IDs, commit hashes and req_/msg_/toolu_ ids are kept because they are repo or request objects, not people, accounts or private sessions; use var/redact-extra.txt to drop specific IDs anyway.

Examples that must not survive an export: `/Users/<name>`, `/home/<name>`, and `test@example.com`.

The export reads both lists from `SKILLPATH_REDACT_DIR` when it is set. `scripts/tests/run.sh` sets it to a temp folder, so the tests never write the lists in `var/`.

Review by eye before committing. The index of committed sessions is [INDEX.md](INDEX.md).
