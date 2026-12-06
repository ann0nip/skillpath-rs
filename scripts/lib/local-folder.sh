# Sourced by scripts/check-redaction.sh and scripts/export-session.sh.
#
# local_folder_pattern <repo root> <home> prints an extended regex for the
# name of the folder that holds the repo, such as a project folder under
# Documents. Each run of characters that are not letters or digits becomes
# [-_.], so the folder's own name and the dashed form inside a Claude project
# folder name both match. Both arguments are resolved paths (pwd -P).
#
# It prints nothing when that folder is not under <home>, is <home> itself
# (its name is the account name, which has its own rule), has the repo's own
# name, is a common folder name, or has fewer than four letters and digits. A
# pattern for any of those would match ordinary text. In CI the repo's parent
# folder has the repo's name, so the rule is off there.
#
# Bash 3.2: no ${var,,}; tr lowercases.
local_folder_pattern() {
  local root=$1
  local home=$2
  local parent name lower alnum
  [[ -n "$root" && -n "$home" && "$home" != "/" ]] || return 0
  case "$root" in
    "$home"/*) ;;
    *) return 0 ;;
  esac
  parent=${root%/*}
  [[ "$parent" != "$home" ]] || return 0
  name=${parent##*/}
  [[ "$name" != "${root##*/}" ]] || return 0
  lower=$(printf '%s' "$name" | tr '[:upper:]' '[:lower:]')
  case "$lower" in
    code|desktop|dev|developer|documents|downloads|git|github|projects|repos|sites|source|src|work|workspace)
      return 0
      ;;
  esac
  alnum=${name//[^A-Za-z0-9]/}
  [[ "${#alnum}" -ge 4 ]] || return 0
  printf '%s' "$name" | sed -E 's/^[^A-Za-z0-9]+//; s/[^A-Za-z0-9]+$//; s/[^A-Za-z0-9]+/[-_.]/g'
}

# The resolved home folder, or nothing when HOME is unset or missing.
resolved_home() {
  [[ -n "${HOME:-}" ]] || return 0
  (cd "$HOME" 2>/dev/null && pwd -P) || true
}
