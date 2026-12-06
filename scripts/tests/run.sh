#!/usr/bin/env bash
# Prove the synthetic session fixture is redacted and stays valid JSONL.
# Banned strings are built from pieces so this file does not trip the scan.
# Output goes to a temp directory and never touches agent-sessions/.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

# Locally a missing gitleaks only skips the gitleaks checks. CI installs it, so
# there a missing gitleaks is a broken job, not a reason to skip.
if [[ "${CI:-}" == "true" ]] && ! command -v gitleaks >/dev/null 2>&1; then
  echo "session export test: gitleaks is not installed and CI=true" >&2
  exit 1
fi

fixture="scripts/tests/session-sample.jsonl"
work=$(mktemp)
out_dir=$(mktemp -d)
mkdir -p var
# The export reads its extra id and name lists from SKILLPATH_REDACT_DIR, so
# the tests write theirs to a temp folder and never touch the developer's
# lists in var/.
lists_dir=$(mktemp -d)
export SKILLPATH_REDACT_DIR="$lists_dir"
extra_file="${lists_dir}/redact-extra.txt"
users_file="${lists_dir}/redact-users.txt"
# The lists in var/ are copied now and compared at the end. A missing one is
# created as a comment line, which the export ignores, so CI checks an
# existing file too; only those created here are removed on exit.
dev_lists="var/redact-extra.txt var/redact-users.txt"
dev_lists_seen=$(mktemp -d)
dev_lists_made=""
for list in $dev_lists; do
  if [[ ! -e "$list" ]]; then
    printf '%s\n' '# Made by scripts/tests/run.sh to check that the tests leave it alone. Safe to delete.' > "$list"
    dev_lists_made="${dev_lists_made} ${list}"
  fi
  cp -p "$list" "${dev_lists_seen}/${list##*/}"
done
remove_made_lists() {
  local list
  for list in $dev_lists_made; do
    rm -f "$list"
  done
  rm -rf "$dev_lists_seen"
}
clean=$(mktemp)
clean_dir=$(mktemp -d)
betas_input=$(mktemp)
betas_dir=$(mktemp -d)
keyed_input=$(mktemp)
keyed_dir=$(mktemp -d)
cut_input=$(mktemp)
cut_report=$(mktemp)
case_input=$(mktemp)
keyed_shapes=$(mktemp)
keyed_shapes_dir=$(mktemp -d)
places=$(mktemp)
places_dir=$(mktemp -d)
records=$(mktemp)
records_dir=$(mktemp -d)
local_home=$(mktemp -d)
# bash 3.2 exits 0 when an unbound variable stops a script that has an EXIT
# trap, and $? in the trap reads 0 too. Tests that stop early would then pass,
# so the trap exits 1 unless the last line set finished=1.
trap 'rm -f "$work" "$clean" "$betas_input" "$keyed_input" "$cut_input" "$cut_report" "$case_input" "$keyed_shapes" "$places" "$records"; rm -rf "$out_dir" "$clean_dir" "$betas_dir" "$keyed_dir" "$keyed_shapes_dir" "$places_dir" "$records_dir" "$local_home" "$lists_dir"; remove_made_lists; [[ "${finished:-0}" == 1 ]] || exit 1' EXIT

