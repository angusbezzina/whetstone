# Whetstone and its hosts: the boundary

Whetstone is a repository's rulebook and the check that enforces it
([README.md](../README.md) states the product). Hosts are whatever acts on
it: an agent session, a GitHub Action, a controller
such as Virgil's Messo. This file says what each side owns and the three
contracts between them. Keeping the line sharp keeps the `wh` binary small
and lets any host use it without code written for that host.

## Who owns what

| Side | Owns | Lives in |
| --- | --- | --- |
| The repository | The rulebook, its history and its review | `whetstone/rulebook.json`, Git, the platform's branch protection |
| Whetstone | Reading and checking the rulebook, running the rules, the findings, the envelope, the dashboard | The `wh` binary |
| Hosts | Memory, tasks, the agent, what to do with a finding | The host |

Whetstone keeps no store, no account, no network service and no
host-specific code. A check's evidence (command output) is written under
`.git/whetstone/` and is never a record.

## The three contracts

### The rulebook file

`whetstone/rulebook.json`, schema `whetstone.rulebook.v1`
([schema](../references/rulebook.schema.json)). It holds:

- `mission`: one statement;
- `principles`: each with an id, a statement and a source, either a
  principle from a pack (pstack's or the one distilled from Matt Pocock's
  skills, both compiled into `wh`, or a repository's own, each pinned to a
  version) or the owner's own;
- `rules`: each with an id, a statement, a rationale, one `strength` (`must`,
  `should`, `tolerate`), one `enforcer` (mechanical or soft `rubric`, which may
  record the criteria that `graduated` and its last `calibration`), optional
  labelled `examples`, a `source`, optional `paths` and `exclude` (absent:
  `**/generated/**`; an entry is a glob, or `{glob, reason, until}`),
  `proof_allowance` on a must rule without proof (`until` and `reason`),
  `review_by` and `review_note` on a should or tolerate rule, `mode` (`tree`,
  or `change`: checked only against a base), what agents may do with its flags
  (`agents_may`, and `edit_budget`: `flagged_lines_only`,
  `same_file_mechanical`, `delete_symbol`, `cross_file`; absent means
  `flagged_lines_only`, person-only widening, invalid on rubric rules; `sweep`
  and `sweep_scope`, their old names, still read), and how a sweep files them
  (`sweep_priority`, `sweep_unsure` and `batch`: `by-file`, `by-crate`); each
  example is `{input, expected: pass|flag, reason}` with an optional `path`
  (the file the input stands for) and, for a command enforcer, an optional
  `fixture` (a repository directory the command runs in, by convention
  `whetstone/fixtures/<rule>/<name>/`) and, when a correction added it,
  `escaped` (the commit it came from, or `patch`);
- `defaults` (optional): what a rule inherits when it flags
  (`when_flagged`), and `review_days`, the days a new should or tolerate rule
  has before a decision is owed (30 when absent);
- `retired`: the ids taken out of the rulebook, each with its reason;
- `require_served` (optional, default false): strict mode, under which
  `wh change --accept` refuses a rulebook in which a principle has no rule
  serving it or a rule serves no principle.

The reader is strict: an unknown field, a duplicate id, an empty statement,
an unknown catalogue principle or a path that leaves the repository is an
error naming the field. The writer keeps a stable layout (entries sorted by
id) so a diff shows only what changed. A revision is the commit that last
touched the file; a rule's digest is the sha256 of its canonical JSON. A
host reads the file directly; it never needs `wh` to do so.

A rule's examples are its fixtures: `wh check --fixtures` runs each against
the rule's own enforcer and reports the rule's proof (`proven`, `failing`,
`no_evidence`, `unknown`, `not_run`; only `proven` is good). An AST example
is parsed in memory; a command example runs in a scratch copy of its
fixture under `.git/whetstone/`, where the report is kept as evidence for
the rule's digest and the fixture's. Proof is computed, never stored in
the file. A must rule needs a flag and a pass example its enforcer can run:
`wh check --ci` and `--fixtures` fail on one that has neither them nor a
live `proof_allowance`.

### findings.json

`wh check --sweep` runs the rules below must and prints a JSON array, one
finding per flag (one per batch for a rule with `batch`) and one per line.
A change-mode rule files nothing; the `--format json` envelope counts its
flags in `data.counts`.

