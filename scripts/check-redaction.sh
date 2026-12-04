#!/usr/bin/env bash
# Scan tracked files for home paths, emails, Cursor session ids, and token-shaped
# strings. Prints file:line for each hit and never prints the match itself.
# Cargo.lock is skipped. The allow-list is only the session-export fixture and
# the two docs that show placeholder examples.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

# Built from pieces so this file does not contain a literal hit.
users_prefix='/Users/'
home_prefix='/home/'
bc_prefix='bc-'
sk_prefix='sk-'
xai_prefix='xai-'
ghp_prefix='ghp_'
pat_prefix='github_pat_'
noreply_suffix='@users.noreply.github.com'

home_pattern="${users_prefix}[A-Za-z0-9]|${home_prefix}[A-Za-z0-9]"
session_pattern="${bc_prefix}[0-9a-fA-F]{8}-"
token_pattern="(^|[^A-Za-z0-9])(${sk_prefix}|${xai_prefix})[A-Za-z0-9_-]{20,}|(^|[^A-Za-z0-9])${ghp_prefix}[A-Za-z0-9]{20,}|(^|[^A-Za-z0-9])${pat_prefix}[A-Za-z0-9_]{20,}"
email_pattern='[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}'

is_skipped() {
  case "$1" in
    Cargo.lock)
      return 0
      ;;
    scripts/tests | scripts/tests/*)
      return 0
      ;;
    agent-sessions/README.md | agent-sessions/REDACTION.md)
      return 0
      ;;
    *)
      return 1
      ;;
  esac
}

declare -A hits=()

note_line() {
  local file=$1
  local lineno=$2
  hits["${file}:${lineno}"]=1
}

scan_pattern() {
  local file=$1
  local pattern=$2
  local out
  out=$(grep -n -I -E -e "$pattern" -- "$file" || true)
  [[ -z "$out" ]] && return 0
  local row lineno
  while IFS= read -r row; do
    lineno=${row%%:*}
    note_line "$file" "$lineno"
  done <<< "$out"
}

scan_emails() {
  local file=$1
  local out
  out=$(grep -n -I -E -e "$email_pattern" -- "$file" || true)
  [[ -z "$out" ]] && return 0
  local row lineno content addrs addr allowed
  while IFS= read -r row; do
    lineno=${row%%:*}
    content=${row#*:}
    addrs=$(grep -oE "$email_pattern" <<< "$content" || true)
    [[ -z "$addrs" ]] && continue
    while IFS= read -r addr; do
      [[ -z "$addr" ]] && continue
      allowed=0
      if [[ "$addr" == *"$noreply_suffix" ]]; then
        allowed=1
      fi
      if [[ "$addr" == "<email>" ]]; then
        allowed=1
      fi
      if [[ "$allowed" -eq 0 ]]; then
        note_line "$file" "$lineno"
      fi
    done <<< "$addrs"
  done <<< "$out"
}

scan_file() {
  local file=$1
  [[ -f "$file" ]] || return 0
  scan_pattern "$file" "$home_pattern"
  scan_pattern "$file" "$session_pattern"
  scan_pattern "$file" "$token_pattern"
  scan_emails "$file"
}

if [[ "$#" -gt 0 ]]; then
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

if [[ "${#hits[@]}" -eq 0 ]]; then
  echo "redaction scan: ok"
  exit 0
fi

while IFS= read -r hit; do
  printf '%s\n' "$hit"
done < <(printf '%s\n' "${!hits[@]}" | sort)
exit 1
