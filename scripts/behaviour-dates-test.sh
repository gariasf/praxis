#!/usr/bin/env bash
# Tests for scripts/behaviour-dates.sh on a scratch repository of two commits.
# Prints one line per failing case and a summary; exits non-zero on failure.
set -uo pipefail

script="$(cd "$(dirname "$0")" && pwd)/behaviour-dates.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0
cases=0
today=2026-12-23

commit_all() {
  git -C "$work" add -A
  git -C "$work" -c user.name=test -c user.email=test@localhost -c commit.gpgsign=false \
    commit -q --allow-empty -m "$1"
}

# Commits `before` then `after` as the text of `path`, and compares what the
# script prints between the two with `expected`.
check() {
  local name="$1" path="$2" before="$3" after="$4" expected="$5"
  cases=$((cases + 1))
  mkdir -p "$work/$(dirname "$path")"
  [ -z "$before" ] || printf '%s\n' "$before" >"$work/$path"
  commit_all before
  printf '%s\n' "$after" >"$work/$path"
  commit_all after
  local printed
  printed=$(cd "$work" && "$script" HEAD^ HEAD "$today" 2>&1)
  if [ "$printed" != "$expected" ]; then
    failures=$((failures + 1))
    printf 'FAIL  %s\n  expected: %s\n  printed:  %s\n' "$name" "$expected" "$printed"
  fi
  rm "$work/$path"
}

git -C "$work" init -q
none="no behaviour date but today's, $today"

check 'an earlier date in a new file' new.md '' \
  'The pass runs at half resolution since 2026-12-21.' \
  'new.md: "since 2026-12-21"'
check 'words between, over a line break' source.rs 'fn main() {}' \
  $'// Built into the pass\n// on 2026-12-21.' \
  'source.rs: "Built into the pass // on 2026-12-21"'
check 'a date added inside a paragraph that held others' paragraph.md \
  'Off until 2026-11-02. On since 2026-11-03.' \
  'Off until 2026-11-02. On since 2026-11-03. Halved since 2026-12-21.' \
  'paragraph.md: "since 2026-12-21"'
check 'a clause the paragraph already held once' twice.md \
  'On since 2026-12-21.' 'On since 2026-12-21. Half on since 2026-12-21.' \
  'twice.md: "since 2026-12-21"'
check "today's date" today.md '' 'On since 2026-12-23.' "$none"
check 'an amended date' amended.md '' 'On since the clause amended 2026-12-21.' "$none"
check 'an audit report' docs/audit/m7/sources.md '' 'On since 2026-12-21.' "$none"
check 'a strategy review' docs/audit/strategy/2026-12.md '' 'On since 2026-12-21.' "$none"
check 'a date the branch removes' removed.md \
  'On since 2026-12-21.' 'On.' "$none"

cases=$((cases + 1))
printf 'On since 2026-12-21.\n' >"$work/old-name.md"
commit_all before
git -C "$work" mv old-name.md new-name.md
commit_all after
printed=$(cd "$work" && "$script" HEAD^ HEAD "$today" 2>&1)
if [ "$printed" != "$none" ]; then
  failures=$((failures + 1))
  printf 'FAIL  a renamed file\n  printed:  %s\n' "$printed"
fi

cases=$((cases + 1))
if printed=$(cd "$work" && "$script" no-such-revision HEAD "$today" 2>/dev/null) || [ -n "$printed" ]; then
  failures=$((failures + 1))
  printf 'FAIL  a base that does not exist\n  printed:  %s\n' "$printed"
fi

if [ "$failures" -eq 0 ]; then
  printf 'ok    behaviour-dates  %s cases\n' "$cases"
else
  printf 'FAIL  behaviour-dates  %s of %s cases\n' "$failures" "$cases"
  exit 1
fi
