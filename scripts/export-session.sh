#!/usr/bin/env bash
# Export one agent session to agent-sessions/YYYY-MM-DD_batch-<n>_<tool>.jsonl
# and replace home and temp paths, project folder names, emails, ids, and
# token-shaped strings with placeholders. The api-request-shape and
# api-request-blob records are dropped: they hold the harness system prompt
# and the global user instructions, not the session.
# The date is the session start in UTC, or --date. Prefer --input.
# The Claude folder lookup is only a fallback.
set -euo pipefail

script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
cd "$(git rev-parse --show-toplevel)"
# shellcheck source=lib/local-folder.sh
. "${script_dir}/lib/local-folder.sh"

usage() {
  echo "usage: scripts/export-session.sh --tool <claude|cursor> --batch <setup|n|na> [--input <file>] [--out-dir <dir>] [--date <YYYY-MM-DD>] [--allow-no-gitleaks]" >&2
  echo "Prefer --input. Without it, --tool claude reads the newest jsonl in the Claude project folder." >&2
  exit 2
}

tool=""
batch=""
input=""
out_dir="agent-sessions"
given_date=""
allow_no_gitleaks=0
max_bytes=${SKILLPATH_EXPORT_MAX_BYTES:-12000000}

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
    --out-dir)
      out_dir=${2:-}
      shift 2
      ;;
    --date)
      given_date=${2:-}
      shift 2
      ;;
    --allow-no-gitleaks)
      allow_no_gitleaks=1
      shift
      ;;
    *)
      usage
      ;;
  esac
done

if [[ "$tool" != "claude" && "$tool" != "cursor" ]]; then
  usage
fi
if [[ ! "$batch" =~ ^(setup|[0-9]+[a-z]?)$ ]]; then
  usage
fi
date_re='^20[0-9]{2}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])$'
if [[ -n "$given_date" ]] && [[ ! "$given_date" =~ $date_re ]]; then
  usage
fi
if [[ ! "$max_bytes" =~ ^[1-9][0-9]*$ ]]; then
  echo "export-session: SKILLPATH_EXPORT_MAX_BYTES must be a positive integer" >&2
  exit 2
fi

