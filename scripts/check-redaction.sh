#!/usr/bin/env bash
# Scan tracked files for home paths, macOS temp paths, Claude project folder
# names, the name of the folder that holds the repo, emails, Cursor and Claude
# session ids, Claude Code remote session ids, account ids, account values, SSH public keys, signatures and
# fingerprints, and token-shaped strings.
# Prints file:line for each hit and never prints the match itself.
# Cargo.lock is skipped. The only allow-listed content file is the synthetic
# session fixture. Docs use /Users/<name> and example.com / example.org.
# Bash 3.2: hits are a plain list, not an associative array.
set -euo pipefail

script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
cd "$(git rev-parse --show-toplevel)"
# shellcheck source=lib/local-folder.sh
. "${script_dir}/lib/local-folder.sh"

# Built from pieces so this file does not contain a literal hit.
users_prefix='/Users/'
home_prefix='/home/'
bc_prefix='bc-'
sk_prefix='sk-'
xai_prefix='xai-'
pat_prefix='github_pat_'
gh_token='gh[opsru]_'
example_com='@example.com'
example_org='@example.org'
agents_host='cursor.com/'
agents_name='agents'
bcid_name='bcId'
bcid_key="${bcid_name}="
avatar_host='avatars.githubusercontent.com'
avatar_user='/u/'
login_word='login'
id_word='id'
account_word='account'
sig_word='SIGNATURE'
private_word='private'
var_word='var'
tmp_word='tmp'
folders_word='folders'
claude_word='claude'
session_word='session'
remote_word='cse'

# A name after /Users/ or /home/: a letter, digit or underscore, after an
# optional dot. /Users/<name> and /Users/... in docs are not hits.
home_pattern="${users_prefix}\\.?[A-Za-z0-9_]|${home_prefix}\\.?[A-Za-z0-9_]"
# macOS temp folders, including the Claude Code scratchpad under tmp/claude-<uid>.
temp_pattern="/${private_word}/(${tmp_word}|${var_word})/|/${var_word}/${folders_word}/|/${tmp_word}/${claude_word}-"
# A Claude Code session id, as in a claude.ai/code link.
claude_session_pattern="${session_word}_[A-Za-z0-9]{16,}"
# A Claude Code remote session id, as in the bridgeSessionId of a
# bridge-session record. Its suffix is the claude.ai/code session id.
remote_session_pattern="${remote_word}_[A-Za-z0-9]{16,}"
# A Claude project folder name is the repo path with every character that is
# not a letter or digit written as "-". The export replaces the whole name. A
# dashed home prefix, or the placeholder an older export left with the rest of
# the name after it, is a hit.
project_folder_pattern="-(Users|home)-[A-Za-z0-9_]|-<path>-[A-Za-z0-9]"
# The folder that holds the repo, in any spelling of its separators. Empty when
# lib/local-folder.sh finds no safe name, as in CI.
local_folder_name=$(local_folder_pattern "$(pwd -P)" "$(resolved_home)")
local_folder_hit=""
if [[ -n "$local_folder_name" ]]; then
  local_folder_hit="(^|[^A-Za-z0-9])(${local_folder_name})(\$|[^A-Za-z0-9])"