| Field | Meaning |
| --- | --- |
| `fingerprint` | sha256 of rule, repository origin and subject; stable across runs, repeats in one file numbered in source order |
| `subjectDigest` | digest of the flagged content, so a host sees when it changed |
| `class` | the rule's `agents_may`: `discuss`, `confirm_first`, `draft_pr` or `merge` |
| `priority` | the rule's `sweep_priority`, 0 (most urgent) to 4 |
| `sweepScope` | present when the rule sets `edit_budget`: `flagged_lines_only`, `same_file_mechanical`, `delete_symbol` or `cross_file` (absent means `flagged_lines_only`); declares how far an agent's fix may edit while enforcement stays in the host |
| `title` | the rule's statement and where it was flagged |
| `responsibility` | the rule id |
| `principle` | present when the rulebook names the principle the rule serves: its id |
| `unsure` | present when the rule's `sweep_unsure` covers the flag: the reason |
| `sites` | present on a batched rule's finding: every flag in the batch as `{path, line, text}` (the fingerprint's subject is the batch, `subjectDigest` covers every site) |
| `fix` | present when the rule's formatter or linter can rewrite the file: the tool's own diff, which applies with `git apply` (the check never applies it) |

The class bounds a host's reach: `merge` hands a proven fix to the host's own
merge gate when its guards pass, `draft_pr` is a mechanical fix the host
may open as a draft pull request, `confirm_first` needs a person to approve
the exact plan first, and `discuss` only posts and asks. `sweepScope` carries
the rule's `edit_budget` (`flagged_lines_only` when absent). Only a person
widens `agents_may` or `edit_budget`, by changing the rule. Guard
enforcement, custom fixer commands, and consequence/risk-tier policy remain
host-owned. The shape is a contract; new fields are additive and existing ones
never change meaning.

### The JSON envelope

Every command with `--json` returns `whetstone.command-response.v1`
([schema](../references/command-response-v1.schema.json)): `state`
(`success`, `violated`, `unknown`, `unavailable`, `needs_input`,
`needs_decision`, `stale`, `conflict`), `summary`, `evidence`,
`blocking_questions`, `permitted_actions` and `data`. A request with
`--json` never prompts. A failed check's findings each carry a repair route
and the exact `wh check --rule <id>` that rechecks them, so an agent can
repair and recheck in a loop without knowing anything else about Whetstone.

A check also names what is owed on the rulebook itself, each list present
only when it is not empty: `data.unproven_must`, `data.decisions_owed`,
`data.expired_exclusions` and `data.tolerate_slack`. Only the first can
change a verdict, under `--ci` and `--fixtures`. A `wh check --ci` that a
rule's flags fail lists the blocking rules in `data.failed_must`.
`wh explain decisions` gives the facts and a command per outcome for each
rule owed a decision (`data.decisions`).

Bare `wh --json` (and `wh dash --json`) carries the rulebook map in
`data.current`: the same projection the dashboard renders, with each rule's
proof and the `wh` command behind each action. Each rule says what an agent
may do with its flags in `agents_may` (`class`, `label`, `edit_budget`,
`edit_budget_label`), and its `sweep` keeps `class`, `label` and `scope`,
the names a host read before, beside it; its `edit.definition`, which
`wh change --definition` takes back, names only `agents_may` and
`edit_budget`. `wh dash --format markdown`
(and `--detail`) renders the same `PageView` as deterministic, lossless
Markdown even when stdout is piped, so agent Skills display the full hierarchy
verbatim without paraphrasing JSON. Every `wh change` answer
carries `data.command`, the command line that makes it (and
`data.write_command` for a preview), and a rule's preview carries
`data.fixtures` and `data.loop` (the proof, why an example fails, what the
enforcer matches in the repository, and the next step), so an agent can
write a rule and prove it from the envelope alone.

## Rules and enforcers

Every enforcer is mechanical:

- `ast`: a tree-sitter query with an optional `language` (Rust, TypeScript,
  Python); every node captured as `@match` is a violation;
- `lint`: a linter command and the code it must not report;
- `formatter`: a formatter's check command;
- `test`: a test command that must pass;
- `validator`: any command whose exit status is the verdict.

A `test` or `validator` command that exits 69 says it could not reach a
verdict, and the rule is unknown. Unknown is never a pass, at every gate:

- a must rule that reached no verdict blocks the pre-commit and pre-push
  hooks and fails `whetstone/policy` (exit 3), and its annotation gives the
  command's reason;
- a should rule that reached no verdict never blocks and never changes the
  state, like any should result, but it is not counted as holding: the
  summary, the hook's line and `data.no_verdict` name it, and its CI
  annotation is a warning with the reason;
