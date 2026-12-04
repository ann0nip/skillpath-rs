#!/usr/bin/env bash
# Export one agent session to agent-sessions/YYYY-MM-DD_batch-<n>_<tool>.jsonl
# and replace home paths, emails, ids, and token-shaped strings with placeholders.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

usage() {
  echo "usage: scripts/export-session.sh --tool <claude|cursor> --batch <n> [--input <file>]" >&2
  exit 2
}

tool=""
batch=""
input=""

while [[ "$#" -gt 0 ]]; do
  case "$1" in
    --tool)
      tool=${2:-}
      shift 2
      ;;
    --batch)
      batch=${2:-}
      shift 2
      ;;
    --input)
      input=${2:-}
      shift 2
      ;;
    *)
      usage
      ;;
  esac
done

if [[ "$tool" != "claude" && "$tool" != "cursor" ]]; then
  usage
fi
if [[ ! "$batch" =~ ^[0-9]+$ ]]; then
  usage
fi

if [[ -z "$input" ]]; then
  if [[ "$tool" != "claude" ]]; then
    echo "export-session: --input is required for --tool cursor" >&2
    exit 2
  fi
  repo=$(pwd -P)
  encoded=${repo//[\/.]/-}
  search_dir="${HOME}/.claude/projects/${encoded}"
  if [[ ! -d "$search_dir" ]]; then
    echo "export-session: no Claude project folder at the encoded repo path" >&2
    exit 1
  fi
  shopt -s nullglob
  candidates=("$search_dir"/*.jsonl)
  shopt -u nullglob
  if [[ "${#candidates[@]}" -eq 0 ]]; then
    echo "export-session: no jsonl files in the Claude project folder" >&2
    exit 1
  fi
  input=$(ls -1t "${candidates[@]}" | head -n 1)
fi

if [[ ! -f "$input" ]]; then
  echo "export-session: input file not found" >&2
  exit 1
fi

day=$(date -u +%Y-%m-%d)
out="agent-sessions/${day}_batch-${batch}_${tool}.jsonl"
mkdir -p agent-sessions

INPUT_PATH="$input" OUTPUT_PATH="$out" HOME_DIR="${HOME}" python3 - <<'PY'
import json
import os
import re
import sys

src = os.environ["INPUT_PATH"]
dst = os.environ["OUTPUT_PATH"]
home = os.environ.get("HOME_DIR", "")

secret_re = re.compile(
    r"(?:(?<![A-Za-z0-9])(?:sk-|xai-)[A-Za-z0-9_\-]{20,}"
    r"|(?<![A-Za-z0-9])ghp_[A-Za-z0-9]{20,}"
    r"|(?<![A-Za-z0-9])github_pat_[A-Za-z0-9_]{20,})"
)
email_re = re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}")
bc_re = re.compile(r"bc-[0-9a-fA-F]{8}(?:-[0-9a-fA-F]+)*")
uuid_re = re.compile(
    r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b"
)
path_re = re.compile(r"/(?:Users|home)/[A-Za-z0-9][^\s]*")


def redact_text(text: str) -> str:
    text = secret_re.sub("<secret>", text)
    text = email_re.sub("<email>", text)
    text = bc_re.sub("<id>", text)
    text = uuid_re.sub("<id>", text)
    text = path_re.sub("<path>", text)
    if home and home not in ("/", "") and home in text:
        home_path = re.escape(home) + r"(?:/[^\s]*)?"
        text = re.sub(home_path, "<path>", text)
    return text


def redact(value):
    if isinstance(value, str):
        return redact_text(value)
    if isinstance(value, list):
        return [redact(item) for item in value]
    if isinstance(value, dict):
        return {
            redact_text(key) if isinstance(key, str) else key: redact(item)
            for key, item in value.items()
        }
    return value


with open(src, encoding="utf-8") as handle:
    raw_lines = handle.read().splitlines()

written = 0
with open(dst, "w", encoding="utf-8") as handle:
    for line_no, raw in enumerate(raw_lines, start=1):
        if not raw.strip():
            continue
        try:
            obj = json.loads(raw)
        except json.JSONDecodeError as exc:
            print(f"export-session: input line {line_no} is not valid JSON ({exc})", file=sys.stderr)
            sys.exit(1)
        redacted = redact(obj)
        encoded = json.dumps(redacted, ensure_ascii=False)
        json.loads(encoded)
        handle.write(encoded + "\n")
        written += 1

if written == 0:
    print("export-session: input had no JSON lines", file=sys.stderr)
    sys.exit(1)
PY

python3 - "$out" <<'PY'
import json
import sys

path = sys.argv[1]
with open(path, encoding="utf-8") as handle:
    for line_no, line in enumerate(handle, start=1):
        if not line.strip():
            print(f"export-session: output line {line_no} is empty", file=sys.stderr)
            sys.exit(1)
        try:
            json.loads(line)
        except json.JSONDecodeError as exc:
            print(f"export-session: output line {line_no} is not valid JSON ({exc})", file=sys.stderr)
            sys.exit(1)
PY

scripts/check-redaction.sh "$out"

if command -v gitleaks >/dev/null 2>&1; then
  if gitleaks dir --help >/dev/null 2>&1; then
    gitleaks dir "$out" --redact
  elif gitleaks detect --help >/dev/null 2>&1; then
    gitleaks detect --no-git --source "$out" --redact
  else
    echo "notice: gitleaks is installed but has no dir or detect scanner; skipping" >&2
  fi
else
  echo "notice: gitleaks is not installed; skipping secret scan of the export" >&2
fi

count_placeholder() {
  local placeholder=$1
  local n
  n=$(grep -o -F "$placeholder" "$out" | wc -l)
  n=${n//[[:space:]]/}
  printf '%s: %s\n' "$placeholder" "$n"
}

count_placeholder "<path>"
count_placeholder "<email>"
count_placeholder "<id>"
count_placeholder "<secret>"
echo "wrote=${out}"