fi
# URL-encoded /Users/ and /home/ prefixes. The character class keeps this file free of a literal.
enc_pattern="%2[Ff](Users|home)%2[Ff][A-Za-z0-9]"
session_pattern="${bc_prefix}[0-9a-fA-F]{8}-"
# Hex lookarounds, not a word boundary, so an underscore before a UUID still matches.
uuid_pattern='(^|[^0-9A-Fa-f])[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}($|[^0-9A-Fa-f])'
token_pattern="(^|[^A-Za-z0-9])(${sk_prefix}|${xai_prefix})[A-Za-z0-9_-]{20,}|(^|[^A-Za-z0-9])${gh_token}[A-Za-z0-9]{20,}|(^|[^A-Za-z0-9])${pat_prefix}[A-Za-z0-9_]{20,}"
email_pattern='[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}'
link_pattern="${agents_host}${agents_name}[/?]|${bcid_key}"
avatar_pattern="${avatar_host}${avatar_user}[0-9]+"
# Optional whitespace around ":" and after ",". A newline plus indentation counts.
sp='[[:space:]]*'
login_id_pattern="\"${login_word}\"${sp}:${sp}\"[^\"]*\"${sp},${sp}\"${id_word}\"${sp}:${sp}[0-9]+"
login_id_esc_pattern="\\\\\"${login_word}\\\\\"${sp}:${sp}\\\\\"[^\\\\\"]*\\\\\"${sp},${sp}\\\\\"${id_word}\\\\\"${sp}:${sp}[0-9]+"
# An account value other than the <id> placeholder: a string, a number, an
# object or an array, with raw quotes or with the escaped quotes of JSON text
# inside a string, nested any number of times (one or more backslashes). The
# export does not rewrite an object or array inside JSON text, so this is what
# stops one. A null is not a hit. Matched by key, so a sha256 checksum
# elsewhere is not a hit.
account_pattern="\"${account_word}\"${sp}:${sp}(\"[^\"<]|-?[0-9]|[{[])"
account_esc_pattern="(\\\\)+\"${account_word}(\\\\)+\"${sp}:${sp}((\\\\)+\"[^\"<\\\\]|-?[0-9]|[{[])"
# Any ssh-, ecdsa- or sk- key or certificate type followed by its base64 body,
# which starts with AAAA. Matched by that shape, not by a list of types. The
# type starts a word (disk-image is kept) or follows an escaped newline,
# return or tab, as in a list of keys inside JSON text.
ssh_key_pattern='(^|[^A-Za-z0-9]|\\[nrt])(ssh|ecdsa|sk)-[A-Za-z0-9.@-]+[[:space:]]+AAAA[A-Za-z0-9+/]{8,}'
# Either marker of an SSH signature block. The export replaces a whole block,
# so a marker left behind means a block it could not match, such as a cut one.
ssh_sig_pattern="-----(BEGIN|END) SSH ${sig_word}-----"
# An OpenSSH fingerprint: uppercase SHA256:, 43 base64 characters, and an
# optional trailing "=". The mark is built from pieces so this file does not
# contain a literal fingerprint. A lowercase sha256: hex digest is not this
# shape. The mark starts a token, and the body must end, so a longer digest
# is not a hit.
fp_head='SHA'
fp_tail='256:'
fp_mark="${fp_head}${fp_tail}"
ssh_fp_pattern='(^|[^A-Za-z0-9])'"${fp_mark}"'[A-Za-z0-9+/]{43}=?($|[^A-Za-z0-9+/=])'

# Keep this list small. Docs are not skipped: their examples are written so the
# patterns do not match. Only the synthetic fixture holds real-looking samples.
is_skipped() {
  case "$1" in
    Cargo.lock)
      return 0
      ;;
    scripts/tests/session-sample.jsonl)
      return 0
      ;;
    *)
      return 1
      ;;
  esac
}

hits_file=$(mktemp)
# bash 3.2 exits 0 when an unbound variable stops a script that has an EXIT
# trap, and $? in the trap reads 0 too. A scan that stops early would then
# pass. finished=1 is set only where the scan picks its own exit code, so any
# other exit fails.
trap 'rm -f "$hits_file"; [[ "${finished:-0}" == 1 ]] || exit 1' EXIT

note_line() {
  printf '%s:%s\n' "$1" "$2" >> "$hits_file"
}

scan_pattern() {
  local file=$1
  local pattern=$2
  local out row lineno
  out=$(grep -n -E -e "$pattern" -- "$file" 2>/dev/null || true)
  [[ -z "$out" ]] && return 0
  while IFS= read -r row; do
    lineno=${row%%:*}
    note_line "$file" "$lineno"
  done <<EOF
$out
EOF
}

# grep is line based, so a newline between the login and the id is invisible to
# scan_pattern. Match each line and each pair of neighboring lines.
scan_login_pattern() {
  local file=$1
  local pattern=$2
  local prev="" lineno=0 row joined
  while IFS= read -r row || [[ -n "$row" ]]; do
    lineno=$((lineno + 1))
    if [[ "$row" =~ $pattern ]]; then
      note_line "$file" "$lineno"
    fi
    if [[ -n "$prev" ]]; then
      joined="${prev}"$'\n'"${row}"
      if [[ "$joined" =~ $pattern ]]; then
        note_line "$file" "$((lineno - 1))"
      fi
    fi
    prev=$row
  done < "$file"
}

