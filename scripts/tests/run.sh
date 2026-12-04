#!/usr/bin/env bash
# Prove the synthetic session fixture is redacted and stays valid JSONL.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

fixture="scripts/tests/session-sample.jsonl"
work=$(mktemp)
day=$(date -u +%Y-%m-%d)
out="agent-sessions/${day}_batch-0_cursor.jsonl"
trap 'rm -f "$work" "$out"' EXIT

# A token is assembled here so the committed tree has no token-shaped string.
sk_prefix='sk-'
sk_body='abcdefghijklmnopqrst'
token="${sk_prefix}${sk_body}"
python3 - "$fixture" "$work" "$token" <<'PY'
import json
import sys

src, dst, token = sys.argv[1:]
with open(src, encoding="utf-8") as handle:
    lines = [line for line in handle.read().splitlines() if line.strip()]
lines.append(json.dumps({"role": "tool", "content": "token " + token}))
with open(dst, "w", encoding="utf-8") as handle:
    handle.write("\n".join(lines) + "\n")
PY

scripts/export-session.sh --tool cursor --batch 0 --input "$work"

python3 - "$out" "$token" <<'PY'
import json
import sys

path, token = sys.argv[1:]
text = open(path, encoding="utf-8").read()
banned = [
    "/home/fakeuser",
    "/Users/fakeuser",
    "test@example.com",
    "12345678-1234-1234-1234-123456789abc",
    "bc-abcdef12-3456-7890",
    token,
]
labels = [
    "home path",
    "user path",
    "email",
    "uuid",
    "session id",
    "token",
]
for item, label in zip(banned, labels):
    if item in text:
        print(f"session export test: {label} was not replaced", file=sys.stderr)
        sys.exit(1)
for placeholder in ("<path>", "<email>", "<id>", "<secret>"):
    if placeholder not in text:
        print(f"session export test: missing {placeholder}", file=sys.stderr)
        sys.exit(1)
for line in text.splitlines():
    json.loads(line)
print("session export test: ok")
PY
