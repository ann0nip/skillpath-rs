#!/usr/bin/env bash
# Fail when the work log is 200 lines or longer, when a decision's Commits list
# does not match git log --grep="Decision: Dn$", or when a listed hash is not a commit.
# Looking back is not checked. Hash length may differ; comparison is by prefix
# (via the full commit id) and ignores order.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

worklog=".worklog/README.md"
if [[ ! -f "$worklog" ]]; then
  echo "work log: ${worklog} is missing" >&2
  exit 1
fi

lines=$(wc -l < "$worklog")
lines=${lines//[[:space:]]/}
if (( lines >= 200 )); then
  echo "work log: ${worklog} has ${lines} lines (limit is under 200)" >&2
  exit 1
fi

status=0

# Heading, then the Commits line for that section (empty if there is none).
# shellcheck disable=SC2034
mapfile -t entries < <(
  awk '
    /^##+[[:space:]]+D[0-9]+/ {
      if (id != "") {
        print id "\t" commits
      }
      id = ""
      if (match($0, /D[0-9]+/)) {
        id = substr($0, RSTART, RLENGTH)
      }
      commits = ""
      next
    }
    id != "" && commits == "" && /Commits:/ {
      commits = $0
    }
    END {
      if (id != "") {
        print id "\t" commits
      }
    }
  ' "$worklog"
)

prefix_match() {
  local a=$1
  local b=$2
  [[ "$a" == "$b" || "$a" == "$b"* || "$b" == "$a"* ]]
}

for entry in "${entries[@]}"; do
  id=${entry%%$'\t'*}
  commits_line=${entry#*$'\t'}
  if [[ "$id" == "$commits_line" ]]; then
    commits_line=""
  fi

  mapfile -t listed < <(printf '%s\n' "$commits_line" | grep -oE '[0-9a-fA-F]{7,40}' || true)
  mapfile -t logged < <(git log --grep="Decision: ${id}$" --format=%h)

  listed_full=()
  for hash in "${listed[@]}"; do
    if [[ -z "$hash" ]]; then
      continue
    fi
    if ! full=$(git rev-parse --verify --quiet "${hash}^{commit}"); then
      echo "work log: ${id} lists ${hash}, which is not a commit" >&2
      status=1
      continue
    fi
    listed_full+=("$full")
  done

  logged_full=()
  for hash in "${logged[@]}"; do
    if [[ -z "$hash" ]]; then
      continue
    fi
    if ! full=$(git rev-parse --verify --quiet "${hash}^{commit}"); then
      echo "work log: ${id} trailer ${hash} does not resolve" >&2
      status=1
      continue
    fi
    logged_full+=("$full")
  done

  # Unique, then compare as sets. Also accept a 7-char hash against an 8-char one.
  mapfile -t listed_sorted < <(printf '%s\n' "${listed_full[@]:-}" | sed '/^$/d' | sort -u)
  mapfile -t logged_sorted < <(printf '%s\n' "${logged_full[@]:-}" | sed '/^$/d' | sort -u)

  missing=0
  for full in "${listed_sorted[@]:-}"; do
    [[ -z "$full" ]] && continue
    found=0
    for other in "${logged_sorted[@]:-}"; do
      [[ -z "$other" ]] && continue
      if prefix_match "$full" "$other"; then
        found=1
        break
      fi
    done
    if [[ "$found" -eq 0 ]]; then
      missing=1
    fi
  done
  for full in "${logged_sorted[@]:-}"; do
    [[ -z "$full" ]] && continue
    found=0
    for other in "${listed_sorted[@]:-}"; do
      [[ -z "$other" ]] && continue
      if prefix_match "$full" "$other"; then
        found=1
        break
      fi
    done
    if [[ "$found" -eq 0 ]]; then
      missing=1
    fi
  done

  if [[ "$missing" -eq 1 || "${#listed_sorted[@]}" -ne "${#logged_sorted[@]}" ]]; then
    echo "work log: ${id} Commits list does not match git log --grep=\"Decision: ${id}$\"" >&2
    echo "work log: ${id} listed: ${listed[*]:-(none)}" >&2
    echo "work log: ${id} logged: ${logged[*]:-(none)}" >&2
    status=1
  fi
done

if [[ "$status" -ne 0 ]]; then
  exit "$status"
fi

echo "work log lint: ok (${lines} lines)"
exit 0