scan_emails() {
  local file=$1
  local out row lineno content addrs addr allowed
  out=$(grep -n -E -e "$email_pattern" -- "$file" 2>/dev/null || true)
  [[ -z "$out" ]] && return 0
  while IFS= read -r row; do
    lineno=${row%%:*}
    content=${row#*:}
    addrs=$(printf '%s\n' "$content" | grep -o -E "$email_pattern" || true)
    [[ -z "$addrs" ]] && continue
    while IFS= read -r addr; do
      [[ -z "$addr" ]] && continue
      # Noreply addresses are not allowed in file contents. They belong in
      # commit metadata, and the commit scan drops Co-authored-by lines first.
      allowed=0
      if [[ "$addr" == *"$example_com" || "$addr" == *"$example_org" ]]; then
        allowed=1
      fi
      if [[ "$allowed" -eq 0 ]]; then
        note_line "$file" "$lineno"
      fi
    done <<EOF
$addrs
EOF
  done <<EOF
$out
EOF
}

scan_file() {
  local file=$1
  [[ -f "$file" ]] || return 0
  scan_pattern "$file" "$home_pattern"
  scan_pattern "$file" "$enc_pattern"
  scan_pattern "$file" "$temp_pattern"
  scan_pattern "$file" "$project_folder_pattern"
  if [[ -n "$local_folder_hit" ]]; then
    scan_pattern "$file" "$local_folder_hit"
  fi
  scan_pattern "$file" "$session_pattern"
  scan_pattern "$file" "$claude_session_pattern"
  scan_pattern "$file" "$remote_session_pattern"
  scan_pattern "$file" "$uuid_pattern"
  scan_pattern "$file" "$token_pattern"
  scan_pattern "$file" "$link_pattern"
  scan_pattern "$file" "$avatar_pattern"
  scan_login_pattern "$file" "$login_id_pattern"
  scan_login_pattern "$file" "$login_id_esc_pattern"
  scan_pattern "$file" "$account_pattern"
  scan_pattern "$file" "$account_esc_pattern"
  scan_pattern "$file" "$ssh_key_pattern"
  scan_pattern "$file" "$ssh_sig_pattern"
  scan_pattern "$file" "$ssh_fp_pattern"
  scan_emails "$file"
}

scan_text_line() {
  local label=$1
  local lineno=$2
  local text=$3
  local tmp kept
  tmp=$(mktemp)
  printf '%s\n' "$text" > "$tmp"
  scan_file "$tmp"
  if grep -q -F "${tmp}:" "$hits_file"; then
    kept=$(grep -v -F "${tmp}:" "$hits_file" || true)
    if [[ -n "$kept" ]]; then
      printf '%s\n' "$kept" > "$hits_file"
    else
      : > "$hits_file"
    fi
    note_line "$label" "$lineno"
  fi
  rm -f "$tmp"
}

scan_cached_diff() {
  local file="" lineno=0 row text tmp kept
  while IFS= read -r row; do
    if [[ "$row" == "diff --git "* ]]; then
      file=""
      continue
    fi
    if [[ "$row" == "+++ /dev/null" ]]; then
      file=""
      continue
    fi
    if [[ "$row" == "+++ b/"* ]]; then
      file=${row#+++ b/}
      if is_skipped "$file"; then
        file=""
      fi
      continue
    fi
    if [[ "$row" == "@@ "* ]]; then
      lineno=${row#*+}
      lineno=${lineno%%[!0-9]*}
      continue
    fi
    # A file line that starts with ++ is "+++..." in the diff. Only the
    # "+++ b/" header was skipped above, so this line is still content.
    if [[ -z "$file" || "$row" != "+"* ]]; then
      continue
    fi
    text=${row:1}
    scan_text_line "$file" "$lineno" "$text"
    lineno=$((lineno + 1))
  done < <(git diff --cached --unified=0 --no-color --no-ext-diff --src-prefix=a/ --dst-prefix=b/)
}

scan_commits() {
  local range=$1
  local hash="" lineno=0 row
  while IFS= read -r row; do
    if [[ "$row" == "COMMIT "* ]]; then
      hash=${row#COMMIT }
      lineno=0
      continue
    fi
    lineno=$((lineno + 1))
    # Trailers are the only place a noreply address may appear.
    if [[ "$row" == "Co-authored-by:"* ]]; then
      continue
    fi
    scan_text_line "commit ${hash}" "$lineno" "$row"
  done < <(git log --format='COMMIT %H%n%B' "$range")
}

scan_env_body() {
  local var_name=$1
  local text=${!var_name-}
  local lineno=0 row
  # The whole body, including anything after the platform marker. A footer
  # with an agent link fails this scan; dropping that tail hid other hits too.
  while IFS= read -r row; do
    lineno=$((lineno + 1))
    scan_text_line "pr-body" "$lineno" "$row"
  done < <(printf '%s\n' "$text")
}

if [[ "${1:-}" == "--cached" ]]; then
  scan_cached_diff
elif [[ "${1:-}" == "--commits" ]]; then
  if [[ -z "${2:-}" ]]; then
    echo "redaction scan: --commits needs a revision range" >&2
    finished=1
    exit 2
  fi
  scan_commits "$2"
elif [[ "${1:-}" == "--from-env" ]]; then
  if [[ -z "${2:-}" ]]; then
    echo "redaction scan: --from-env needs a variable name" >&2
    finished=1
    exit 2
  fi
  scan_env_body "$2"
elif [[ "$#" -gt 0 ]]; then
  for file in "$@"; do
    if is_skipped "$file"; then
      continue
    fi
    scan_file "$file"
  done
else
  while IFS= read -r -d '' file; do
    if is_skipped "$file"; then
      continue
    fi
    scan_file "$file"
  done < <(git ls-files -z)
fi

# The scan ran to the end. The exits below are its result.
finished=1
if [[ ! -s "$hits_file" ]]; then
  echo "redaction scan: ok"
  exit 0
fi

sort -u "$hits_file"
exit 1