- a sweep files no finding for it and keeps every other rule's findings; a
  change-mode rule's count has state `unknown`;
- the probe before a rule is written refuses it with the reason, so a rule
  that needs a tool is written on a machine that has the tool.

`must` blocks the gate. `should` reports, never blocks, and is what the
sweep runs. How to choose an enforcer is in
[signal-strategies.md](../references/signal-strategies.md).

Rule execution is deliberately narrow: no shell (literal argv, `&&` chains
only), an allowlisted environment (the toolchains' variables, and the
graphical session's `DISPLAY`, `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR`,
`DBUS_SESSION_BUS_ADDRESS` and `XAUTHORITY` for a check that drives a desktop
app), a repository-scoped working directory, and
bounded time and output. A timeout, truncation, missing tool or a query that
compiles for no language is unknown, never a pass. A check where no must rule
ran is not green.

## Gates and team enforcement

Every tool commits and pushes through Git, so the gates sit there.
`wh init --action wire --hooks` installs them, chaining any existing hook,
and `--ci` scaffolds the workflow:

1. **Pre-commit**: `wh check --staged` runs the AST and script rules on the
   staged index only.
2. **Pre-push**: `wh check` for the commits being pushed, against the
   remote's base.
3. **CI**: the required status `whetstone/policy`, run as
   `wh check --ci --base <base> --format annotations` so each flag appears as a
   GitHub annotation beside the code. When it fails on them, it ends with
   `whetstone/policy failed: <rule id>` lines, one per blocking rule, which the
   scaffold copies to the job summary so a host can count them. It enforces the
   committed rulebook and refuses an uncommitted edit to it. On a push to main,
   the scaffold (`assets/ci/whetstone.yml`) also runs the sweep and uploads
   `findings.json` as the `scan-findings` artifact. On a pull request a rubric
   covers, or that puts a principle's trade-off in play, a step after the check
   writes the decision brief (`wh explain --base <base> --format markdown`) to
   the job summary; it needs no added permission, cannot change the status and
   writes nothing on any other pull request. No comment is posted.

The pre-push hook checks exactly what is pushed: it refuses (unknown, with
the reason) when the pushed commit is not checked out or tracked files have
uncommitted changes, so a push of another branch, several refs at once or a
tag on an older commit is refused rather than vouched for. Untracked files
are not part of a push and never count. Command enforcers still run in the
working tree, where an untracked helper can influence them; CI, on a clean
checkout, is the backstop.

Team review of rule changes is the platform's own branch protection
(required review, the required status, no force pushes) with CODEOWNERS on
the rulebook and the workflow. Whetstone keeps no second trust root.

## Changing the rulebook

`wh change` is the editor, and the dashboard calls it for every write:

- `--kind mission|principle|rule --record-id <id> --content ... --rationale
  ... --definition <json>` drafts an edit to the file;
- `--serves <principle id>` on a rule change names the principle the rule
  serves (one the rulebook holds) and writes it as the rule's source;
- `--unproven-until <date> --unproven-reason ...` lets a must rule block
  before its examples prove it; with no rule named, it covers every must rule
  that lacks proof. Without it, `wh change` refuses to make a rule one, and
  `--accept` refuses one made by hand;
- `--review-by <date>` moves a should or tolerate rule's decision date
  (`--review-reason ...` when it moves later), and `--kind defaults
  --review-days <N>` sets the period new rules get;
- `--exclude <glob>` replaces a rule's exclusions, with `--exclude-reason ...`
  and `--exclude-until <date>` to say why and until when; `--renew-exclude
  <glob>` gives one a later last day;
- `--ratchet` lowers each tolerate rule's count, or that of the rule
  `--record-id` names, to what its enforcer finds; a command that fails with
  a status other than 1 gives no count;
- `--graduate <rubric id>=<N>` moves criterion N of a rubric into the hard
  rule `--record-id` names (only a person can when no anchor is carried),
  and `--calibration <file>` records a host's measurement on a rubric;
- `--retire <id> --rationale ...` drafts a retirement, and refuses a
  principle that rules still serve;
- `--require-served true|false` drafts strict mode on or off;
- `--accept [--rationale ...]` commits the file, and only it, with the edits
  and the reasons in the message;
