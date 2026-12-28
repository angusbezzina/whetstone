#!/bin/sh
# A Whetstone script enforcer: a contract Whetstone publishes only gains
# properties. It compares every references/*.schema.json in the working tree
# with the same file at the baseline, and fails naming the file and the path
# of each property the baseline had and the tree has not. A schema that is new
# since the baseline has nothing to compare with.
#
# The baseline is the most recent release tag (v*) reachable from HEAD. Where
# the current directory is not a git work tree, which is how a rule's fixture
# runs, it is the schema files in baseline/ beside references/. Inside a work
# tree baseline/ is never read, so no commit can stand in for the release.
#
# A path is the property's place in the document the schema describes, not in
# the schema: `.data.rules[].id`. Local $refs are followed, `[]` is any array
# item, `.*` any other key, and the branches of anyOf, oneOf, allOf, then and
# else are read as one, so rearranging a schema flags nothing. A property gone
# from one branch and kept in another is therefore not seen, and neither is a
# change of type or meaning. A $defs entry nothing refers to is read under its
# own name, `#/$defs/<name>`.
#
# Exit 0 when nothing is gone, 1 when something is, and 69 (no verdict, never
# a pass) when there is no baseline or a file cannot be read. Needs git and jq.
set -u

no_verdict() {
  echo "$1"
  exit 69
}

for tool in git jq; do
  command -v "$tool" >/dev/null 2>&1 || no_verdict "$tool is not installed"
done

work=$(mktemp -d) || no_verdict "no temporary directory"
trap 'rm -rf "$work"' EXIT

if [ "$(git rev-parse --is-inside-work-tree 2>/dev/null)" = true ]; then
  tag=$(git describe --tags --abbrev=0 --match 'v[0-9]*' HEAD 2>/dev/null) ||
    no_verdict "no release tag is reachable from HEAD, so there is no contract to compare with; fetch the history and tags (git fetch --tags --unshallow, or fetch-depth: 0 in CI)"
  since=$tag
  git ls-tree --name-only "$tag" references/ >"$work/tree" ||
    no_verdict "references/ cannot be read at $tag"
  grep '\.schema\.json$' "$work/tree" >"$work/files"
else
  since="the baseline"
  for file in baseline/*.schema.json; do
    [ -f "$file" ] && echo "references/${file#baseline/}"
  done >"$work/files"
fi
[ -s "$work/files" ] || no_verdict "$since holds no references/*.schema.json"

cat >"$work/gone.jq" <<'JQ'
def properties($root; $at; $seen):
  if type == "array" then .[] | properties($root; $at; $seen)
  elif type == "object" then
    (.["$ref"] | strings | select(startswith("#/")) | . as $ref
      | select($seen | index([$ref]) | not)
      | $root | getpath($ref | ltrimstr("#/") | split("/"))
      | properties($root; $at; $seen + [$ref])),
    (.properties | objects | to_entries[] | select(.value != false)
      | "\($at).\(.key)" as $here
      | $here, (.value | properties($root; $here; $seen))),
    ((.items, .prefixItems) | properties($root; "\($at)[]"; $seen)),
    ((.additionalProperties, (.patternProperties | objects | .[]))
      | properties($root; "\($at).*"; $seen)),
    ((.allOf, .anyOf, .oneOf, .then, .else, (.dependentSchemas | objects | .[]))
      | properties($root; $at; $seen))
  else empty end;
def definitions: . as $root
  | (.["$defs"] | objects | to_entries[])
  | "#/$defs/\(.key)" as $name
  | {name: $name, paths: [.value | properties($root; $name; [$name])]};
def refs: [.. | objects | .["$ref"] | strings];
($old[0] | refs) as $refs
| ([$old[0] | . as $root | properties($root; ""; [])]
   + [$old[0] | definitions | . as $def
      | select(any($refs[]; . == $def.name or startswith($def.name + "/")) | not)
      | $def.paths[]])
- ([$new[0] | . as $root | properties($root; ""; [])]
   + [$new[0] | definitions | .paths[]])
| unique | join(", ")
JQ

status=0
while IFS= read -r file; do
  if [ ! -f "$file" ]; then
    echo "$file is gone; it was a contract at $since"
    status=1
    continue
  fi
  if [ -n "${tag:-}" ]; then
    git show "$tag:$file" >"$work/old.json" || no_verdict "$file cannot be read at $tag"
  else
    cp "baseline/${file#references/}" "$work/old.json" || no_verdict "$file has no readable baseline"
  fi
  gone=$(jq -nr --slurpfile old "$work/old.json" --slurpfile new "$file" -f "$work/gone.jq") ||
    no_verdict "$file cannot be compared with $since: jq could not read it"
  if [ -n "$gone" ]; then
    echo "$file: gone since $since: $gone"
    status=1
  fi
done <"$work/files"
exit $status
