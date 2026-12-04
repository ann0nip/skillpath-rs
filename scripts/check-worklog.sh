#!/usr/bin/env bash
# Fail when the work log is 200 lines or longer, when a decision's Commits list
# does not match git log --grep="Decision: Dn$", when a listed hash is not a commit,
# when D ids are not unique and sequential from D1, or when a Decision trailer
# names an id that has no entry. Looking back is not checked. Short hashes of
# different lengths match because both sides are resolved to full commit ids.
# Order of hashes does not matter.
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
seen_ids=""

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
  seen_ids="${seen_ids}${id}"$'\n'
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

id_lines=$(printf '%s\n' "$seen_ids" | sed '/^$/d')
if [[ -n "$id_lines" ]]; then
  id_count=$(printf '%s\n' "$id_lines" | wc -l)
  id_count=${id_count//[[:space:]]/}
  unique_count=$(printf '%s\n' "$id_lines" | sort -u | wc -l)
  unique_count=${unique_count//[[:space:]]/}
  if [[ "$id_count" -ne "$unique_count" ]]; then
    echo "work log: decision ids must be unique" >&2
    status=1
  fi
  expected=1
  while IFS= read -r id; do
    [[ -z "$id" ]] && continue
    num=${id#D}
    if [[ "$num" -ne "$expected" ]]; then
      echo "work log: decision ids must run D1, D2, ... without gaps (found ${id}, expected D${expected})" >&2
      status=1
      break
    fi
    expected=$((expected + 1))
  done <<EOF
$(printf '%s\n' "$id_lines" | sort -t 'D' -k2,2n)
EOF
fi

trailer_ids=$(git log --format=%B | grep -E '^Decision: D[0-9]+$' || true)
trailer_ids=$(printf '%s\n' "$trailer_ids" | sed 's/^Decision: //' | sed '/^$/d' | sort -u)
while IFS= read -r id; do
  [[ -z "$id" ]] && continue
  if ! printf '%s\n' "$id_lines" | grep -qx "$id"; then
    echo "work log: Decision: ${id} has no entry" >&2
    status=1
  fi
done <<EOF
$trailer_ids
EOF

if [[ "$status" -ne 0 ]]; then
  exit "$status"
fi

echo "work log lint: ok (${lines} lines)"
exit 0
