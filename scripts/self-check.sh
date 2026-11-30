#!/usr/bin/env bash
# Whetstone checks itself: the required CI check (`wh check --ci`) over the
# whole tree, against the must rules in Whetstone's own committed rulebook
# (whetstone/rulebook.json), then the rules' own fixtures
# (`wh check --fixtures`). Fails on any must finding, on evidence that is
# not a pass, when no must rule ran, and when a must rule is not proven by
# its examples.
#
# Usage: scripts/self-check.sh <whetstone binary>
set -euo pipefail

bin=$(cd "$(dirname "${1:?usage: scripts/self-check.sh <whetstone binary>}")" && pwd)/$(basename "$1")
cd "$(git rev-parse --show-toplevel)"

result=$("$bin" check --ci --json) || true
echo "$result" | jq -r '.data.gates[]? | "  \(.state) \(.strength) \(.id): \(.summary)"'
if ! echo "$result" | jq -e '
  .state == "success" and
  ([.data.gates[]? | select(.strength == "must")] | length) > 0
' >/dev/null; then
  echo "$result" | jq -r '.summary' >&2
  exit 1
fi

fixtures=$("$bin" check --fixtures --json) || true
echo "$fixtures" | jq -r '.data.gates[]? | "  \(.proof) \(.strength) \(.id) (fixtures)"'
echo "$fixtures" | jq -r '"  fixtures: \(.data.fixture_seconds // 0 | . * 10 | round / 10)s"'
if ! echo "$fixtures" | jq -e '
  ([.data.gates[]? | select(.strength == "must")] | length) > 0 and
  all(.data.gates[]? | select(.strength == "must"); .proof == "proven")
' >/dev/null; then
  echo "$fixtures" | jq -r '.summary' >&2
  exit 1
fi
