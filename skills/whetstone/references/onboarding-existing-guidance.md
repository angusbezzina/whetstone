# Onboarding a repository that already has guidance

A repository that already wrote its judgment down (AGENTS.md, CLAUDE.md,
skills, editor rules, CONTRIBUTING, runbooks) onboards from that prose. Each
claim in it lands in one of three buckets:

- **restates code or types**: delete it, citing the code that says it;
- **mechanically enforceable**: turn it into a rule, prove the rule, then
  delete the prose;
- **irreducible judgment**: keep it only if it is short, as a rubric
  criterion or a principle's rationale, which `wh explain --for <paths>` serves only
  where it applies.

The split is fixed. **wh** lists the guidance, compiles it into candidates,
probes and proves rules, records which sentence each rule came from and,
once a rule is accepted and proven, names the lines it replaces. **You** (the
host) decide what restates code, name enforcers, write rubric criteria and
delete prose. **A person** accepts every rule and reviews every deletion. wh
never edits prose and never runs a command it read in prose. Claim status
needs no store: a converted claim is its rule's `source.prose`, and a deleted
claim is a Git diff.

## 1. Inventory

```bash
wh init --json
```

`data.onboarding.guidance` lists tracked guidance files with `bytes` and
`candidates` (agent files first, then the largest), with totals,
`left_out` and `command`, the exact compile command. Show the person the
table.

## 2. Scope

Agree with the person which files to convert first. Root agent guidance
(AGENTS.md, CLAUDE.md, `.agents/*.md`, review checklists) comes before long
runbooks: it loads into every session, so a deleted line there pays most.
Name extra files (a REVIEW.md the inventory does not know) yourself.

## 3. Compile

```bash
wh change --from-file AGENTS.md --from-file '.agents/*.md' --from-file REVIEW.md --preview --json
```

Repeat `--from-file`; a quoted glob matches tracked files. One request takes
64 candidates: when `data.remaining` is above 0, run `data.continue` (the
same command with `--start-at <N>`) until it is 0; no candidate comes back
twice. Read:

- `data.files[]`: per file `bytes`, `candidates`, `drafted`,
  `not_validatable`, `needs_enforcer`, `already_covered` and `skipped` (a
  file over 256 KiB is named, never read in part);
- every candidate's `file`, `line` and `end_line`;
- `data.already[]`: a held rule already runs this check (`record_id`); the
  sentence restates a rule, so it can go once that rule is proven;
- `data.needs_enforcer[]`: the prose and a `preview` command to complete;
  with `suggested_enforcer`, the prose names a command. **wh did not run
  it**: prose names commands that are not checks (a dev server, a release
  step, a command it forbids). Draft it only if it really is the check.

The splitter finds list items and sentences with rule words. It misses
claims without them ("Nothing depends on the sibling checkout"): read the
files yourself too, and draft those with `--source-prose`.

## 4. Sort every claim

For each candidate, and each claim you found by reading:

| Bucket | Do | Evidence |
| --- | --- | --- |
| Restates code, types, tooling or the rulebook | Propose deleting it | The file and symbol (or tool) that already says it; a person confirms |
| Enforceable | Draft one narrow rule per check, with a flag and a pass example and `--source-prose <file>:<line>` | The rule's proof |
| Judgment | Keep it short, as a `--criterion` on a should rubric or a principle's `--rationale`, or leave it in place | None: it stays prose |

Draft an enforceable claim:

```bash
wh change --kind rule --record-id rule.<name> --content "<what must hold>" \
  --rationale "<why>" --strength should --serves <principle-id> \
  --path '<glob>' --ast '<query with @match>' --language <rust|typescript|python> \
  --flag-example '<code it flags>' --flag-path <file> \
  --pass-example '<code it passes>' --pass-path <file> \
  --source-prose AGENTS.md:<line> --preview --json
```

`--source-prose <file>:<line>` (or `<file>:<line>-<end>`) records the
sentence in the rule's `source.prose`, exactly as `--from-file` does, whether
the rule also serves a principle or not. A sentence that holds several
checks becomes several rules, each naming the same line.

## 5. Accept and prove

The person accepts:

```bash
wh change --accept --json
wh check --fixtures
```

`data.superseded[]` names, for each accepted rule that came from prose, is
mechanical and is proven by its examples: `file`, `line`, `end_line`,
`prose` and `rule`. `data.unproven_prose[]` names the prose rules left out
and why (a rubric, or examples that do not prove it yet): their prose stays.

## 6. Delete

In one change the person reviews, delete:

- each `data.superseded` sentence. With `shares_lines: true` other prose is
  on those lines: delete the sentence, not the lines. With `stale: true` the
  lines no longer say it: find it by its text (`now_at` when wh found it)
  and never delete by line number;
- each restated sentence the person confirmed, citing the code;
- nothing else. **Prose whose rule is unproven, and a rubric's prose, are
  never grounds for deletion.**

Run the repository's own checks on the result: it may have rules about its
guidance (a size budget, a freshness check).

## 7. Hold it, report, and recommend the ablation

Hold what is left with the prose budget, so guidance only shrinks:

```bash
wh change --template prose-budget --param 'paths={AGENTS.md,.agents/*.md}' --param bytes=8192 --preview --json
wh change --template prose-budget --param 'paths={AGENTS.md,.agents/*.md}' --param bytes=8192 --strength tolerate --tolerate <files over today>
```

The unit is files over the per-file budget; the count only falls and the
rule turns must at zero.

Report what happened to every claim: converted (rule id), deleted as
restated (the code that says it), kept as judgment (where), or kept
unconverted (why). Bytes before and after.

Then recommend, as the next step, measuring whether the remaining prose
earns its place: the blinded [guidance ablation](guidance-ablation.md). It is
optional; say what it costs (about twelve agent runs per task, plus
judging) before the person decides. `wh init` names it too once a rulebook is
committed and guidance remains.
