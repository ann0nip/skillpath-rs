#!/usr/bin/env bash
# Prove the synthetic session fixture is redacted and stays valid JSONL.
# Banned strings are built from pieces so this file does not trip the scan.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

fixture="scripts/tests/session-sample.jsonl"
work=$(mktemp)
day=$(date -u +%Y-%m-%d)
out="agent-sessions/${day}_batch-0_cursor.jsonl"
trap 'rm -f "$work" "$out"' EXIT

users_prefix='/Users/'
home_prefix='/home/'
fake='fakeuser'
home_path="${home_prefix}${fake}"
user_path="${users_prefix}${fake}"
email_local='test@'
email_domain='example.com'
email="${email_local}${email_domain}"
uuid_head='12345678-1234-1234-1234-'
uuid_tail='123456789abc'
uuid="${uuid_head}${uuid_tail}"
bc_prefix='bc-'
bc_hex='abcdef12'
bc_rest='-3456-7890'
session_id="${bc_prefix}${bc_hex}${bc_rest}"
sk_prefix='sk-'
sk_body='abcdefghijklmnopqrst'
token="${sk_prefix}${sk_body}"

python3 - "$fixture" "$work" "$token" <<'PY'
import json
import sys

src, dst, token = sys.argv[1:]
with open(src, encoding="utf-8") as handle:
    raw = handle.read().split("\n")
if raw and raw[-1] == "":
    raw = raw[:-1]
lines = [line for line in raw if line.strip()]
lines.append(json.dumps({"role": "tool", "content": "token " + token}, separators=(",", ":")))
with open(dst, "w", encoding="utf-8") as handle:
    handle.write("\n".join(lines) + "\n")
PY

"$BASH" scripts/export-session.sh --tool cursor --batch 0 --input "$work"

python3 - "$out" "$home_path" "$user_path" "$email" "$uuid" "$session_id" "$token" <<'PY'
import json
import sys

path, home_path, user_path, email, uuid, session_id, token = sys.argv[1:]
text = open(path, encoding="utf-8").read()
banned = [
    (home_path, "home path"),
    (user_path, "user path"),
    (email, "email"),
    (uuid, "uuid"),
    (session_id, "session id"),
    (token, "token"),
]
for item, label in banned:
    if item in text:
        print(f"session export test: {label} was not replaced", file=sys.stderr)
        sys.exit(1)
for placeholder in ("<path>", "<email>", "<id>", "<secret>"):
    if placeholder not in text:
        print(f"session export test: missing {placeholder}", file=sys.stderr)
        sys.exit(1)
for line in text.split("\n"):
    if line:
        json.loads(line)
print("session export test: ok")
PY
