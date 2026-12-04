#!/usr/bin/env bash
# Scan tracked files for home paths, emails, Cursor session ids, and token-shaped
# strings. Prints file:line for each hit and never prints the match itself.
# Cargo.lock is skipped. The allow-list is only the session-export fixture and
# the two docs that show placeholder examples.
# Bash 3.2: hits are a plain list, not an associative array.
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

hits_file=$(mktemp)
trap 'rm -f "$hits_file"' EXIT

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

if [[ ! -s "$hits_file" ]]; then
  echo "redaction scan: ok"
  exit 0
fi

sort -u "$hits_file"
exit 1