# The export is built in var/ and moved out only after every check passes. A
# failed export must leave no temp file there either.
export_temps() {
  find var -maxdepth 1 -name '.export.*' | wc -l | tr -d ' '
}
temps_before=$(export_temps)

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
gho_prefix='gho_'
gho_body='abcdefghijklmnopqrst'
gho_token="${gho_prefix}${gho_body}"
node_mdq_prefix='MDQ6'
node_mdq_body='VXNlcjAwMDAw'
node_mdq="${node_mdq_prefix}${node_mdq_body}"
node_ukg_prefix='U_kg'
node_ukg_body='DOFakeNodeId'
node_ukg="${node_ukg_prefix}${node_ukg_body}"
extra_id='EXTRAID123456'
enc_slash='%2F'
enc_users="${enc_slash}Users${enc_slash}"
enc_home="${enc_slash}home${enc_slash}"
folder_users='-Users-'
folder_home='-home-'
account_name=$(id -un)
account_dash=${account_name//_/-}
host_name=$(hostname -s 2>/dev/null || hostname)
repo_root=$(pwd -P)
agents_host='cursor.com/'
agents_path='agents/'
agents_name='agents'
qmark='?'
id_key='id='
agent_link="${agents_host}${agents_path}abc"
agent_qlink="${agents_host}${agents_name}${qmark}${id_key}abc"
agent_qmark="${agents_name}${qmark}${id_key}"
avatar_host='avatars.githubusercontent.com'
avatar_user='/u/'
avatar_num='1234567'
avatar_hit="${avatar_user}${avatar_num}"
login_user='octo'
login_num='7654321'
login_key='"login":"'
login_sep='","id":'
login_json="${login_key}${login_user}${login_sep}${login_num}"
bs='\'
dq='"'
esc_q="${bs}${dq}"
login_word='login'
id_word='id'
login_x='x'
login_esc_json="${esc_q}${login_word}${esc_q}:${esc_q}${login_x}${esc_q},${esc_q}${id_word}${esc_q}:${login_num}"
login_spaced=$(printf '%s": "%s",\n  "%s": %s' "${dq}${login_word}" "$login_user" "$id_word" "$login_num")
login_esc_spaced=$(printf '%s: %s,\n  %s: %s' "${esc_q}${login_word}${esc_q}" "${esc_q}${login_x}${esc_q}" "${esc_q}${id_word}${esc_q}" "$login_num")
bcid_name='bcId'
bcid_key="${bcid_name}="
bcid_value="${bcid_key}abc"
dashed_head='first'
dashed_tail='last'
dashed_name="${dashed_head}-${dashed_tail}"

printf '%s\n' "$extra_id" > "$extra_file"
printf '%s\n' "$dashed_name" > "$users_file"

python3 - "$fixture" "$work" "$token" "$account_name" "$account_dash" "$host_name" "$repo_root" "$extra_id" "$agent_link" "$bcid_value" "$dashed_name" "$agent_qlink" <<'PY'
import json
import sys

src, dst, token, account, account_dash, host, repo, extra, agent_link, bcid_value, dashed_name, agent_qlink = sys.argv[1:]
with open(src, encoding="utf-8", newline="\n") as handle:
    raw = handle.read().split("\n")
if raw and raw[-1] == "":
    raw = raw[:-1]
replacements = (
    ("__ACCOUNT_DASH__", account_dash),
    ("__ACCOUNT__", account),
    ("__HOST__", host),
    ("__REPO__", repo),
    ("__EXTRA_ID__", extra),
    ("__AGENT_LINK__", agent_link),
    ("__AGENT_QLINK__", agent_qlink),
    ("__BCID__", bcid_value),
    ("__DASHED__", dashed_name),
)
lines = []
for line in raw:
    if not line.strip():
        continue
    for needle, value in replacements:
        line = line.replace(needle, value)
    lines.append(line)
lines.append(json.dumps({"role": "tool", "content": "token " + token}, separators=(",", ":")))
with open(dst, "w", encoding="utf-8", newline="\n") as handle:
    handle.write("\n".join(lines) + "\n")
PY

export_args=(--tool cursor --batch 0 --input "$work" --out-dir "$out_dir")
if ! command -v gitleaks >/dev/null 2>&1; then
  export_args+=(--allow-no-gitleaks)
fi
export_log=$("$BASH" scripts/export-session.sh "${export_args[@]}" 2>&1)
if [[ "$export_log" == *"no session timestamp"* ]]; then
  echo "session export test: a dated session printed the no-timestamp notice" >&2
  printf '%s\n' "$export_log" >&2
  exit 1
fi

produced=$(ls -1 "$out_dir")
if [[ "$(printf '%s\n' "$produced" | wc -l)" -ne 1 ]]; then
  echo "session export test: expected one output file" >&2
  exit 1
fi
out="${out_dir}/${produced}"
if [[ "$produced" != "2026-12-04_batch-0_cursor.jsonl" ]]; then
  echo "session export test: expected the earliest session date in the file name" >&2
  printf '%s\n' "$produced" >&2
  exit 1
fi

# A second run must add a suffix instead of overwriting.
"$BASH" scripts/export-session.sh "${export_args[@]}"
second=$(ls -1 "$out_dir" | wc -l)
second=${second//[[:space:]]/}
if [[ "$second" -ne 2 ]]; then
  echo "session export test: a second export overwrote the first" >&2
  exit 1
fi
if ! ls -1 "$out_dir" | grep -qx '2026-12-04_batch-0_cursor_2.jsonl'; then
  echo "session export test: the second export did not keep the session date" >&2
  ls -1 "$out_dir" >&2
  exit 1
fi

if [[ " ${export_args[*]} " == *" --allow-no-gitleaks "* ]]; then
  "$BASH" scripts/export-session.sh --tool cursor --batch setup --input "$work" --out-dir "$out_dir" --allow-no-gitleaks
else
  "$BASH" scripts/export-session.sh --tool cursor --batch setup --input "$work" --out-dir "$out_dir"
fi
if ! ls -1 "$out_dir" | grep -q 'batch-setup_cursor'; then
  echo "session export test: setup batch name was rejected" >&2
  exit 1
fi
if "$BASH" scripts/export-session.sh --tool cursor --batch '1ab' --input "$work" --out-dir "$out_dir"; then
  echo "session export test: batch 1ab should have been rejected" >&2
  exit 1
fi

# The file name is the earliest parsed timestamp, not the first line. --date wins.
expect_named_export() {
  local payload="$1"
  local batch="$2"
  local expected_name="$3"
  local when="${4:-}"
  local dir file name
  dir=$(mktemp -d)
  file=$(mktemp)
  printf '%s\n' "$payload" > "$file"
  name_args=(--tool cursor --batch "$batch" --input "$file" --out-dir "$dir")
  if [[ -n "$when" ]]; then
    name_args+=(--date "$when")
  fi
  if [[ " ${export_args[*]} " == *" --allow-no-gitleaks "* ]]; then
    name_args+=(--allow-no-gitleaks)
  fi
  "$BASH" scripts/export-session.sh "${name_args[@]}" >/dev/null
  name=$(ls -1 "$dir")
  rm -rf "$dir"
  rm -f "$file"
  if [[ "$name" != "$expected_name" ]]; then
    echo "session export test: expected ${expected_name}" >&2
    printf '%s\n' "$name" >&2
    exit 1
  fi
}
expect_named_export '{"started_at_ms":1764547199000}' 5 '2025-11-30_batch-5_cursor.jsonl'
expect_named_export '{"started_at_ms":1764547200000}' 6 '2025-12-01_batch-6_cursor.jsonl'
expect_named_export '{"outer":{"started_at_ms":1764547199000},"note":"{\"timestamp\":\"2020-01-01T00:00:00Z\"}","timestamp":"2026-12-05T00:00:00Z"}' 11 '2025-11-30_batch-11_cursor.jsonl'
expect_named_export '{"started_at_ms":true,"timestamp":"2026-12-05T00:00:00Z"}' 12 '2026-12-05_batch-12_cursor.jsonl'
expect_named_export '{"timestamp":"2026-12-05T00:00:01.000Z","toolUseResult":{"stdout":"2026-11-20T10:00:00Z","timestamp":"2026-12-05T12:00:00.000Z"}}' 13 '2026-12-05_batch-13_cursor.jsonl'
expect_named_export '{"timestamp":"2026-12-04T23:59:59.000Z"}' 8 '2026-12-01_batch-8_cursor.jsonl' '2026-12-01'

encoded=$(printf '%s' "$repo_root" | sed 's/[^A-Za-z0-9]/-/g')
if [[ "$encoded" == *'/'* || "$encoded" == *'.'* || "$encoded" == *'_'* ]]; then
  echo "session export test: Claude folder encoding left a non-alphanumeric" >&2
  exit 1
fi

python3 - "$out" "$home_path" "$user_path" "$email" "$uuid" "$session_id" "$token" \
  "$gho_token" "$node_mdq" "$node_ukg" "$extra_id" "$enc_users" "$enc_home" \
  "$folder_users" "$folder_home" "$account_name" "$account_dash" "$host_name" "$repo_root" \
  "$agent_link" "$bcid_key" "$dashed_name" "$dashed_tail" \
  "$avatar_hit" "$login_num" "$agent_qmark" <<'PY'
import json
import sys

(
    path, home_path, user_path, email, uuid, session_id, token,
    gho_token, node_mdq, node_ukg, extra_id, enc_users, enc_home,
    folder_users, folder_home, account, account_dash, host, repo,
    agent_link, bcid_key, dashed_name, dashed_tail,
    avatar_hit, login_num, agent_qmark,
) = sys.argv[1:]
with open(path, encoding="utf-8", newline="\n") as handle:
    text = handle.read()
banned = [
    (home_path, "home path"),
    (user_path, "user path"),
    (email, "email"),
    (uuid, "uuid"),
    (session_id, "session id"),
    (token, "token"),
    (gho_token, "gh token"),
    (node_mdq, "node id"),
    (node_ukg, "user node id"),
    (extra_id, "extra id"),
    (enc_users, "encoded users path"),
    (enc_home, "encoded home path"),
    (folder_users, "folder users path"),
    (folder_home, "folder home path"),
    (account, "account name"),
    (account_dash, "dashed account name"),
    (host, "hostname"),
    (repo, "repo root"),
    (agent_link, "agent link"),
    (bcid_key, "agent link parameter"),
    (dashed_name, "dashed account name"),
    ("-<path>-" + dashed_tail + "-", "dashed account tail"),
    ("-<path>-", "dashed folder remnant"),
    ("-Library", "project folder tail"),
    ("Documents-notes", "project folder tail"),
    (avatar_hit, "avatar account id"),
    (login_num, "login account id"),
    (agent_qmark, "agent query link"),
]
for item, label in banned:
    if item and item in text:
        print("session export test: {0} was not replaced".format(label), file=sys.stderr)
        sys.exit(1)
for placeholder in ("<path>", "<email>", "<id>", "<secret>", "<user>", "<link>", "folder <path> and <path>", "project <path>", "./src/main.rs", "/u/<id>"):
    if placeholder not in text:
        print("session export test: missing {0}".format(placeholder), file=sys.stderr)
        sys.exit(1)
parts = text.split("\n")
if parts and parts[-1] == "":
    parts.pop()
saw_separator = False
for line in parts:
    obj = json.loads(line)
    # Spaces inside a string are kept. Spaces after a separator are not.
    if json.dumps(obj, ensure_ascii=False, separators=(",", ":")) != line:
        print("session export test: json was not compact", file=sys.stderr)
        sys.exit(1)
    content = obj.get("content", "")
    if "\u2028" in content:
        saw_separator = True
if not saw_separator:
    print("session export test: U+2028 line was split or dropped", file=sys.stderr)
    sys.exit(1)
print("session export test: ok")
PY

exact_size=$(wc -c < "$out")
exact_size=${exact_size//[[:space:]]/}
limit_dir=$(mktemp -d)
if [[ " ${export_args[*]} " == *" --allow-no-gitleaks "* ]]; then
  SKILLPATH_EXPORT_MAX_BYTES="$exact_size" "$BASH" scripts/export-session.sh --tool cursor --batch 0 --input "$work" --out-dir "$limit_dir" --allow-no-gitleaks >/dev/null
else
  SKILLPATH_EXPORT_MAX_BYTES="$exact_size" "$BASH" scripts/export-session.sh --tool cursor --batch 0 --input "$work" --out-dir "$limit_dir" >/dev/null
fi
limit_name=$(ls -1 "$limit_dir")
rm -rf "$limit_dir"
if [[ "$limit_name" != "2026-12-04_batch-0_cursor.jsonl" ]]; then
  echo "session export test: the exact size limit rejected the fixture" >&2
  printf '%s\n' "$limit_name" >&2
  exit 1
fi

small=$((exact_size - 1))
fail_limit_dir=$(mktemp -d)
limit_status=0
limit_log=$(SKILLPATH_EXPORT_MAX_BYTES="$small" "$BASH" scripts/export-session.sh --tool cursor --batch 0 --input "$work" --out-dir "$fail_limit_dir" 2>&1) || limit_status=$?
if [[ "$limit_status" -ne 1 ]]; then
  echo "session export test: one byte over the limit exited ${limit_status}" >&2
  printf '%s\n' "$limit_log" >&2
  rm -rf "$fail_limit_dir"
  exit 1
fi
size_msg="export-session: output is ${exact_size} bytes, over the ${small}-byte limit. Split the input at a line boundary."
if [[ "$limit_log" != *"$size_msg"* ]]; then
  echo "session export test: the size limit message was missing" >&2
  printf '%s\n' "$limit_log" >&2
  rm -rf "$fail_limit_dir"
  exit 1
fi
if [[ -n "$(find "$fail_limit_dir" -mindepth 1 -print)" ]]; then
  echo "session export test: an over-limit export left a file" >&2
  find "$fail_limit_dir" >&2
  rm -rf "$fail_limit_dir"
  exit 1
fi
rm -rf "$fail_limit_dir"
if [[ "$(export_temps)" != "$temps_before" ]]; then
  echo "session export test: an over-limit export left a temp file in var/" >&2
  exit 1
fi

abc_dir=$(mktemp -d)
abc_status=0
SKILLPATH_EXPORT_MAX_BYTES=abc "$BASH" scripts/export-session.sh --tool cursor --batch 0 --input "$work" --out-dir "$abc_dir" >/dev/null 2>&1 || abc_status=$?
if [[ "$abc_status" -ne 2 ]]; then
  echo "session export test: a non-integer size limit exited ${abc_status}" >&2
  rm -rf "$abc_dir"
  exit 1
fi
if [[ -n "$(find "$abc_dir" -mindepth 1 -print)" ]]; then
  echo "session export test: a non-integer size limit left a file" >&2
  rm -rf "$abc_dir"
  exit 1
fi
rm -rf "$abc_dir"
if [[ "$(export_temps)" != "$temps_before" ]]; then
  echo "session export test: a non-integer size limit left a temp file in var/" >&2
  exit 1
fi

# Missing gitleaks fails closed unless the flag is passed, and leaves no file.
bare_path="/usr/bin:/bin"
fail_dir=$(mktemp -d)
if PATH="$bare_path" "$BASH" scripts/export-session.sh --tool cursor --batch 9 --input "$work" --out-dir "$fail_dir"; then
  echo "session export test: missing gitleaks should fail" >&2
  rm -rf "$fail_dir"
  exit 1
fi
if [[ -n "$(find "$fail_dir" -mindepth 1 -print)" ]]; then
  echo "session export test: a failed export left a file behind" >&2
  find "$fail_dir" >&2
  rm -rf "$fail_dir"
  exit 1
fi
rm -rf "$fail_dir"
if [[ "$(export_temps)" != "$temps_before" ]]; then
  echo "session export test: a failed export left a temp file in var/" >&2
  exit 1
fi
PATH="$bare_path" "$BASH" scripts/export-session.sh --tool cursor --batch 9 --input "$work" --out-dir "$out_dir" --allow-no-gitleaks >/dev/null

reject_bad_date() {
  local bad="$1"
  local dir status
  dir=$(mktemp -d)
  status=0
  "$BASH" scripts/export-session.sh --tool cursor --batch 0 --input "$work" --out-dir "$dir" --date "$bad" >/dev/null 2>&1 || status=$?
  if [[ "$status" -ne 2 ]]; then
    echo "session export test: --date ${bad} exited ${status}" >&2
    rm -rf "$dir"
    exit 1
  fi
  if [[ -n "$(find "$dir" -mindepth 1 -print)" ]]; then
    echo "session export test: --date ${bad} left an output file" >&2
    find "$dir" >&2
    rm -rf "$dir"
    exit 1
  fi
  rm -rf "$dir"
  if [[ "$(export_temps)" != "$temps_before" ]]; then
    echo "session export test: --date ${bad} left a temp file in var/" >&2
    exit 1
  fi
}
reject_bad_date '2026-13-01'
reject_bad_date '2026-12-1'

# A session with nothing to redact must exit 0 and print a zero count.
printf '%s\n' '{"role":"user","content":"hello"}' > "$clean"
clean_cmd=("$BASH" scripts/export-session.sh --tool cursor --batch 3 --input "$clean" --out-dir "$clean_dir")
if [[ " ${export_args[*]} " == *" --allow-no-gitleaks "* ]]; then
  clean_cmd+=(--allow-no-gitleaks)
fi
clean_log=$("${clean_cmd[@]}" 2>&1)
if [[ "$clean_log" != *"<secret>: 0"* || "$clean_log" != *"wrote="* ]]; then
  echo "session export test: a clean session did not finish" >&2
  printf '%s\n' "$clean_log" >&2
  exit 1
fi
if [[ "$clean_log" != *"export-session: no session timestamp; using today's date."* ]]; then
  echo "session export test: a clean session did not print the no-timestamp notice" >&2
  printf '%s\n' "$clean_log" >&2
  exit 1
fi
today=$(date -u +%Y-%m-%d)
clean_name=$(ls -1 "$clean_dir")
if [[ "$clean_name" != "${today}_batch-3_cursor.jsonl" ]]; then
  echo "session export test: clean session file was not named with today's UTC date" >&2
  printf '%s\n' "$clean_name" >&2
  exit 1
fi

# Account values, SSH public keys, SSH signature blocks and uppercase SHA256:
# fingerprints become <id>, both as parsed JSON and as JSON text inside a
# string. A lowercase sha256: hex digest, a plain 64-hex checksum and prose
# that names a key type are kept. The values are joined at run time, so this
# file holds none of them whole.
acct_piece='5b9e2c7d1f4a8036'
sum_hex='e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855'
sig_dash='-----'
sig_word='SIGNATURE'
# 43 base64 characters, including + and /, built from pieces so this file
# holds no fingerprint. The mark is uppercase; the lowercase digest below is
# a different shape.
fp_head='SHA'
fp_tail='256:'
fp_a='mV3kQ9xR'
fp_b='2nL7pW4s'
fp_c='T8yH6bJ1'
fp_d='c5dF0gZ+'
fp_e='/aUeIoY'
fp_f='wNq3'
fp_body="${fp_a}${fp_b}${fp_c}${fp_d}${fp_e}${fp_f}"
fp="${fp_head}${fp_tail}${fp_body}"
if [[ "${#fp_body}" -ne 43 ]]; then
  echo "session export test: the fingerprint body is ${#fp_body} characters, not 43" >&2
  exit 1
fi
python3 - "$keyed_shapes" "$acct_piece" "$sum_hex" "$sig_dash" "$sig_word" "$fp" <<'PY'
import json
import sys

path, acct_piece, sum_hex, dash, word, fp = sys.argv[1:]
acct = acct_piece * 4
heads = (
    ("ed25519", "ssh-ed25519", "C3NzaC1lZDI1NTE5"),
    ("rsa", "ssh-rsa", "B3NzaC1yc2E"),
    ("ecdsa", "ecdsa-sha2-nistp256", "E2VjZHNhLXNoYTItbmlzdHAyNTY"),
    ("sk", "sk-ssh-ed25519" + "@" + "openssh.com", "GnNrLXNzaC1lZDI1NTE5QG9wZW5zc2guY29t"),
    # Types outside the first fixed list: a certificate, DSA and a
    # security-key ECDSA key.
    ("cert", "ssh-ed25519-cert-v01" + "@" + "openssh.com", "IHNzaC1lZDI1NTE5LWNlcnQtdjAxQG9wZW5zc2guY29t"),
    ("dss", "ssh-dss", "B3NzaC1kc3M"),
    ("skecdsa", "sk-ecdsa-sha2-nistp256" + "@" + "openssh.com", "InNrLWVjZHNhLXNoYTItbmlzdHAyNTZAb3BlbnNzaC5jb20"),
)
begin = dash + "BEGIN SSH " + word + dash
end = dash + "END SSH " + word + dash
sig_body = ("U1NIU0lH" + "AAAAAQAAADMAAAAL", "Vb7Rq2Lm9Xc4Tz8Kw1Hn6Jd3", "Ps5Gy0Fa=")


def block(sep):
    return begin + sep + sep.join(sig_body) + sep + end


rows = [
    {"case": "account_parsed", "account": acct},
    {"case": "account_text", "content": json.dumps({"account": acct, "n": 1})},
    {"case": "account_escaped", "content": json.dumps({"stdout": json.dumps({"account": acct})})},
    {"case": "sig_raw", "content": "tree abc\ngpgsig " + block("\n ") + "\n\nmessage"},
    {"case": "sig_json", "content": json.dumps({"stdout": block("\n") + "\nmiddle text\n" + block("\n")})},
    {"case": "checksum", "sha256": sum_hex, "content": sum_hex + "  gitleaks_8.30.1_linux_x64.tar.gz"},
    {"case": "prose", "content": "Use an ssh-ed25519 key or an ssh-rsa key."},
    # A word that ends in sk- is not a key type, even before an AAAA run. Not
    # task-runner: the CI account is named runner, and the export replaces the
    # account name with <user>.
    {"case": "word_prefix", "content": "the disk-image AAAAbbbbcccc flag"},
]
# Labels, not key types, name the cases: the email rule would rewrite the
# sk-ssh type in a case name.
for n, (label, kind, head) in enumerate(heads):
    pub = kind + " AAAA" + head + "Qm" + str(n) + "Xv7Lr2Kp9Tz4Wn6Hb8Jd"
    rows.append({"case": "ssh_raw_" + label, "content": "pub " + pub + " laptop"})
    rows.append({"case": "ssh_json_" + label, "content": json.dumps({"stdout": "pub " + pub})})
# A key on the line after another, inside JSON text: the decoded string holds
# a backslash and an n right before the key type.
nl_pub = "ssh-rsa" + " AAAA" + "B3NzaC1yc2E" + "Qm9Xv7Lr2Kp9Tz4Wn6Hb8Jd"
rows.append({"case": "ssh_after_newline", "content": json.dumps({"stdout": "keys:\n" + nl_pub})})
# ssh-keygen -l, git log --format=%GK, and the --show-signature wording.
# The padded form keeps the optional trailing "=" inside the replacement.
show = 'Good "git" signature for signer with ED25519 key ' + fp
rows.append({"case": "fp_keygen", "content": "256 " + fp + " laptop (ED25519)"})
rows.append({"case": "fp_padded", "content": "256 " + fp + "= laptop (ED25519)"})
rows.append({"case": "fp_gk", "content": "abc1234 G " + fp})
rows.append({"case": "fp_show_raw", "content": show})
rows.append({"case": "fp_show_json", "content": json.dumps({"stdout": show})})
rows.append({"case": "sha_digest", "content": "sha256:" + sum_hex})
rows.append({"case": "plain_sum", "content": sum_hex})
with open(path, "w", encoding="utf-8", newline="\n") as handle:
    for row in rows:
        handle.write(json.dumps(row, separators=(",", ":")) + "\n")
PY
keyed_cmd=("$BASH" scripts/export-session.sh --tool claude --batch 4 --date 2026-12-05 --input "$keyed_shapes" --out-dir "$keyed_shapes_dir")
if [[ " ${export_args[*]} " == *" --allow-no-gitleaks "* ]]; then
  keyed_cmd+=(--allow-no-gitleaks)
fi
if ! keyed_shapes_log=$("${keyed_cmd[@]}" 2>&1); then
  echo "session export test: the account and SSH cases did not export" >&2
  printf '%s\n' "$keyed_shapes_log" >&2
  exit 1
fi
python3 - "$keyed_shapes_dir/2026-12-05_batch-4_claude.jsonl" "$sum_hex" <<'PY'
import json
import sys

path, sum_hex = sys.argv[1:]
with open(path, encoding="utf-8") as handle:
    rows = {}
    for line in handle:
        row = json.loads(line)
        rows[row.pop("case")] = row
expected = {
    "account_parsed": {"account": "<id>"},
    "account_text": {"content": '{"account": "<id>", "n": 1}'},
    "account_escaped": {"content": '{"stdout": "{\\"account\\": \\"<id>\\"}"}'},
    "sig_raw": {"content": "tree abc\ngpgsig <id>\n\nmessage"},
    "sig_json": {"content": '{"stdout": "<id>\\nmiddle text\\n<id>"}'},
    "checksum": {"sha256": sum_hex, "content": sum_hex + "  gitleaks_8.30.1_linux_x64.tar.gz"},
    "prose": {"content": "Use an ssh-ed25519 key or an ssh-rsa key."},
    "fp_keygen": {"content": "256 <id> laptop (ED25519)"},
    "fp_padded": {"content": "256 <id> laptop (ED25519)"},
    "fp_gk": {"content": "abc1234 G <id>"},
    "fp_show_raw": {"content": 'Good "git" signature for signer with ED25519 key <id>'},
    "fp_show_json": {"content": json.dumps({"stdout": 'Good "git" signature for signer with ED25519 key <id>'})},
    "sha_digest": {"content": "sha256:" + sum_hex},
    "plain_sum": {"content": sum_hex},
    "word_prefix": {"content": "the disk-image AAAAbbbbcccc flag"},
    "ssh_after_newline": {"content": '{"stdout": "keys:\\n<id>"}'},
}
for label in ("ed25519", "rsa", "ecdsa", "sk", "cert", "dss", "skecdsa"):
    expected["ssh_raw_" + label] = {"content": "pub <id> laptop"}
    expected["ssh_json_" + label] = {"content": '{"stdout": "pub <id>"}'}
failed = False
for case, want in expected.items():
    got = rows.get(case)
    if got != want:
        print("session export test: {0} came out as {1!r}".format(case, got), file=sys.stderr)
        failed = True
if failed:
    sys.exit(1)
print("session export test: account and SSH redaction ok")
PY

# macOS temp paths, a Claude Code session id, Claude project folder names and
# home names that start with an underscore or a dot become placeholders. A
# bare "-<path>-", as in quoted export code, stays. The values are joined at
# run time, so this file holds none of them whole.
private_dir='/private'
tmp_dir='/tmp'
var_dir='/var'
temp_scratch="${private_dir}${tmp_dir}/claude-501/s/123/scratchpad/out.txt"
temp_folders="${var_dir}/folders/8g/abc/T/tmp.x"
temp_private_var="${private_dir}${var_dir}/folders/8g/abc/T/tmp.y"
temp_claude="${tmp_dir}/claude-501/notes"
session_head='session'
claude_session="${session_head}_017ABCdefGHIjklMNOpqrs"
dashed_path='-<path>-'
project_folder="${folder_users}${fake}-Documents-team-demo"
python3 - "$places" "$temp_scratch" "$temp_folders" "$temp_private_var" "$temp_claude" \
  "$claude_session" "$session_head" "$project_folder" "$dashed_path" "$users_prefix" "$home_prefix" "$fake" <<'PY'
import json
import sys

(path, scratch, folders, private_var, claude_tmp, session, session_head,
 project, dashed, users, home, fake) = sys.argv[1:]
rows = [
    {"case": "temp_scratch", "content": "wrote " + scratch + " done"},
    {"case": "temp_folders", "content": "wrote=" + folders},
    {"case": "temp_private_var", "content": "at " + private_var},
    {"case": "temp_claude", "content": "see " + claude_tmp + " now"},
    {"case": "session", "content": "https://claude.ai/code/" + session},
    {"case": "session_short", "content": session_head + "_id and " + session_head + "_abc"},
    {"case": "project", "content": "cd ~/.claude/projects/" + project + " && ls"},
    {"case": "project_old", "content": "old " + dashed + "Documents-team-demo/a.jsonl"},
    {"case": "dashed_bare", "content": "folder_re.sub(\"" + dashed + "\", text) and " + dashed + "\u2026"},
    {"case": "home_underscore", "content": "open " + users + "_" + fake + "/x"},
    {"case": "home_dot", "content": "open " + home + "." + fake + "/y"},
    {"case": "home_placeholder", "content": users + "<name> and " + users + "..."},
]
with open(path, "w", encoding="utf-8", newline="\n") as handle:
    for row in rows:
        handle.write(json.dumps(row, separators=(",", ":")) + "\n")
PY
places_cmd=("$BASH" scripts/export-session.sh --tool claude --batch 5 --date 2026-12-06 --input "$places" --out-dir "$places_dir")
if [[ " ${export_args[*]} " == *" --allow-no-gitleaks "* ]]; then
  places_cmd+=(--allow-no-gitleaks)
fi
if ! places_log=$("${places_cmd[@]}" 2>&1); then
  echo "session export test: the temp path and project folder cases did not export" >&2
  printf '%s\n' "$places_log" >&2
  exit 1
fi
python3 - "$places_dir/2026-12-06_batch-5_claude.jsonl" "$session_head" "$users_prefix" "$dashed_path" <<'PY'
import json
import sys

path, session_head, users, dashed = sys.argv[1:]
with open(path, encoding="utf-8") as handle:
    rows = {}
    for line in handle:
        row = json.loads(line)
        rows[row.pop("case")] = row["content"]
expected = {
    "temp_scratch": "wrote <path> done",
    "temp_folders": "wrote=<path>",
    "temp_private_var": "at <path>",
    "temp_claude": "see <path> now",
    "session": "https://claude.ai/code/" + session_head + "_<id>",
    "session_short": session_head + "_id and " + session_head + "_abc",
    "project": "cd ~/.claude/projects/<path> && ls",
    "project_old": "old <path>/a.jsonl",
    "dashed_bare": "folder_re.sub(\"" + dashed + "\", text) and " + dashed + "\u2026",
    "home_underscore": "open <path>",
    "home_dot": "open <path>",
    "home_placeholder": users + "<name> and " + users + "...",
}
failed = False
for case, want in expected.items():
    got = rows.get(case)
    if got != want:
        print("session export test: {0} came out as {1!r}".format(case, got), file=sys.stderr)
        failed = True
if failed:
    sys.exit(1)
print("session export test: temp path, session id and project folder redaction ok")
PY

# A Claude Code remote session id becomes <id>: the bridgeSessionId value of a
# bridge-session record, whatever its shape, and the cse_ shape anywhere in
# text, raw or as JSON text inside a string. Sixteen characters after the
# prefix is the shortest id; fifteen stays. The api-request-shape and
# api-request-blob records are dropped whole, and a record that only names
# them stays. The ids are joined at run time, so this file holds none whole.
remote_head='cse'
remote_session="${remote_head}_017ABCdefGHIjklMNOpqrs"
remote_16="${remote_head}_ABCDEFGHIJKLMNOP"
remote_15="${remote_head}_ABCDEFGHIJKLMNO"
python3 - "$records" "$remote_session" "$remote_16" "$remote_15" <<'PY'
import json
import sys

path, remote, remote_16, remote_15 = sys.argv[1:]
rows = [
    {"type": "bridge-session", "case": "bridge", "bridgeSessionId": remote, "lastSequenceNum": 3},
    {"type": "bridge-session", "case": "bridge_other", "bridgeSessionId": "remote-17"},
    {"type": "user", "case": "text", "content": "remote " + remote + " done"},
    {"type": "user", "case": "escaped", "content": "{\"bridgeSessionId\":\"" + remote + "\"}"},
    {"type": "user", "case": "shortest", "content": remote_16 + " and " + remote_15},
    {"type": "api-request-shape", "case": "shape", "shape": {"system": [{"type": "text", "text": "prompt"}]}},
    {"type": "api-request-blob", "case": "blob", "message": {"role": "user", "content": "global rules"}},
    {"type": "user", "case": "named", "content": "drop api-request-shape and api-request-blob"},
]
with open(path, "w", encoding="utf-8", newline="\n") as handle:
    for row in rows:
        handle.write(json.dumps(row, separators=(",", ":")) + "\n")
PY
records_cmd=("$BASH" scripts/export-session.sh --tool claude --batch 5 --date 2026-12-06 --input "$records" --out-dir "$records_dir")
if [[ " ${export_args[*]} " == *" --allow-no-gitleaks "* ]]; then
  records_cmd+=(--allow-no-gitleaks)
fi
if ! records_log=$("${records_cmd[@]}" 2>&1); then
  echo "session export test: the remote session id and dropped record cases did not export" >&2
  printf '%s\n' "$records_log" >&2
  exit 1
fi
python3 - "$records_dir/2026-12-06_batch-5_claude.jsonl" "$remote_15" <<'PY'
import json
import sys

path, remote_15 = sys.argv[1:]
with open(path, encoding="utf-8") as handle:
    rows = {}
    for line in handle:
        row = json.loads(line)
        rows[row.pop("case")] = row
expected = {
    "bridge": {"type": "bridge-session", "bridgeSessionId": "<id>", "lastSequenceNum": 3},
    "bridge_other": {"type": "bridge-session", "bridgeSessionId": "<id>"},
    "text": {"type": "user", "content": "remote <id> done"},
    "escaped": {"type": "user", "content": "{\"bridgeSessionId\":\"<id>\"}"},
    "shortest": {"type": "user", "content": "<id> and " + remote_15},
    "named": {"type": "user", "content": "drop api-request-shape and api-request-blob"},
}
failed = False
if sorted(rows) != sorted(expected):
    print("session export test: kept the cases {0}".format(sorted(rows)), file=sys.stderr)
    failed = True
for case, want in expected.items():
    got = rows.get(case)
    if got != want:
        print("session export test: {0} came out as {1!r}".format(case, got), file=sys.stderr)
        failed = True
if failed:
    sys.exit(1)
print("session export test: remote session id redaction and dropped records ok")
PY

# The name of the folder that holds the repo. local_folder_pattern turns it
# into a regex, or prints nothing when the name is not safe to match.
. scripts/lib/local-folder.sh
expect_folder_pattern() {
  local want="$1"
  local got
  got=$(local_folder_pattern "$2" "$3")
  if [[ "$got" != "$want" ]]; then
    echo "session export test: local_folder_pattern $2 $3 gave '${got}', not '${want}'" >&2
    exit 1
  fi
}
expect_folder_pattern 'side[-_.]quest' /h/side_quest/repo /h
expect_folder_pattern 'My[-_.]Team[-_.]v2' '/h/My Team.v2/repo' /h
expect_folder_pattern '' /h/repo /h
expect_folder_pattern '' /x/side_quest/repo /h
expect_folder_pattern '' /h/repo/repo /h
expect_folder_pattern '' /h/Documents/repo /h
expect_folder_pattern '' /h/ab_c/repo /h
expect_folder_pattern '' /h/side_quest/repo /

# The same rule end to end. A copy of the scripts runs in a repo at
# <home>/side_quest/demo-repo, so the result does not depend on where this
# checkout lives. The export drops side_quest in any spelling, with the rest
# of a dashed name after it, and keeps side-quests, a longer word. The scan
# fails the name and passes the word.
local_home=$(cd "$local_home" && pwd -P)
local_repo="${local_home}/side_quest/demo-repo"
mkdir -p "${local_repo}/scripts/lib" "${local_home}/out"
cp scripts/check-redaction.sh scripts/export-session.sh "${local_repo}/scripts/"
cp scripts/lib/local-folder.sh "${local_repo}/scripts/lib/"
cp .gitleaks.toml "${local_repo}/"
git -C "$local_repo" init -q
printf '%s\n' \
  '{"case":"own","content":"cd ~/side_quest/demo-repo"}' \
  '{"case":"dashed","content":"ls Documents-side-quest-demo"}' \
  '{"case":"longer","content":"org side-quests"}' > "${local_repo}/in.jsonl"
local_cmd=("$BASH" scripts/export-session.sh --tool claude --batch 6 --date 2026-12-06 --input in.jsonl --out-dir "${local_home}/out")
if [[ " ${export_args[*]} " == *" --allow-no-gitleaks "* ]]; then
  local_cmd+=(--allow-no-gitleaks)
fi
if ! local_log=$(cd "$local_repo" && HOME="$local_home" "${local_cmd[@]}" 2>&1); then
  echo "session export test: the local folder cases did not export" >&2
  printf '%s\n' "$local_log" >&2
  exit 1
fi
python3 - "${local_home}/out/2026-12-06_batch-6_claude.jsonl" <<'PY'
import json
import sys

with open(sys.argv[1], encoding="utf-8") as handle:
    rows = {}
    for line in handle:
        row = json.loads(line)
        rows[row.pop("case")] = row["content"]
expected = {
    "own": "cd ~/<path>/demo-repo",
    "dashed": "ls Documents-<path>",
    "longer": "org side-quests",
}
if rows != expected:
    print("session export test: the local folder cases came out as {0!r}".format(rows), file=sys.stderr)
    sys.exit(1)
PY
local_scan() {
  local status=0
  printf '%s\n' "$1" > "${local_repo}/note.txt"
  (cd "$local_repo" && HOME="$local_home" "$BASH" scripts/check-redaction.sh note.txt) >/dev/null 2>&1 || status=$?
  if [[ "$status" -ne "$2" ]]; then
    echo "session export test: the scan of '$1' in the side_quest repo exited ${status}, not $2" >&2
    exit 1
  fi
}
local_scan 'see side-quest notes' 1
local_scan 'see side_quest notes' 1
local_scan 'see side-quests notes' 0
echo "session export test: local folder name ok"

# An account object or array inside JSON text is not rewritten by the export.
# The scan must fail it, so the export exits non-zero and writes nothing.
nested_acct_input=$(mktemp)
nested_acct_dir=$(mktemp -d)
python3 - "$nested_acct_input" "$acct_piece" <<'PY'
import json
import sys

path, acct_piece = sys.argv[1:]
acct = acct_piece * 4
# The key is a name, so this file never holds an account key before an object.
key = "account"
rows = [
    {"content": json.dumps({key: {"hash": acct}})},
    {"content": json.dumps({key: [acct]})},
]
with open(path, "w", encoding="utf-8", newline="\n") as handle:
    for row in rows:
        handle.write(json.dumps(row, separators=(",", ":")) + "\n")
PY
nested_acct_cmd=("$BASH" scripts/export-session.sh --tool claude --batch 4 --date 2026-12-05 --input "$nested_acct_input" --out-dir "$nested_acct_dir")
if [[ " ${export_args[*]} " == *" --allow-no-gitleaks "* ]]; then
  nested_acct_cmd+=(--allow-no-gitleaks)
fi
nested_acct_status=0
"${nested_acct_cmd[@]}" >/dev/null 2>&1 || nested_acct_status=$?
nested_acct_left=$(find "$nested_acct_dir" -mindepth 1 -print)
rm -f "$nested_acct_input"
rm -rf "$nested_acct_dir"
if [[ "$nested_acct_status" -eq 0 || -n "$nested_acct_left" ]]; then
  echo "session export test: an account object in JSON text exported (exit ${nested_acct_status})" >&2
  exit 1
fi
if [[ "$(export_temps)" != "$temps_before" ]]; then
  echo "session export test: the account object export left a temp file in var/" >&2
  exit 1
fi
echo "session export test: account object export fails ok"

# Claude transcripts log the request beta flags as an array of dated names. The
# default rules read the name after a flag such as oauth-2025-04-20 as a key.
# .gitleaks.toml drops only that match: the list exports clean, and a fake key
# on the same line still fails the export. These checks need gitleaks.
if command -v gitleaks >/dev/null 2>&1; then
  betas_json='"betas":["claude-code-20250219","oauth-2025-04-20","juniper-cobalt-2025-07-21","other-feature-2025-02-20"]'
  printf '{"type":"request","params":{%s}}\n' "$betas_json" > "$betas_input"
  # Without the repo config the line must be a hit, or the export check proves nothing.
  if env -u GITLEAKS_CONFIG -u GITLEAKS_CONFIG_TOML gitleaks dir "$betas_input" --no-banner >/dev/null 2>&1; then
    default_status=0
  else
    default_status=$?
  fi
  if [[ "$default_status" -ne 1 ]]; then
    echo "session export test: the default gitleaks rules did not flag the beta-flag line (exit ${default_status})" >&2
    exit 1
  fi
  if ! betas_log=$("$BASH" scripts/export-session.sh --tool claude --batch 7 --input "$betas_input" --out-dir "$betas_dir" 2>&1) \
    || [[ "$betas_log" != *"wrote="* ]]; then
    echo "session export test: the beta-flag list did not export clean" >&2
    printf '%s\n' "$betas_log" >&2
    exit 1
  fi

  gk1='Zq7Lx2Rv'
  gk2='9Tn4Wb6K'
  gk3='c8Hm3Pd5'
  gk4='Fs1Gy0Ja'
  printf '{"type":"request","params":{%s},"note":"api_key = %s%s%s%s"}\n' "$betas_json" "$gk1" "$gk2" "$gk3" "$gk4" > "$keyed_input"
  if keyed_log=$("$BASH" scripts/export-session.sh --tool claude --batch 7 --input "$keyed_input" --out-dir "$keyed_dir" 2>&1); then
    echo "session export test: a generic API key next to the beta flags was exported" >&2
    exit 1
  fi
  # The redaction scan passes first, so the exit comes from gitleaks.
  if [[ "$keyed_log" != *"redaction scan: ok"* || -n "$(find "$keyed_dir" -mindepth 1 -print)" \
    || "$(export_temps)" != "$temps_before" ]]; then
    echo "session export test: the fake key did not fail at gitleaks, or a file was left behind" >&2
    printf '%s\n' "$keyed_log" >&2
    exit 1
  fi

  # The default rules must report exactly the given match, or the case does not
  # reach the allowlist and proves nothing.
  expect_default_match() {
    : > "$cut_report"
    env -u GITLEAKS_CONFIG -u GITLEAKS_CONFIG_TOML gitleaks dir "$2" --no-banner \
      --report-format json --report-path "$cut_report" >/dev/null 2>&1 || true
    python3 - "$cut_report" "$3" "$1" <<'PY'
import json
import sys

with open(sys.argv[1], encoding="utf-8") as handle:
    matches = [finding.get("Match") for finding in json.load(handle)]
if matches != [sys.argv[2]]:
    print("session export test: the default rules did not report {0} as expected".format(sys.argv[3]), file=sys.stderr)
    sys.exit(1)
PY
  }
  # A must-fail case: the repo config must still report the file (exit 1).
  expect_repo_hit() {
    local status
    if gitleaks dir "$2" --no-banner --config .gitleaks.toml >/dev/null 2>&1; then
      status=0
    else
      status=$?
    fi
    if [[ "$status" -ne 1 ]]; then
      echo "session export test: $1 was not a hit with the repo config (exit ${status})" >&2
      exit 1
    fi
  }

  # gitleaks reads long files in chunks. A chunk that ends inside the flag name
  # after the keyword flag cuts the match there, with no closing quote. Feed that
  # exact match at the end of a file without a newline: the default rules must
  # report it, and the repo config must pass it.
  flag_a='oauth-2025-04-20'
  flag_cut='juniper-cobalt-2025-'
  printf '{"type":"request","params":{"betas":["claude-code-20250219","%s","%s' "$flag_a" "$flag_cut" > "$cut_input"
  expect_default_match "the cut-off flag name" "$cut_input" "${flag_a}\",\"${flag_cut}"
  if ! gitleaks dir "$cut_input" --no-banner --config .gitleaks.toml >/dev/null 2>&1; then
    echo "session export test: the repo config flagged the cut-off beta flag" >&2
    exit 1
  fi
  # The cut-off form must look like a flag name. A cut-off value with an
  # uppercase letter is still a hit.
  printf '{"type":"request","params":{"betas":["claude-code-20250219","%s","%s%s' "$flag_a" "$gk1" "$gk2" > "$cut_input"
  expect_repo_hit "a cut-off mixed-case value" "$cut_input"
  # The same holds for a value built like a flag name, so the lowercase-only
  # pieces are tested on their own.
  printf '{"type":"request","params":{"betas":["claude-code-20250219","%s","Juniper-Cobalt-2025-' "$flag_a" > "$cut_input"
  expect_repo_hit "a cut-off flag-shaped value with uppercase letters" "$cut_input"

  # A 40-character lowercase hex value, built from pieces so this file holds no
  # literal of that shape.
  hx1='f86d0818'
  hx2='84c7d659'
  hx3='a2feaa0c'
  hx4='55ad015a'
  hx5='3bf4f1bc'
  hex40="${hx1}${hx2}${hx3}${hx4}${hx5}"
  # On a long line with no whitespace, gitleaks cuts the chunk at byte 125,000.
  # write_cut <file> <value> <n> puts the value right after the keyword flag,
  # with its first n characters before the cut.
  write_cut() {
    python3 - "$1" "$flag_a" "$2" "$3" <<'PY'
import sys

path, flag, value, before = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])
start = 125000 - before
head = '{"type":"request","pad":"'
tail = '","params":{"betas":["claude-code-20250219","' + flag + '","'
line = head + "x" * (start - len(head) - len(tail)) + tail + value + '"]}}\n'
if line.index(value) != start:
    print("session export test: the value is not at byte {0}".format(start), file=sys.stderr)
    sys.exit(1)
with open(path, "w", encoding="utf-8") as handle:
    handle.write(line)
PY
  }
  # The hex value with its first 20 characters before the cut: the default
  # rules report the cut match, and the repo config must too.
  write_cut "$case_input" "$hex40" 20
  expect_default_match "the hex value cut at byte 125,000" "$case_input" "${flag_a}\",\"${hx1}${hx2}${hx3:0:4}"
  expect_repo_hit "the hex value cut at byte 125,000" "$case_input"
  # A raw newline right after the value: gitleaks drops it from the match, so
  # the match also ends without a closing quote.
  printf '{"type":"request","params":{"betas":["claude-code-20250219","%s","%s\n' "$flag_a" "$hex40" > "$case_input"
  expect_default_match "the hex value before a newline" "$case_input" "${flag_a}\",\"${hex40}"
  expect_repo_hit "the hex value before a newline" "$case_input"
  # Each later piece of a cut-off flag name is letters only or digits only. A
  # word, a hyphen, then letters and digits mixed, like a prefixed token, is
  # still a hit when the cut leaves 12 of them, the most a piece may hold.
  lw1='q7v3k9x2'
  lw2='m4wz8r5t'
  lw3='n6hbj3ps'
  write_cut "$case_input" "key-${lw1}${lw2}${lw3}" 16
  expect_default_match "a prefixed token cut 12 characters after its hyphen" "$case_input" "${flag_a}\",\"key-${lw1}${lw2:0:4}"
  expect_repo_hit "a prefixed token cut 12 characters after its hyphen" "$case_input"
  # The first piece holds at most 12 letters, and a later piece at most 12
  # letters or 8 digits. One more than each limit is a hit, so raising any limit
  # at all fails this test.
  lt1='zqvkxmwr'
  lt2='tnhbjpsy'
  lt3='dlgcfoue'
  dg1='82736451'
  dg2='90516342'
  write_cut "$case_input" "${lt1}${lt2:0:5}-${dg1}${dg2}" 22
  expect_default_match "a first piece of 13 letters" "$case_input" "${flag_a}\",\"${lt1}${lt2:0:5}-${dg1}"
  expect_repo_hit "a first piece of 13 letters" "$case_input"
  write_cut "$case_input" "key-7-${lt1}${lt2}${lt3}" 19
  expect_default_match "a later piece of 13 letters" "$case_input" "${flag_a}\",\"key-7-${lt1}${lt2:0:5}"
  expect_repo_hit "a later piece of 13 letters" "$case_input"
  write_cut "$case_input" "key-${dg1}${dg2}" 13
  expect_default_match "a later piece of 9 digits" "$case_input" "${flag_a}\",\"key-${dg1}${dg2:0:1}"
  expect_repo_hit "a later piece of 9 digits" "$case_input"
  # Later pieces are lowercase, like the first one, including the one letter
  # allowed after digits.
  uc1='QvKxMwZr'
  write_cut "$case_input" "key-${uc1}-20250719" 17
  expect_default_match "an uppercase later piece" "$case_input" "${flag_a}\",\"key-${uc1}-2025"
  expect_repo_hit "an uppercase later piece" "$case_input"
  write_cut "$case_input" "key-${dg1}Q-${lt1}" 13
  expect_default_match "an uppercase letter after digits" "$case_input" "${flag_a}\",\"key-${dg1}Q"
  expect_repo_hit "an uppercase letter after digits" "$case_input"
  # With a closing quote the first regex applies. It must not pass a mixed-case
  # value, even one that ends in a date, or a lowercase hex value that does not
  # end in a date.
  printf '{"type":"request","params":{"betas":["claude-code-20250219","%s","%s%s%s%s-2025-07-21"]}}\n' "$flag_a" "$gk1" "$gk2" "$gk3" "$gk4" > "$case_input"
  expect_repo_hit "a closed mixed-case value" "$case_input"
  printf '{"type":"request","params":{"betas":["claude-code-20250219","%s","%s"]}}\n' "$flag_a" "$hex40" > "$case_input"
  expect_repo_hit "a closed hex value with no date" "$case_input"
  echo "session export test: beta-flag allowlist ok"
else
  echo "notice: gitleaks is not installed; skipping the beta-flag allowlist tests" >&2
fi

# diff.noprefix must not hide a staged home path. The scan forces a/ and b/ prefixes.
noprefix_out=$(mktemp)
noprefix_was=$(git config --local --get diff.noprefix || true)
readme_bak=$(mktemp)
cp README.md "$readme_bak"
git config --local diff.noprefix true
printf '\n%s\n' "${users_prefix}x" >> README.md
git add README.md
if "$BASH" scripts/check-redaction.sh --cached >"$noprefix_out"; then
  noprefix_status=0
else
  noprefix_status=$?
fi
git restore --staged README.md
cp "$readme_bak" README.md
rm -f "$readme_bak"
if [[ -n "$noprefix_was" ]]; then
  git config --local diff.noprefix "$noprefix_was"
else
  git config --local --unset diff.noprefix || true
fi
if [[ "$noprefix_status" -eq 0 ]] || ! grep -q '^README.md:' "$noprefix_out"; then
  echo "session export test: a staged home path passed with diff.noprefix=true" >&2
  cat "$noprefix_out" >&2
  rm -f "$noprefix_out"
  exit 1
fi
rm -f "$noprefix_out"

expect_redaction_hit() {
  local label="$1"
  local contents="$2"
  local file status
  file=$(mktemp)
  printf '%s\n' "$contents" > "$file"
  status=0
  "$BASH" scripts/check-redaction.sh "$file" >/dev/null 2>&1 || status=$?
  rm -f "$file"
  if [[ "$status" -ne 1 ]]; then
    echo "session export test: ${label} exited ${status}" >&2
    exit 1
  fi
}
expect_redaction_hit "the agent query link" "$agent_qlink"
expect_redaction_hit "the avatar url" "https://${avatar_host}${avatar_user}${avatar_num}?v=4"
expect_redaction_hit "the login id" "$login_json"
expect_redaction_hit "the escaped login id" "$login_esc_json"
expect_redaction_hit "the spaced login id" "$login_spaced"
expect_redaction_hit "the spaced escaped login id" "$login_esc_spaced"
expect_redaction_hit "the agent path link" "$agent_link"

# The scan fails on an account value, an SSH public key, an SSH signature
# marker and an uppercase SHA256: fingerprint, raw and as JSON text inside a
# string. It passes the <id> placeholder, a null account, a lowercase sha256:
# hex digest, a plain 64-hex checksum and prose that names a key type, or
# every clean export would fail. Values are joined at run time.
expect_redaction_clean() {
  local label="$1"
  local contents="$2"
  local file status
  file=$(mktemp)
  printf '%s\n' "$contents" > "$file"
  status=0
  "$BASH" scripts/check-redaction.sh "$file" >/dev/null 2>&1 || status=$?
  rm -f "$file"
  if [[ "$status" -ne 0 ]]; then
    echo "session export test: ${label} was a scan hit (exit ${status})" >&2
    exit 1
  fi
}
acct_hex="${acct_piece}${acct_piece}${acct_piece}${acct_piece}"
acct_raw="${dq}account${dq}"
acct_esc="${esc_q}account${esc_q}"
content_key="${dq}content${dq}"
expect_redaction_hit "the account value" "{${dq}type${dq}:${dq}api-request${dq},${acct_raw}:${dq}${acct_hex}${dq}}"
expect_redaction_hit "the account number" "{${acct_raw}: 12345678}"
expect_redaction_hit "the escaped account value" "{${content_key}:${dq}{${acct_esc}: ${esc_q}${acct_hex}${esc_q}}${dq}}"
# JSON text inside JSON text: each quote has three backslashes in the file.
esc3_q="${bs}${bs}${bs}${dq}"
expect_redaction_hit "the double-escaped account value" "{${content_key}:${dq}{${esc_q}stdout${esc_q}:${esc_q}{${esc3_q}account${esc3_q}: ${esc3_q}${acct_hex}${esc3_q}}${esc_q}}${dq}}"
# An object or array value: the export leaves it inside JSON text, so the scan
# is what stops it.
expect_redaction_hit "the account object" "{${acct_raw}: {${dq}hash${dq}: ${dq}${acct_hex}${dq}}}"
expect_redaction_hit "the account array" "{${acct_raw}: [${dq}${acct_hex}${dq}]}"
expect_redaction_hit "the escaped account object" "{${content_key}:${dq}{${acct_esc}: {${esc_q}hash${esc_q}: ${esc_q}${acct_hex}${esc_q}}}${dq}}"
expect_redaction_hit "the escaped account array" "{${content_key}:${dq}{${acct_esc}: [${esc_q}${acct_hex}${esc_q}]}${dq}}"
expect_redaction_clean "the account placeholder" "{${acct_raw}:${dq}<id>${dq},${content_key}:${dq}{${acct_esc}:${esc_q}<id>${esc_q}}${dq}}"
expect_redaction_clean "the double-escaped account placeholder" "{${content_key}:${dq}{${esc3_q}account${esc3_q}: ${esc3_q}<id>${esc3_q}}${dq}}"
expect_redaction_clean "a null account" "{${acct_raw}:null}"
expect_redaction_clean "the sha256 checksum" "{${dq}sha256${dq}:${dq}${sum_hex}${dq},${content_key}:${dq}${sum_hex}  gitleaks_8.30.1_linux_x64.tar.gz${dq}}"

at='@'
# The last three types were missing from the first fixed list. Only ssh-dss
# shows that in the scan: the certificate and sk-ecdsa types end in
# @openssh.com, which the email rule reports anyway. The export test above
# shows all three.
pub_types=(ssh-ed25519 ssh-rsa ecdsa-sha2-nistp256 "sk-ssh-ed25519${at}openssh.com" "ssh-ed25519-cert-v01${at}openssh.com" ssh-dss "sk-ecdsa-sha2-nistp256${at}openssh.com")
pub_heads=(C3NzaC1lZDI1NTE5 B3NzaC1yc2E E2VjZHNhLXNoYTItbmlzdHAyNTY GnNrLXNzaC1lZDI1NTE5QG9wZW5zc2guY29t IHNzaC1lZDI1NTE5LWNlcnQtdjAxQG9wZW5zc2guY29t B3NzaC1kc3M InNrLWVjZHNhLXNoYTItbmlzdHAyNTZAb3BlbnNzaC5jb20)
i=0
while [[ "$i" -lt "${#pub_types[@]}" ]]; do
  pub="${pub_types[$i]} AAAA${pub_heads[$i]}Qm${i}Xv7Lr2Kp9Tz4Wn6Hb8Jd"
  expect_redaction_hit "the ${pub_types[$i]} key" "pub ${pub} laptop"
  # Right after an escaped quote, so a rule that wants a space before the
  # type misses it.
  expect_redaction_hit "the escaped ${pub_types[$i]} key" "{${content_key}:${dq}{${esc_q}stdout${esc_q}:${esc_q}${pub}${esc_q}}${dq}}"
  i=$((i + 1))
done
expect_redaction_clean "prose that names a key type" "Use an ssh-ed25519 key or an ssh-rsa key."
expect_redaction_clean "a word that ends in sk-" "the disk-image AAAAbbbbcccc flag"
# A key right after an escaped newline in JSON text: the character before the
# type is the n of the escape, so a boundary on letters alone misses it.
expect_redaction_hit "a key after an escaped newline" "{${content_key}:${dq}keys:${bs}n${pub_types[1]} AAAA${pub_heads[1]}Qm9Xv7Lr2Kp9Tz4Wn6Hb8Jd${dq}}"

sig_begin="${sig_dash}BEGIN SSH ${sig_word}${sig_dash}"
sig_end="${sig_dash}END SSH ${sig_word}${sig_dash}"
sig_line1='U1NIU0lHAAAAAQAAADMAAAAL'
sig_line2='Vb7Rq2Lm9Xc4Tz8Kw1Hn6Jd3'
expect_redaction_hit "the signature block" "$(printf 'tree abc\ngpgsig %s\n %s\n %s\n %s\n' "$sig_begin" "$sig_line1" "$sig_line2" "$sig_end")"
expect_redaction_hit "the escaped signature block" "{${content_key}:${dq}${sig_begin}${bs}n${sig_line1}${bs}n${sig_line2}${bs}n${sig_end}${dq}}"
expect_redaction_hit "a signature block cut after its start" "$(printf 'gpgsig %s\n %s\n' "$sig_begin" "$sig_line1")"
expect_redaction_hit "a signature block cut before its end" "$(printf ' %s\n %s\n' "$sig_line2" "$sig_end")"

# The same fingerprint shapes the export covers. A lowercase sha256: digest
# and a plain 64-hex checksum must not be hits, or the checksum cases above
# could not export.
expect_redaction_hit "the ssh-keygen fingerprint" "256 ${fp} laptop (ED25519)"
expect_redaction_hit "the padded ssh-keygen fingerprint" "256 ${fp}= laptop (ED25519)"
expect_redaction_hit "the signing key fingerprint" "abc1234 G ${fp}"
expect_redaction_hit "the show-signature line" "Good \"git\" signature for signer with ED25519 key ${fp}"
expect_redaction_hit "the escaped show-signature line" "{${content_key}:${dq}Good ${bs}${dq}git${bs}${dq} signature for signer with ED25519 key ${fp}${dq}}"
expect_redaction_clean "the lowercase sha256 digest" "sha256:${sum_hex}"
expect_redaction_clean "the plain hex checksum" "${sum_hex}"
echo "session export test: account and SSH scan ok"

# The scan fails what the export replaces above, and passes the placeholders.
expect_redaction_hit "a Claude scratchpad path" "wrote ${temp_scratch}"
expect_redaction_hit "a var/folders temp path" "wrote=${temp_folders}"
expect_redaction_hit "a private var temp path" "at ${temp_private_var}"
expect_redaction_hit "a Claude tmp path" "see ${temp_claude}"
expect_redaction_hit "a Claude session link" "https://claude.ai/code/${claude_session}"
expect_redaction_hit "a dashed project folder" "cd ~/.claude/projects/${project_folder}"
expect_redaction_hit "an older export's project folder tail" "old ${dashed_path}Documents-team-demo"
expect_redaction_hit "a home name after an underscore" "${users_prefix}_${fake}/x"
expect_redaction_hit "a home name after a dot" "${home_prefix}.${fake}/y"
expect_redaction_clean "the placeholders" "${session_head}_id ${session_head}_<id> ${users_prefix}<name> ${users_prefix}... ~/.claude/projects/<path> and -<path> alone"
echo "session export test: temp path, session id and project folder scan ok"

# The scan fails the remote session id the export replaces above, raw and as
# JSON text inside a string, and passes the placeholder. Sixteen characters
# after the prefix is a hit; fifteen is not.
expect_redaction_hit "a bridgeSessionId value" "{${dq}bridgeSessionId${dq}:${dq}${remote_session}${dq}}"
expect_redaction_hit "an escaped bridgeSessionId value" "{${content_key}:${dq}{${esc_q}bridgeSessionId${esc_q}:${esc_q}${remote_session}${esc_q}}${dq}}"
expect_redaction_hit "a remote session id in text" "remote ${remote_session} done"
expect_redaction_hit "the shortest remote session id" "remote ${remote_16} done"
expect_redaction_clean "a remote session id one short" "remote ${remote_15} done"
expect_redaction_clean "the remote session placeholder" "{${dq}bridgeSessionId${dq}:${dq}<id>${dq}} ${remote_head}_abc"
echo "session export test: remote session id scan ok"

# Every export above read the temp lists: the extra id and the dashed name
# were replaced. The lists in var/ must be byte for byte what they were.
for list in $dev_lists; do
  if ! cmp -s "$list" "${dev_lists_seen}/${list##*/}"; then
    echo "session export test: the tests changed or removed ${list}" >&2
    exit 1
  fi
done
echo "session export test: var lists untouched"
finished=1