if [[ -z "$input" ]]; then
  if [[ "$tool" != "claude" ]]; then
    echo "export-session: --input is required for --tool cursor. Prefer --input." >&2
    exit 2
  fi
  repo=$(pwd -P)
  encoded=$(printf '%s' "$repo" | sed 's/[^A-Za-z0-9]/-/g')
  search_dir="${HOME}/.claude/projects/${encoded}"
  if [[ ! -d "$search_dir" ]]; then
    echo "export-session: no Claude project folder at the encoded repo path. Prefer --input." >&2
    exit 1
  fi
  shopt -s nullglob
  candidates=("$search_dir"/*.jsonl)
  shopt -u nullglob
  if [[ "${#candidates[@]}" -eq 0 ]]; then
    echo "export-session: no jsonl files in the Claude project folder. Prefer --input." >&2
    exit 1
  fi
  input=$(ls -1t "${candidates[@]}" | head -n 1)
  echo "export-session: using the newest Claude jsonl. Prefer --input when more than one session is open." >&2
fi

if [[ ! -f "$input" ]]; then
  echo "export-session: input file not found" >&2
  exit 1
fi

mkdir -p "$out_dir"
# The export is built in var/, which is gitignored, and moved into the output
# folder only after every check passes. A failed export leaves nothing, and an
# export killed before the trap runs leaves its temp file in var/ only.
mkdir -p var
out=$(mktemp "var/.export.XXXXXX")
# bash 3.2 exits 0 when an unbound variable stops a script that has an EXIT
# trap, and $? in the trap reads 0 too. Any exit while this trap is set is a
# failure, so it exits 1 unless the script reached its last line.
trap 'rm -f "$out"; [[ "${finished:-0}" == 1 ]] || exit 1' EXIT

account_name=$(id -un)
account_dash=${account_name//_/-}
host_name=$(hostname -s 2>/dev/null || hostname)
# The folder that holds the repo, as a regex. The scan uses the same rule.
local_folder_re=$(local_folder_pattern "$(pwd -P)" "$(resolved_home)")
# The extra id and name lists live in var/, or in SKILLPATH_REDACT_DIR when it
# is set. scripts/tests/run.sh sets it, so the tests never write the lists in
# var/.
lists_dir=${SKILLPATH_REDACT_DIR:-var}
extra_ids_file=""
if [[ -f "${lists_dir}/redact-extra.txt" ]]; then
  extra_ids_file="${lists_dir}/redact-extra.txt"
fi
extra_users_file=""
if [[ -f "${lists_dir}/redact-users.txt" ]]; then
  extra_users_file="${lists_dir}/redact-users.txt"
fi

report_date=0
if [[ -z "$given_date" ]]; then
  report_date=1
fi

python_out=$(
INPUT_PATH="$input" \
OUTPUT_PATH="$out" \
HOME_DIR="${HOME}" \
REPO_ROOT="$(pwd -P)" \
ACCOUNT_NAME="$account_name" \
ACCOUNT_DASH="$account_dash" \
HOST_NAME="$host_name" \
LOCAL_FOLDER_RE="$local_folder_re" \
EXTRA_IDS_FILE="$extra_ids_file" \
EXTRA_USERS_FILE="$extra_users_file" \
REPORT_DATE="$report_date" \
python3 - <<'PY'
import json
import os
import re
import sys
from datetime import datetime, timezone

src = os.environ["INPUT_PATH"]
dst = os.environ["OUTPUT_PATH"]
home = os.environ.get("HOME_DIR", "")
repo = os.environ.get("REPO_ROOT", "")
account = os.environ.get("ACCOUNT_NAME", "")
account_dash = os.environ.get("ACCOUNT_DASH", "")
host = os.environ.get("HOST_NAME", "")
local_folder = os.environ.get("LOCAL_FOLDER_RE", "")
extra_path = os.environ.get("EXTRA_IDS_FILE", "")

extra_ids = []
if extra_path:
    with open(extra_path, encoding="utf-8") as handle:
        for raw in handle.read().split("\n"):
            line = raw.strip()
            if line and not line.startswith("#"):
                extra_ids.append(line)
extra_ids.sort(key=len, reverse=True)

extra_users = []
users_path = os.environ.get("EXTRA_USERS_FILE", "")
if users_path:
    with open(users_path, encoding="utf-8") as handle:
        for raw in handle.read().split("\n"):
            line = raw.strip()
            if line and not line.startswith("#"):
                extra_users.append(line)

secret_re = re.compile(
    r"(?:(?<![A-Za-z0-9])(?:sk-|xai-)[A-Za-z0-9_\-]{20,}"
    r"|(?<![A-Za-z0-9])gh[opsru]_[A-Za-z0-9]{20,}"
    r"|(?<![A-Za-z0-9])github_pat_[A-Za-z0-9_]{20,})"
)
email_re = re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}")
bc_re = re.compile(r"bc-[0-9a-fA-F]{8}(?:-[0-9a-fA-F]+)*")
uuid_re = re.compile(
    r"(?<![0-9A-Fa-f])[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-"
    r"[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}(?![0-9A-Fa-f])"
)
node_re = re.compile(r"MDQ6[A-Za-z0-9+/]{8,}={0,2}|U_kg[A-Za-z0-9_\-]{8,}")
enc_re = re.compile(r"%2[Ff](?:Users|home)%2[Ff][A-Za-z0-9][^\s]*")
# A name may start with an underscore, or with a dot such as .localized.
path_re = re.compile(r"/(?:Users|home)/\.?[A-Za-z0-9_][^\s]*")
# macOS temp folders, including the Claude Code scratchpad under
# tmp/claude-<uid>. Built from pieces so this file holds no literal temp path.
temp_re = re.compile(
    r"(?:/" + "private" + r"/(?:tmp|var)/|/" + "var" + r"/folders/|/" + "tmp" + r"/claude-)[^\s]*"
)
# A Claude Code session id, as in a claude.ai/code link.
session_word = "session"
claude_session_re = re.compile(session_word + r"_[A-Za-z0-9]{16,}")
# A Claude Code remote session id, as in the bridgeSessionId of a
# bridge-session record. Its suffix is the claude.ai/code session id.
remote_word = "cse"
remote_session_re = re.compile(remote_word + r"_[A-Za-z0-9]{16,}")
bridge_key = "bridgeSessionId"
# Whole records that are not the session: the harness system prompt and the
# global user instructions, sent with every request.
dropped_types = ("api-request-shape", "api-request-blob")
# A Claude project folder name: the repo path with every character that is
# not a letter or digit written as "-". The whole name goes, so the folders
# between the home folder and the repo do not show. The account segment may
# already be <user>. A "-<path>-" left by an older export goes too when the
# rest of a name follows it, the shape the scan fails. A bare "-<path>-", as
# in quoted export code, is kept.
folder_re = re.compile(
    r"-(?:Users|home)-(?:[A-Za-z0-9._]+|<user>)(?:-[A-Za-z0-9._-]*)?"
    r"|-<path>-[A-Za-z0-9][A-Za-z0-9._-]*"
)
# The folder that holds the repo, from lib/local-folder.sh. Off when empty.
# The rest of a dashed name after it goes too, as in a cut Claude project
# folder name, so no "-<path>-" remnant is left for the scan to fail.
local_folder_re = None
if local_folder:
    local_folder_re = re.compile(
        r"(?<![A-Za-z0-9])(?:" + local_folder + r")(?![A-Za-z0-9])(?:-[A-Za-z0-9._-]*)?"
    )
# No trailing slash, so both /path and ?id= are agent links.
agents_marker = "cursor.com/" + "agents"
bcid_marker = "bc" + "Id="
link_re = re.compile(
    r"(?:https?://)?\S*" + re.escape(agents_marker) + r"\S*"
    + r"|" + re.escape(bcid_marker) + r"\S*"
)
avatar_re = re.compile(r"avatars\.githubusercontent\.com/u/[0-9]+")
login_id_re = re.compile(
    r'("login"\s*:\s*"[^"]*"\s*,\s*"id"\s*:\s*)[0-9]+'
    r"|"
    r'(\\"login\\"\s*:\s*\\"[^\\"]*\\"\s*,\s*\\"id\\"\s*:\s*)[0-9]+'
)
# The value of an account key, matched by key and never by shape, so a 64-hex
# checksum under any other key is kept. Parsed keys are handled in redact();
# this covers JSON text inside a string, raw and with escaped quotes.
account_key = "account"
account_text_re = re.compile(
    r'("' + account_key + r'"\s*:\s*)(?:"(?:[^"\\]|\\.)*"|-?[0-9][0-9.eE+\-]*)'
    r"|"
    r'(\\"' + account_key + r'\\"\s*:\s*)(?:\\"[^"\\]*\\"|-?[0-9][0-9.eE+\-]*)'
)
# An SSH public key or certificate: any ssh-, ecdsa- or sk- type, then a base64
# body, which always starts with AAAA. Matched by that shape, not by a list of
# types, so ssh-dss, certificates and sk-ecdsa keys are covered too. Prose
# such as "an ssh-rsa key" is kept. The type must start a word, so a word
# such as disk-image is kept, but it may follow an escaped newline, return or
# tab, as in a list of keys inside JSON text.
ssh_key_re = re.compile(
    r"(?:(?<![A-Za-z0-9])|(?<=\\[nrt]))(?:ssh|ecdsa|sk)-[A-Za-z0-9.@-]+\s+AAAA[A-Za-z0-9+/]{8,}={0,3}"
)
# A whole SSH signature block. In a decoded string its line breaks are real
# newlines, or a backslash and n when the block sat in JSON text; .*? with
# re.S spans both. Built from pieces so this file has no literal marker.
sig_word = "SIGNATURE"
ssh_sig_re = re.compile(
    "-----BEGIN SSH " + sig_word + "-----.*?-----END SSH " + sig_word + "-----",
    re.S,
)
# An OpenSSH key fingerprint, as printed by ssh-keygen -l, git log
# --format=%GK and git log --show-signature: uppercase SHA256:, then 43
# base64 characters and an optional padding "=". The mark is built from
# pieces so this file has no literal fingerprint. It must start a token and
# the body must end, so a longer digest stays whole. A lowercase sha256:
# hex digest is a different shape and is kept.
fp_mark = "SHA" + "256:"
ssh_fp_re = re.compile(
    r"(?<![A-Za-z0-9])" + fp_mark + r"[A-Za-z0-9+/]{43}=?(?![A-Za-z0-9+/=])"
)
timestamp_re = re.compile(r"^\d{4}-\d{2}-\d{2}T")
report_date = os.environ.get("REPORT_DATE") == "1"
earliest = None


def consider(found):
    global earliest
    if earliest is None or found < earliest:
        earliest = found


def ms_to_utc_date(ms):
    return datetime.fromtimestamp(ms // 1000, tz=timezone.utc).strftime("%Y-%m-%d")


def walk(value, key=None):
    # Parsed values only. JSON text inside a string is not walked.
    # A date string counts only under a timestamp key, so command output
    # that starts with an ISO date does not set the file name.
    if isinstance(value, str):
        if key == "timestamp" and timestamp_re.match(value):
            consider(value[:10])
        return
    # bool is a subclass of int. A flag is not a millisecond timestamp.
    if type(value) is int:
        if key == "started_at_ms":
            consider(ms_to_utc_date(value))
        return
    if isinstance(value, dict):
        for item_key, item in value.items():
            walk(item, item_key)
        return
    if isinstance(value, list):
        for item in value:
            walk(item)


def replace_login_id(match):
    prefix = match.group(1)
    if prefix is None:
        prefix = match.group(2)
    return prefix + "<id>"


def replace_account(match):
    if match.group(1) is not None:
        return match.group(1) + '"<id>"'
    return match.group(2) + '\\"<id>\\"'


def replace_user(text, needle):
    if not needle or len(needle) < 2:
        return text
    return text.replace(needle, "<user>")


def redact_text(text):
    # SSH rules first: the email rule would rewrite an sk-ssh key type, which
    # ends in @openssh.com, and leave the key body behind.
    text = ssh_sig_re.sub("<id>", text)
    text = ssh_key_re.sub("<id>", text)
    text = ssh_fp_re.sub("<id>", text)
    text = link_re.sub("<link>", text)
    text = avatar_re.sub("avatars.githubusercontent.com/u/<id>", text)
    text = login_id_re.sub(replace_login_id, text)
    text = account_text_re.sub(replace_account, text)
    text = secret_re.sub("<secret>", text)
    text = email_re.sub("<email>", text)
    text = bc_re.sub("<id>", text)
    text = uuid_re.sub("<id>", text)
    text = node_re.sub("<id>", text)
    text = claude_session_re.sub(session_word + "_<id>", text)
    text = remote_session_re.sub("<id>", text)
    for literal in extra_ids:
        text = text.replace(literal, "<id>")
    if repo and repo not in ("/", ""):
        text = text.replace(repo + "/", "./")
        if text == repo:
            text = "."
    text = temp_re.sub("<path>", text)
    text = enc_re.sub("<path>", text)
    text = path_re.sub("<path>", text)
    if home and home not in ("/", "") and home != repo:
        text = re.sub(re.escape(home) + r"(?:/[^\s]*)?", "<path>", text)
    # Account names first, so a dashed name is replaced whole wherever it
    # appears. The folder rule then takes a whole Claude project folder name,
    # with its account part already <user>.
    needles = []
    for needle in (account, account_dash, host):
        if needle and needle not in needles:
            needles.append(needle)
    for needle in extra_users:
        if needle and needle not in needles:
            needles.append(needle)
    needles.sort(key=len, reverse=True)
    for needle in needles:
        text = replace_user(text, needle)
    text = folder_re.sub("<path>", text)
    if local_folder_re is not None:
        text = local_folder_re.sub("<path>", text)
    return text


def redact(value):
    if isinstance(value, str):
        return redact_text(value)
    if isinstance(value, list):
        return [redact(item) for item in value]
    if isinstance(value, dict):
        return {
            redact_text(key) if isinstance(key, str) else key: redact_keyed(key, item)
            for key, item in value.items()
        }
    return value


def redact_keyed(key, item):
    # Any account value but null or a flag, including a nested object.
    if key == account_key and item is not None and not isinstance(item, bool):
        return "<id>"
    # The remote session id, whatever its shape.
    if key == bridge_key and item is not None and not isinstance(item, bool):
        return "<id>"
    return redact(item)


def split_lines(path):
    with open(path, encoding="utf-8", newline="\n") as handle:
        data = handle.read()
    parts = data.split("\n")
    if parts and parts[-1] == "":
        parts.pop()
    return parts


written = 0
with open(dst, "w", encoding="utf-8", newline="\n") as handle:
    for line_no, raw in enumerate(split_lines(src), start=1):
        if not raw.strip():
            continue
        try:
            obj = json.loads(raw)
        except json.JSONDecodeError as exc:
            print(
                "export-session: input line {0} is not valid JSON ({1})".format(line_no, exc),
                file=sys.stderr,
            )
            sys.exit(1)
        # A dropped record still counts for the date, so the file name does
        # not change.
        if report_date:
            walk(obj)
        if isinstance(obj, dict) and obj.get("type") in dropped_types:
            continue
        encoded = json.dumps(redact(obj), ensure_ascii=False, separators=(",", ":"))
        json.loads(encoded)
        handle.write(encoded + "\n")
        written += 1

if written == 0:
    print("export-session: input had no JSON lines to keep", file=sys.stderr)
    sys.exit(1)
if report_date and earliest is not None:
    print(earliest)
PY
) || exit $?

if [[ -n "$given_date" ]]; then
  day=$given_date
else
  day=${python_out//[[:space:]]/}
  if [[ -z "$day" ]]; then
    day=$(date -u +%Y-%m-%d)
    echo "export-session: no session timestamp; using today's date." >&2
  fi
fi

python3 - "$out" <<'PY'
import json
import sys

path = sys.argv[1]
with open(path, encoding="utf-8", newline="\n") as handle:
    data = handle.read()
parts = data.split("\n")
if parts and parts[-1] == "":
    parts.pop()
for line_no, line in enumerate(parts, start=1):
    if not line.strip():
        print("export-session: output line {0} is empty".format(line_no), file=sys.stderr)
        sys.exit(1)
    try:
        json.loads(line)
    except json.JSONDecodeError as exc:
        print(
            "export-session: output line {0} is not valid JSON ({1})".format(line_no, exc),
            file=sys.stderr,
        )
        sys.exit(1)
PY

out_bytes=$(wc -c < "$out")
out_bytes=${out_bytes//[[:space:]]/}
if [[ "$out_bytes" -gt "$max_bytes" ]]; then
  echo "export-session: output is ${out_bytes} bytes, over the ${max_bytes}-byte limit. Split the input at a line boundary." >&2
  exit 1
fi

"$BASH" scripts/check-redaction.sh "$out"

# The repo config is the default rules plus the beta-flag allowlist. gitleaks
# looks for .gitleaks.toml next to the scanned file, not here, so pass it.
gitleaks_config=".gitleaks.toml"
if command -v gitleaks >/dev/null 2>&1; then
  if gitleaks dir --help >/dev/null 2>&1; then
    gitleaks dir "$out" --redact --config "$gitleaks_config"
  elif gitleaks detect --help >/dev/null 2>&1; then
    gitleaks detect --no-git --source "$out" --redact --config "$gitleaks_config"
  else
    echo "export-session: gitleaks has no dir or detect scanner" >&2
    exit 1
  fi
elif [[ "$allow_no_gitleaks" -eq 1 ]]; then
  echo "notice: gitleaks is not installed; continuing because --allow-no-gitleaks was set" >&2
else
  echo "export-session: gitleaks is not installed" >&2
  exit 1
fi

final="${out_dir}/${day}_batch-${batch}_${tool}.jsonl"
suffix=2
while [[ -e "$final" ]]; do
  final="${out_dir}/${day}_batch-${batch}_${tool}_${suffix}.jsonl"
  suffix=$((suffix + 1))
done
mv "$out" "$final"
trap - EXIT
out="$final"

count_placeholder() {
  local placeholder=$1
  local n
  # grep -o exits 1 when the placeholder is absent. A clean session has none.
  n=$({ grep -o -F -- "$placeholder" "$out" || true; } | wc -l)
  n=${n//[[:space:]]/}
  printf '%s: %s\n' "$placeholder" "$n"
}

count_placeholder "<path>"
count_placeholder "<email>"
count_placeholder "<id>"
count_placeholder "<secret>"
count_placeholder "<user>"
count_placeholder "<link>"
echo "wrote=${out}"
# The trap is already cleared here, but the flag means the same in every script.
finished=1