- `--withdraw` restores the file's last commit;
- `--preview` shows the exact effect and writes nothing;
- `--from-text <text>` and `--from-file <file>` compile prose into probed
  drafts where the text names its enforcer, and return the rest as needing
  one. `--from-file` repeats and takes quoted globs over tracked files; each
  candidate carries its file and lines, `data.files` sums each file, and past
  64 candidates `data.continue` (`--start-at <N>`) goes on from the next. A
  command the prose names is returned as `suggested_enforcer` and never run.
  A drafted rule records its sentence in `source.prose`;
  `--source-prose <file>:<line>` records the same by hand, and `--accept`
  names the prose a proven, mechanical rule replaces in `data.superseded`.
  wh never edits prose;
- `--from-finding <fingerprint>` drafts a must rule from a finding that
  keeps coming back;
- `--import-pack <file, URL, or rust, typescript or python>` imports a rule
  pack's principles and AST rules as drafts, or installs a principle pack
  under `whetstone/principles/`. With `--preview` it runs nothing and writes
  nothing, for any pack. `--allow-commands`, which only a person can pass,
  lets a file or URL pack's commands run and its files arrive. `--only <id>`
  and `--map-path <from>=<to>` choose and re-aim what arrives;
- `--export-pack <file>` writes the committed rules as a rule pack
  (`whetstone.rule-pack.v2`), with `--only <id>`, `--keep-paths <rule id>`,
  `--include-paths`, `--with-scripts`, `--with-file <path>`, `--pack-name` and
  `--pack-version`. A rule that needs a script or fixture file is left out,
  and named, without `--with-scripts`.
  With `--preview --json` it returns what each rule needs to travel. With
  `--principles`, it writes the rulebook's own principles as a principle pack
  (`whetstone.principle-pack.v1`) instead.

Every rule a change adds or re-aims is probed first: its enforcer runs once
here, and a rule that cannot be checked is not written without
`--allow-unvalidated`. The exception is reading a pack, which runs no command
until a person consents. `--accept` refuses while a drafted rule runs a file
that is not committed.

`wh init --action agree` drafts the mission, principles and starter rules the
same way. The decision log is the file's Git history: `wh dash --trail`
prints it as a TSV trail (ts, phase, decision, why, evidence, result), the
format pstack's show-me-your-work audit reads, and the dashboard's Changelog
shows the same commits. `wh dash --json` returns that changelog to an
agent, narrowed with `--search`, `--as-of` and `--page-size`.

## What a host does

A host that wants to work a repository's rules:

1. reads `whetstone/rulebook.json` for the mission, principles and rules,
   and cites a rule by its path and commit;
2. before changing files — or before landing an automated sweep PR — asks for
   the decision brief (`wh explain --for <paths>` or `--base <ref>`, JSON or
   `--format markdown`): the covering rules, the principles they serve with
   their reasons and active `yields_to` / `yielded_by` trade-offs, the
   campaigns they serve, the structured rubrics to grade against
   (`data.rubrics`, carrying `rule_digest`, `criteria_digest`, scope,
   criteria, matched paths, and `yields_to`, aligned with `references/rubric-judgement-v1.schema.json`) and,
   for paths no rule reads, a bounded fallback;
