#!/usr/bin/env bash
# Fail when the work log is 200 lines or longer, when a decision's Commits list
# does not match git log --grep="Decision: Dn$", or when a listed hash is not a commit.
# Looking back is not checked. Short hashes of different lengths match because both
# sides are resolved to full commit ids. Order does not matter.
# Bash 3.2: no mapfile; lists are read with while IFS= read -r.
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

entries=$(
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

while IFS= read -r entry; do
  [[ -z "$entry" ]] && continue
  id=${entry%%$'\t'*}
  commits_line=${entry#*$'\t'}
  if [[ "$id" == "$commits_line" ]]; then
    commits_line=""
  fi

  listed_full=""
  listed_short=""
  hashes=$(printf '%s\n' "$commits_line" | grep -o -E '[0-9a-fA-F]{7,40}' || true)
  while IFS= read -r hash; do
    [[ -z "$hash" ]] && continue
    listed_short="${listed_short}${hash} "
    if ! full=$(git rev-parse --verify --quiet "${hash}^{commit}"); then
      echo "work log: ${id} lists ${hash}, which is not a commit" >&2
      status=1
      continue
    fi
    listed_full="${listed_full}${full}"$'\n'
  done <<EOF
$hashes
EOF

  logged_full=""
  logged_short=""
  logged_hashes=$(git log --grep="Decision: ${id}$" --format=%h || true)
  while IFS= read -r hash; do
    [[ -z "$hash" ]] && continue
    logged_short="${logged_short}${hash} "
    if ! full=$(git rev-parse --verify --quiet "${hash}^{commit}"); then
      echo "work log: ${id} trailer ${hash} does not resolve" >&2
      status=1
      continue
    fi
    logged_full="${logged_full}${full}"$'\n'
  done <<EOF
$logged_hashes
EOF

  listed_sorted=$(printf '%s\n' "$listed_full" | sed '/^$/d' | sort -u)
  logged_sorted=$(printf '%s\n' "$logged_full" | sed '/^$/d' | sort -u)
  if [[ "$listed_sorted" != "$logged_sorted" ]]; then
    echo "work log: ${id} Commits list does not match git log --grep=\"Decision: ${id}$\"" >&2
    if [[ -z "${listed_short}" ]]; then
      echo "work log: ${id} listed: (none)" >&2
    else
      echo "work log: ${id} listed:${listed_short}" >&2
    fi
    if [[ -z "${logged_short}" ]]; then
      echo "work log: ${id} logged: (none)" >&2
    else
      echo "work log: ${id} logged:${logged_short}" >&2
    fi
    status=1
  fi
done <<EOF
$entries
EOF

if [[ "$status" -ne 0 ]]; then
  exit "$status"
fi

echo "work log lint: ok (${lines} lines)"
exit 0