3. runs `wh check --json` (including `--ci --base <ref> --json` or
   `--sweep --json`, or reads CI's `whetstone/policy`) and repairs
   each must finding with the recheck command it names, then grades the
   rubrics surfaced in `data.judgement` (carrying `rule_digest`,
   `criteria_digest`, criteria, and `matched_paths`, while keeping mechanical `findings.json` pure and exit
   codes unchanged). When it needs the why, it asks
   `wh explain <rule id or fingerprint>` for the rule, its rationale and
   the principle it serves;
4. runs or downloads the sweep's `findings.json` and acts on each finding
   within its class, keyed by `fingerprint` so a finding it has already
   worked is recognised on the next run;
5. proposes a rule change as an edit to the file in a pull request, never by
   writing anywhere else; a reviewer's correction goes through
   `wh change --from-diff`, which names the rules that already read the
   files (`--append-examples` for a hard rule, `--append-criterion N` for a
   rubric).

Memory, tasks, scheduling and the agent itself stay in the host.

Three hosts ship with Whetstone, and all three use only the contracts above:

- **The agent contract.** `wh init --action wire` writes a short (`<= 25`-line)
  passive compliance block into the repository's `AGENTS.md`. It tells any
  agent to read the decision brief before changing files, then how to check,
  read the envelope, repair, grade the judgement owed, explain a finding and
  turn a review into a rule.
- **The portable Whetstone Skill** (`skills/whetstone/SKILL.md`). A static,
  host-agnostic operator Skill over the 5-command CLI for Claude Code, Codex,
  Cursor, Antigravity, and Gemini CLI. It handles conversational onboarding,
  verbatim rulebook display (`wh dash --format markdown`), hard-rule proving
  loops, soft-rubric authoring/judging, append-only false-positive/miss
  capture, and human governance handoff—while keeping `wh dash` (TUI) and
  `--export` (HTML) focused as deterministic human viewers with TUI form
  expansion frozen.
- **The reusable GitHub Action** (`action.yml`, which runs the hidden
  `wh act`). It works a sweep's `findings.json` by class:
  - a draft pull request per `draft_pr` finding, applying its `fix` when it
    has one;
  - an issue asking for approval per `confirm_first` finding;
  - an issue for discussion per `discuss` finding.

  Running it twice changes nothing new, because it keys each item on the
  finding's fingerprint and subject digest. The CI scaffold runs the Action
  once the repository variable `WHETSTONE_WORK` is `on`. Once
  `WHETSTONE_PAGES` is `on`, it also publishes the read-only rulebook page
  (`wh dash --export`) to GitHub Pages.

## Host-owned effectiveness & calibration contracts

Whetstone remains 100% stateless (no database, no daemon, no model calls, and
no blended health score; `wh act` stays frozen). To let external hosts (Messo,
CI workflows, agent sessions) measure longitudinal **rule value**,
**validation quality** and whether **guidance earns its context** without
storing state in `wh`, three additive host-owned schemas live under
`references/`. No `wh` command reads or writes any of them:

- **[finding-outcome-v1.schema.json](../references/finding-outcome-v1.schema.json):**
  Keyed by `(rule, rule_digest, fingerprint, subjectDigest)`, using a 5-state
  outcome taxonomy:
  - `fixed` — fix merged or violation resolved;
  - `dismissed_fp` — false positive ("rule cried wolf");
  - `dismissed_accepted_risk` — real flag intentionally accepted as risk;
  - `ignored_stale` — unacted or closed without resolution;
  - `unsure_abstained` — parked via `sweep_unsure` or host abstention.
- **[rubric-judgement-v1.schema.json](../references/rubric-judgement-v1.schema.json):**
  Mirrors `data.judgement[]` from `wh check --json`, keyed by
  `(rule, rule_digest, commit, judge_model)` with `criteria: [{index,
  reasoning, answer: "yes" | "no" | "unsure"}]` enforcing reasoning-before-verdict
  so hosts can run held-out calibration (Cohen's kappa, flag precision,
  `unsure` rate, discriminability) whenever a rubric's scope, criteria or judge
  model change. The judgements stay with the host; a person may commit the counts
  per criterion on the rubric with `--calibration`.
- **[guidance-ablation-v1.schema.json](../references/guidance-ablation-v1.schema.json):**
  One blinded ablation of a repository's remaining guidance (the Skill's
  `references/guidance-ablation.md`): the held-out tasks with their rubric and
  probe tests, the prune rule and the commit that recorded it before the
  first run, the conditions (each a commit differing only in guidance text),
  per replicate the files the agent actually opened, the probe results and
  the blinded judge's score with the judge model named, and the outcome per
  text set (`kept` or `pruned`, and why under the rule). The host runs every
  agent and judge; `wh init` only names the recipe once a rulebook is
  committed and guidance remains.

### Native GitHub Forge metrics & feedback boundary

Hosts that work `findings.json` on a Git forge (including repositories using
`wh act` markers) can compute two headline metrics directly from PR/issue
history with zero extra infrastructure:

- **Fix Rate:** `merged / (merged + closed_unmerged)` — measures whether
  developers actually accept and merge a rule's fixes (rule value).
- **Effective False-Positive (EFP) Rate:** `(dismissed_fp + report.quiet) /
  total_acted`, where `report.quiet` is `wh act`'s existing signal of closed
  issues whose flagged code still triggers (a native dismissal signal).
- **Tricorder > 10% EFP trigger:** When a rule's EFP exceeds 10%, audit,
  narrow, or retire it rather than letting developers learn to ignore it.

**Feedback boundary:** When a host records `dismissed_fp` (with `snippet`,
`path`, and `reason`), it closes the loop by opening a draft PR running:

```bash
wh change --kind rule --record-id <rule-id> \
  --add-pass-example '<snippet>' --pass-path <path> --pass-reason '<reason>' \
  --preview --json
```

tightening `--exclude` or the enforcer until fixtures return to `proven`, and
handing off `wh change --accept` to a person. `wh` never writes outcomes to disk
and never accepts its own rulebook edits.
