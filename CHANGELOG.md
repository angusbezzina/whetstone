# Changelog

All notable changes to Whetstone are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

This log starts with the rebuilt product. Release notes for the previous
product line (0.1.0 to 0.12.0) are in Git history: `git show 1b7fd8c:CHANGELOG.md`.

## [Unreleased]

## [0.31.0] - 2026-12-28

### Added

- **Must rules without proof are named.** `wh check` lists each must rule
  that lacks a flag or a pass example its enforcer can run in one
  `Unproven:` line and in `data.unproven_must`, with the command that proves
  it. A command rule's prose example does not count: it needs a fixture, or a
  path for a `whetstone/checks/` script.
  `--unproven-until <date> --unproven-reason <why>` lets one block unproven
  until a day (`proof_allowance` on the rule; `none` clears it), and with no
  rule named covers every such rule. The allowance goes when the rule gains
  both examples or stops being must.
- **A decision date on every rule that does not block.** A new should or
  tolerate rule gets `review_by`, 30 days on or the rulebook's own
  `defaults.review_days` (`wh change --kind defaults --review-days <N>`).
  `--review-by <date>` sets it, and moving it later needs `--review-reason`,
  which an earlier date clears.
  Rules already in a rulebook are given no date. Past it, a check ends with
  `Decision owed: …` and carries `data.decisions_owed`; its verdict never
  changes.
- **`wh explain decisions`.** For each rule owed a decision, the raw facts
  and one command per outcome: promote, tighten, extend or retire, and renew
  or drop an expired exclusion. `--history <N>` also replays each rule and
  `--format markdown` prints it for a page. `wh dash` lists the same rules
  under Decisions on Home and drafts the outcome chosen. The map's header
  gives up to four counts side by side, each only when it is not zero: must
  rules without proof, rules past their review date, retired entries and
  rubric criteria.
- **Exclusions with a reason and a last day.** `--exclude-reason <text>` and
  `--exclude-until <date>` go with `--exclude`; `--renew-exclude <glob>`
  gives one a later day and leaves the others alone. A check names those past
  their day (`Expired:`, `data.expired_exclusions`); they still exclude.
- **What a rule caught, how it was fought and what escaped it.** `wh explain
  <rule>` adds three raw counts to `data.trajectory`, never combined:
  `caught` (commits among the last 50 whose flag a later commit fixed, or
  null when a replay cannot tell),
  `fought` (exclusions, narrowing edits, inline suppressions) and `escapes`
  (examples a correction added). An example `--from-diff` appends records the
  commit it came from in `escaped`.
- **Which rules failed CI.** A `wh check --ci` that a rule's flags fail lists
  the blocking rules in `data.failed_must`, and `--format annotations` ends
  with one `whetstone/policy failed: <rule id>` line for each. The scaffolded
  workflow copies those lines to the job summary. A must rule that fails CI
  for lack of proof gets an `::error` on the rulebook instead.
- **`wh change --ratchet`.** Lowers each tolerate rule's count, or that of the
  rule `--record-id` names, to what its enforcer finds, and never raises one.
  A command's count is believed only when it exits 1; any other failure is
  `not_measured`. A check that finds fewer breaks than a rule holds says so
  (`Ratchet:`, `data.tolerate_slack`). A commit that raised a count outside
  `wh change` is marked `rose` in `tolerate_history`.
- **Graduate a rubric criterion.** `wh change --kind rule --record-id <hard
  rule> --graduate <rubric>=<N>` moves a criterion into a hard rule, held or
  drafted in the same request. Anchors that name a file join its examples,
  which must prove it; prose anchors are reported and left behind. When no
  anchor is carried, only a person can graduate the criterion. The rubric
  records what `graduated`, with how many anchors, and may then hold fewer
  than three criteria; the last to leave retires it.
- **Record a rubric's calibration.** `--calibration <file>` writes what a
  host measured, in whole counts per criterion. `wh explain <rubric>` gives
  each criterion's anchors and says whether the calibration is `never`,
  `stale` or `current`. Rubrics are handed out with a `criteria_digest`; a
  file that gives it is refused once the scope or criteria changed. Whetstone
  still runs no judge.
- `wh check --history` says why a rule cannot be replayed in
  `not_replayable`: `enforcer_kind`, `command_not_self_contained` or
  `tool_missing`.

### Changed

- **`wh check --ci` fails on a must rule without proof.** A must rule that
  lacks a flag or a pass example its enforcer can run, and holds no allowance
  or one whose last day is past, now fails the check. It fails `wh check
  --fixtures` too. The commit and push hooks only name it. To adopt this on an
  existing rulebook, give every such rule a dated allowance in one commit,
  then add the examples before the day:

  ```bash
  wh change --unproven-until 2027-03-31 --unproven-reason 'Adding examples rule by rule.'
  wh change --accept
  ```

- **`wh change --export-pack` leaves script files out.** A pack no longer
  carries the script and fixture files its rules need, nor those rules,
  unless you pass `--with-scripts`. The summary and `data.left_out` name each
  rule left out. To export what you did before, add the flag:
  `wh change --export-pack <file> --with-scripts`. Import is unchanged.
- **`wh change` refuses to make a rule an unproven must.** A new or promoted
  must rule, or one the request takes the proof from, needs a flag and a pass
  example its enforcer can run, or an allowance; `--allow-unvalidated` no
  longer waives this, and `--accept` refuses the same made by hand. A rule
  the rulebook already holds so can still be edited in other ways. Prose,
  findings and packs leave such rules out and list them in
  `data.lacks_proof`. A starter rule, or a rule of a built-in pack, that
  lacks proof is drafted with an allowance for the review period.
- A tolerate rule that reaches zero without examples is written as must with
  an allowance for the review period, where it used to be refused.
- **Fought, not followed** now also names an AST or script rule: at least two
  commits narrowed it after it was written, and the exclusions added since
  take more files out of its scope than it still reads.

### Fixed

- `wh check --history` counted a commit where a script reached no verdict as
  not flagged. Such commits are now in `commits_no_verdict` and left out of
  the flag rate.
- Accepting a change to the rulebook's defaults alone left the commit's
  subject unfinished; it now names the defaults.

### Adopting

- A `wh` older than this release refuses a rulebook that uses any new field:
  `proof_allowance`, `review_by`, `review_note`, `defaults.review_days`, an
  exclusion with a reason, `escaped`, `graduated` or `calibration`. The first
  should or tolerate rule you add writes one, so move every pinned `wh` (CI,
  hooks, teammates) to this release first. A rulebook that uses none of them
  reads and writes as before.
- `wh init --action wire --ci` leaves an existing workflow alone. To get the
  failed rules in the job summary, copy the `Failed rules` step and the
  `| tee` on the check from `assets/ci/whetstone.yml`.

## [0.30.0] - 2026-12-14

### Added

- **`wh check --exclude-rule <id>`.** Repeatable flag to omit named rules
  from a check without listing every remaining rule; rejects unknown IDs and
  overlap with `--rule`. The `--rule` filter limit is raised from 64 to 1024.

### Changed

- **`wh check` runs rules at once.** A check runs up to one rule per core,
  at most eight, and reports them in the same order as before, so its output
  does not depend on how many ran together. `wh check --jobs <n>` sets the
  number; `--jobs 1` runs them one after another. A check's wall time falls
  from the sum of its rules to about its slowest rule.
- **Slowest rules dispatch first (LPT).** Prior per-rule timings are cached
  atomically under `.git/whetstone/` and used to start slow rules first on
  subsequent parallel checks while keeping output strictly in rulebook order.
- **`wh check --fixtures` and CI touched-rule fixtures run in parallel.**
  Rule fixtures and independent command examples share the `--jobs` budget,
  write fixture evidence atomically, and preserve exact rule and example
  ordering.
- **Single-pass AST parsing and cached file reads.** Working-tree reads in
  `FileSet` are cached per check, and selected AST rules share a parallel
  per-file pass that parses each in-scope file at most once per language.
- **Fewer repository walks and batched base-revision suppression reads.**
  `wh check` builds the repository `FileSet` at most once per run (reused by
  selection, gates, suppressions and retire candidates) and shares one
  `git ls-tree` + `git cat-file --batch` pass across all in-scope lint rules
  when checking against `--base`.
- **Evidence no longer grows without bound.** After a check, the evidence
  of all but the newest 200 runs under `.git/whetstone/` is removed. A run
  changed in the last two hours is never removed, since another check may
  still be writing it.

### Fixed

- Removed a needless closure borrow in `src/service/change.rs` flagged by
  Clippy under newer Rust toolchains.

## [0.29.0] - 2026-12-11

### Added

- **Rulebook defaults for what happens when a rule flags.** A rulebook may
  hold `defaults.when_flagged` with `agents_may`, `edit_budget` and
  `priority`. A rule that names none of its own inherits the default, and
  failing that the built-in value (`discuss`, `flagged_lines_only`, `2`). A
  rubric never inherits `merge` (a `merge` default gives it `draft_pr`) or
  an edit budget. Set them with `wh change --kind defaults --agents-may
  <class> --edit-budget <budget> --priority <0-4>`, through the usual draft
  and accept; only a person widens them. The value `default` clears one,
  on the defaults or on a rule (`wh change --kind rule --record-id <id>
  --agents-may default`).
- **A Defaults page in `wh dash`.** `T` on Home opens what a rule inherits,
  with Whetstone's built-in values dim and tagged `built-in`; Enter on a row
  edits it. Every When flagged picker opens with `Use default`.
- `findings.json` carries `agentsMay` and `editBudget` beside `class` and
  `sweepScope`, which keep their meaning. Each rule in `data.current` and
  `wh explain <rule id>`'s `data.rule` carries `when_flagged`: each value as
  it resolves and `from` (`rule`, `defaults` or `built_in`). `data.current`
  and `wh explain purpose` carry the rulebook's `defaults`.

### Changed

- **One `when_flagged` block per rule.** `agents_may`, `edit_budget`,
  `priority` (was `sweep_priority`), `batch` and `unsure` (was
  `sweep_unsure`) sit together under `when_flagged`, written only when a
  rule names one of them. A value stated both ways is refused, naming both.
  `edit.definition` carries the block.
- **A sweep is now a scan.** `wh check --scan` emits findings; `--sweep`
  still works, unlisted. The CI scaffold's job is `whetstone/scan` and runs
  `wh check --scan`. A script still reads `WH_MODE=sweep` in a scan, and a
  scan's `data.selection.mode` is still `sweep`, so scripts and hosts that
  compare against it keep working.
- **When flagged, in `wh dash`.** The rule grid's Agents may row is now
  When flagged; a value the rule inherits is dim and tagged `· default`,
  and when it inherits all three the row is one line. `--sweep-priority` is
  now `--priority`; the old flag still works, unlisted.

### Adopting

- The flat names (`agents_may`, `sweep`, `edit_budget`, `sweep_scope`,
  `sweep_priority`, `batch`, `sweep_unsure`) and `--sweep` still read. The
  first `wh change` rewrites every rule's flat fields into `when_flagged`.
- An older `wh` cannot read a rewritten rulebook: bump every pinned version
  (CI scaffold, hooks, teammates) before the first change.
- A reader of the rulebook outside `wh` reads `when_flagged.agents_may` (and
  the block's other members), not the flat names.
- A rule digest changes when its flat fields are rewritten into the block.
  A rule pack sealed with the flat names still verifies.

## [0.28.0] - 2026-12-10

### Added

- **A rule's script, in `wh dash`.** On a rule that runs a
  `whetstone/checks/` script, `O` opens the script as a page of its own,
  with line numbers; long lines are reached with `<` `>`, and Left or Esc
  returns to the rule. In an editable dashboard, `E` on that page opens the
  script in your editor (`$VISUAL`, then `$EDITOR`, then `vi`); back in the
  dashboard it says whether the file changed, so you know to press `F` on
  the rule to run its test cases again.
- **Edit a rule from the row you are reading.** On a hard rule's page, `↑`
  `↓` select the Enforces, Check, Scope, Except and Agents may rows, and
  Enter edits the selected one: the strength picker, the Agents may picker,
  or the edit form opened on that field. Read-only dashboards have no
  selection; the arrows scroll.
- Each rule in `data.current` and `wh explain <rule id>`'s `data.rule`
  carries `check.script`, the `whetstone/checks/` script the rule runs,
  when it runs one.

### Changed

- **A hard rule's page in `wh dash` reads as one grid.** Labels sit in a
  14-column rail. Check names the kind and then, dim and in brackets, the
  command (`Script (whetstone/checks/x.sh)`). Scope lists one path per line
  when there are several and shows how many files it matches (`src/** · 12
  files`); a scope that matches nothing says so in its own row, and the
  separate Matched row is gone. Except lists its paths the same way. Agents
  may says in words what an agent may do and how far it may edit, with the
  names, the finding priority and any batching beside them; a must rule,
  which files no finding, shows it under Metadata (`D`) instead, beside the
  rule's mode. The footer offers `↑↓ Select` and `Enter Edit Row`; `S` and
  `W` still work and stay in the help.
- **When a rule last flagged is part of the grid,** above Test Cases and
  date first (`Dec 3 · a1b2c3d · add a debug print`, with the year when it
  is not this one). While the history is read the row says `Checking the
  last 50 commits…`, so Test Cases never moves down under you.
- **`wh explain <rule>` and `wh dash` say when a script rule last flagged,**
  as they do for an AST rule: only the commits that touch the rule's scope
  run the script. A replay that takes more than 3 seconds gives the `wh
  check --rule <id> --history 50` command instead.
- **Home's category rows show the category's statement only.** Owners are
  on the category's own page and Home's search still finds a category by
  its owner.

- **`wh dash` uses the terminal's full width.** The sheet is no longer capped
  at 108 columns and centred: lists, tables and rules span the terminal, so
  statements are cut less often; a paragraph of prose stays at most 104
  columns wide.
- A rule's `sweep` is now `agents_may`, and its `sweep_scope` is now
  `edit_budget`: the field says what an agent may do with the rule's flags.
  The rulebook file says `agents_may` and `edit_budget`, and a file that
  says `sweep` or `sweep_scope` still reads; the writer writes the new names
  on the next change. A rule that names one field under both names is
  refused. A `wh change` request, a `--definition` and a rule pack take the
  old names too, and an exported pack writes the new ones. `wh change`
  takes `--agents-may` and `--edit-budget`, with `--sweep-class` and
  `--sweep-scope` as hidden aliases. Each rule in `data.current` and in `wh
  explain <rule id>`'s `data.rule` gains `agents_may` (`class`, `label`,
  `edit_budget`, `edit_budget_label`), and the envelope keeps `sweep` with
  its `class` and `scope` beside it; `wh explain --for` keeps `sweep_scope`
  beside the new `edit_budget`. A rule's `edit.definition`, which `wh change
  --definition` takes back, says only the new names. `wh dash` shows an
  `Agents may` row, set with `W`. `sweep_priority`, `sweep_unsure`, `wh
  check --sweep` and `findings.json` (`class`, `sweepScope`) are unchanged.

### Fixed

- **`wh dash`, `wh check` and bare `wh` were slow on a large repository.**
  Counting the files each rule covers compiled every rule's path patterns
  again for every file, twice. The patterns are now compiled once per rule:
  on a repository of 18,000 files and 77 rules the dashboard's data loads in
  about 2 seconds, down from 10, with the same output.
- **`wh dash` hid text on a short terminal.** The view snapped back to the
  selected row on every frame, so Page Up, Page Down and the arrow keys at
  either end of a list did nothing: text above the first row (a purpose, a
  principle's or rule's statement) and below the last (a rubric criterion's
  examples) could not be reached. The view now follows the selection only
  when it moves, the arrow keys scroll past the first and last row, Home
  opens on its lists when the terminal is too short for the whole page, and
  the footer says `↑ More` or `↓ More` in place of `↕`.

### Adopting

- A `wh` older than this release cannot read a rulebook once it is
  rewritten with `agents_may` or `edit_budget`. Move every pinned `wh` (CI,
  hooks) to this release before changing a rule.
- A rule that sets either field gets a new digest. A tool that reads
  `"sweep"` straight from `whetstone/rulebook.json` must read `agents_may`
  (and `edit_budget` for `"sweep_scope"`).

## [0.27.0] - 2026-12-10

### Added

- **Onboarding from the guidance a repository already has:**
  - `wh init --json` lists tracked guidance in `data.onboarding.guidance`
    (AGENTS.md, CLAUDE.md and GEMINI.md at any depth, `.agents/*.md`,
    CONTRIBUTING.md, SKILL.md, `.cursor/rules`, `*.mdc`,
    `.github/copilot-instructions.md`, `.github/instructions`, Markdown under
    `docs/`): each file's `bytes` and `candidates`, totals, `left_out` and the
    exact `wh change --from-file ... --preview` command. Vendored trees,
    fixtures, untracked files and skills `skills-lock.json` installed from
    elsewhere are skipped, a symlinked CLAUDE.md is counted once, and the
    guided setup screen shows the totals. Once a rulebook is committed and
    guidance remains, `wh init` names the optional ablation recipe.
  - `wh change --from-file` repeats and takes quoted globs over tracked
    files. Every candidate carries `file`, `line` and `end_line`;
    `data.files[]` sums each file (`bytes`, `candidates`, `drafted`,
    `not_validatable`, `needs_enforcer`, `already_covered`, `skipped`), and a
    file over 256 KiB is named and skipped, never read in part. Past 64
    candidates, `data.found`, `data.remaining` and `data.continue` page the
    rest (`--start-at <N>`); no candidate comes back twice. The terminal
    shows the same table.
  - A rule drafted from prose records the sentence in `source.prose`
    (`path`, `line`, `end_line`, `text`); `--source-prose <file>:<line>`
    records the same on a hand-drafted rule, alongside `--serves`.
    `wh explain <rule>` prints `From:` and the dashboard's rule view shows it.
  - `wh change --accept` (and its `--preview`) returns `data.superseded`: for
    each accepted rule with a prose source, a mechanical enforcer and
    examples that prove it, the file, lines, prose and rule id, marked
    `stale` (with `now_at` when found elsewhere) when the lines no longer say
    it. `data.unproven_prose` names the prose rules left out and why. wh
    never edits prose.
  - The `prose-budget` template drafts a `whetstone/checks/` validator that
    flags each guidance file over a per-file byte budget, held at tolerate
    so the count only falls.
  - `references/guidance-ablation-v1.schema.json`: a host-owned record of a
    blinded guidance ablation, with a worked example; no `wh` command reads
    or writes it. The Skill gains an existing-repository onboarding path and
    the ablation recipe.

### Changed

- Prose compilation no longer runs a command the prose names to probe it
  (a repository's guidance names dev servers, release steps and commands it
  forbids): such a candidate comes back in `needs_enforcer` with
  `suggested_enforcer` and a preview a person runs on purpose.
- Each sentence compiled from a paragraph carries its own line, not the
  paragraph's first line, and generated blocks (`<!-- generated -->` to
  `<!-- end generated -->`) are skipped.
- A drafted rule that runs a held rule's script under another invocation
  (`sh x.sh`, `bash x.sh`, `./x.sh`) counts as the same check.

## [0.26.1] - 2026-12-10

### Added

- **Interactive sweep & rubric scope configuration in `wh dash` TUI:**
  - The Single Rule page now displays sweep class, `sweep_scope`, priority
    (`P0`–`P4`), batch mode (`by-file` / `by-crate`), and `sweep_unsure`
    clauses directly for mechanical rules, and displays matched file counts
    (highlighting `0 files in scope` scope rot) plus pre-land diff
    applicability for soft rubrics.
  - Press `W` on a mechanical rule page for quick pickers covering sweep class,
    `sweep_scope`, sweep priority, and batching, or `E` to edit them (plus
    rule/rubric `paths` and `exclude`) inline. Every edit routes strictly
    through `CommandService` (`wh change`), respects `--read-only`, and
    surfaces clear refusals for invalid combinations (such as sweep settings on
    a rubric or `merge` on an unproven rule).
  - `SweepView` now carries `batch` alongside `scope`, `RuleView` carries
    `files_in_scope`, and `wh dash --format markdown` and `wh dash --export`
    static HTML render the same sweep, unsure, matched-scope, and pre-land
    truth.

## [0.26.0] - 2026-12-10

### Added

- **Declarative `sweep_scope` edit budgets on rules and `sweepScope` in
  `findings.json`:** rules now accept an optional `sweep_scope` enum
  (`flagged_lines_only`, `same_file_mechanical`, `delete_symbol`, `cross_file`;
  absent means `flagged_lines_only`), set via `wh change --sweep-scope <scope>`
  or `ChangeDefinition::Rule`. Only a person may widen `sweep_scope` (an agent
  may keep or narrow it, and agent-run rule pack imports strip budgets wider
  than `flagged_lines_only`); rubric rules refuse `sweep_scope`. `wh check
  --sweep` emits `sweepScope` on each finding when declared and omits it when
  absent so existing `findings.json` snapshots remain byte-identical. `PageView`
  (`wh dash --json`), `wh dash --format markdown`, `wh dash` TUI details,
  `wh dash --export` static HTML, `wh explain <rule>`, and rule diffs all
  project `sweep_scope`. Guard enforcement, custom fixers, and risk policy stay
  host-owned.
- **Structured soft-rubric and trade-off pre-land output:** `wh explain --base
  <ref> --json` (and `--for <paths> --json`) now emits `data.rubrics[]` (each
  with `id`, `rule`, `rule_digest`, `scope`, `criteria`, `matched_paths`,
  `yields_to`, and chain metadata aligned with
  `references/rubric-judgement-v1.schema.json`) and adds `digest` (and
  `sweep_scope` when set) to `data.rules[]`. `wh check --ci --base <ref> --json`
  and `wh check --sweep --json` now surface applicable rubrics in
  `data.judgement[]` (with `rule`, `rule_digest`, `matched_paths`,
  `files_in_scope`, and `yields_to`) and active `yields_to` trade-offs in
  `data.tradeoffs[]` while keeping mechanical `findings.json` pure and exit
  codes unchanged.
- **Improved glob path matching for rules and rubrics:** `entry_point_matches`
  now supports brace alternatives (`{ts,tsx}`, `apps/{web,api}/**`), `?`
  wildcards, trailing slashes on globbed directory patterns (`src/**/`),
  leading `./` normalization, and embedded `**` segments (`src/**.rs`),
  preventing false zero-scope results across `wh explain`, `wh check`,
  `wh probe`, and coverage checks.

## [0.25.0] - 2026-12-09

### Added

- **Several owners on a rulebook category:** a category now holds an ordered,
  unique list of up to 16 opaque owner handles, any one of whom may answer.
  `wh change --kind category --record-id <id> --owner @a --owner @b` replaces
  the category's owners in the order given, `--owner none` clears them, and
  omitting `--owner` keeps the current list; duplicate handles, empty handles,
  `none` combined with another handle, or more than 16 handles are refused
  before writing. In `whetstone/rulebook.json`, a single-owner category keeps
  writing `"owner": "<handle>"` byte-for-byte unchanged, two or more owners
  write `"owners": [...]`, and legacy `"owner"` keeps reading. Compatibility:
  a binary older than this release refuses a rulebook whose category uses
  `owners`; single-owner rulebooks are unaffected.
- **Emitted `owners` across contracts and rubric judgement:** every record
  that carries `owner` (`findings.json`, `wh explain --for`/`--base`,
  `wh explain <principle|rule>`, and `wh dash --json` / bare `wh`) now carries
  `owners` (the full ordered list) beside `owner`. Each `wh check --json`
  `data.judgement` entry also carries `category`, `owner`, and `owners` so a
  host can route a rubric question to any owner without a second call.
- **Human surfaces show and edit every owner:** the interactive `wh dash` TUI
  (category views, search, inline form, and `$EDITOR` draft), `wh dash --format
  markdown`, `wh explain` text and `--format markdown`, the bare `wh` map, and
  `wh dash --export` static HTML all display every owner in order, and the TUI
  category form accepts comma-separated handles (blank clears).

### Deprecated

- The singular `owner` field in `findings.json` and the command envelope is
  the category's first owner and is kept for at least one release for
  compatibility; hosts should read `owners` and route to any of them.

## [0.24.0] - 2026-12-08

### Added

- `wh change --from-diff <commit>` offers the draft of a new rule when no
  rule reads the corrected files: the summary says so, and
  `data.draft_rule.command` (first in `permitted_actions`) is a
  `wh change --kind rule ... --preview` with the diff's removed lines as
  flag examples, its added lines as pass examples, each at its file, and
  `--path` set to the diff's files. What only the author can say (the id,
  the statement, the reason, the principle, the strength and the enforcer)
  is a `<...>` placeholder; nothing is guessed. A diff that only adds lines
  drafts its pass examples and says the flag example is the author's to
  add. The first 8 hunks are taken, as `--append-examples` takes them.
  Output for a correction a rule already reads is unchanged.
- The rules worth retiring are named, each with one mechanical reason and
  the `wh change --retire` command a person runs: a **duplicate** (it runs
  the same enforcer over the same files in the same mode as another rule,
  so every break is reported twice), **scope rot** (it reads no file, so
  it cannot flag) or **fought, not followed** (a lint rule whose exact-code
  inline suppressions in scope outnumber the files in scope that carry
  none). `wh check` ends with one `Worth retiring:` line, `wh
  dash` and the bare `wh` map carry one Health item, and `wh explain <rule>`
  gives the reason; the JSON is `data.retire_candidates` (in
  `data.current` for `wh dash` and bare `wh`). A candidate never changes a
  verdict and never enters `findings.json`, and nothing is said when there
  are none. The scope-rot Health item is folded into this one.
- `wh change` refuses a rule draft that would run the same check as a rule
  the rulebook holds, naming that rule; `--from-text`, `--from-file` and
  `wh init --starter` skip such a rule by name instead of drafting it. A
  `whetstone/checks/` script that reads `$WH_RULE` checks each rule apart,
  so rules sharing one are not repeats.
- When a rule last flagged, so an owner can see which rules do the work.
  `wh explain <rule>` replays an AST rule over the last 50 commits (the
  Git history replay `wh check --history` uses, no store) and prints
  `Last flagged: <sha> (<date>) <subject>`, or `Last flagged: not in the
  last N commits.`; a `whetstone/checks/` script is not replayed, and the
  line names `wh check --rule <id> --history 50` instead. The JSON is
  `data.last_flagged` (`state` `flagged`, `not_flagged` or
  `not_replayed`). `wh check --history` carries the newest flagged commit
  as `last_flagged` on each report. `wh dash` shows the same as one line at
  the bottom of a rule's own view, replayed when the view opens rather than
  as the dashboard starts. Nothing is said for a lint, formatter, test or
  rubric rule, outside Git or in a shallow clone. It is information only:
  it never changes a verdict, never makes a rule worth retiring and never
  runs at a gate.

### Changed

- A finding for one flag names the flagged line in its `title`
  (`Prefer logging to print. (src/app.py:3)`), so two flags of one rule in
  one file no longer share a title. The fingerprint still rests on the path
  and the flag's order in it, so a line that moves keeps its finding; a host
  that shows a stored title shows the line the finding was first seen at. A
  batched or tolerate rule's finding is unchanged.

### Fixed

- `wh explain <fingerprint>` on a finding a retired rule raised names the
  rule and the reason it was retired, with or without `--findings`, where it
  used to say no rule produces the finding.
- `wh change --import-pack` skips a pack rule whose check the rulebook
  already runs under another id (the same enforcer, paths in any order,
  exclusions as the rule applies them, and mode, unless the check is a
  script that reads `$WH_RULE`) and names the rule that holds it in
  `data.skipped`, so one command no longer runs twice at every gate.
- A check result that lists only the first 256 of a rule's findings in
  `data.report.results[].findings` says so in its summary, with the total
  and the number left out. `data.findings` still carries every finding.

## [0.23.1] - 2026-12-07

### Changed

- **Whetstone's own rulebook carries its owner's judgment:** the purpose is
  the README's goal, with one campaign, the owner's principles `simple` and
  `versatile`, the three trade-offs `planning/direction.md` settles, a must
  rule against a network client or database crate in `src/`, and a
  four-criterion rubric for the command surface and the contracts. The `wh`
  binary behaves as in 0.23.0.

### Fixed

- The build passes clippy on the current stable toolchain (a `format!` with
  no arguments in `wh change --from-diff`), so CI on main is green again.

## [0.23.0] - 2026-12-07

### Added

- **Selective decision brief (`wh explain --for <paths>`, `--base <ref>`,
  `--format markdown`):** the brief for a change now carries, beside the
  covering rules, the principles they serve with their rationale
  (`data.principles`, each with its `yields_to` and, for a trade-off whose
  yielding principle is not briefed, `yielded_by`), the active campaigns
  they serve or that a covering rule measures (`data.campaigns`), and, for a
  path no rule reads, the purpose and at most seven principle statements
  (`data.fallback`). Adding to the rulebook what nothing in scope leads to
  leaves the brief unchanged. `--base <ref>` briefs every path changed since
  a branch or commit and asks for input on a ref it cannot read;
  `--format markdown` prints the same view (`src/projection/brief.rs`) as
  deterministic Markdown, trade-offs first, even when piped.
- **Judgement owed:** when a rubric covers a checked path, `wh check` (and a
  hook that lets the commit or push through) ends with one line naming the
  rubric rules and the exact `wh explain … --format markdown` command, which
  is also added to `permitted_actions`. Nothing changes when no rubric is in
  scope, and states, exit codes and annotations are unchanged.
- **Decision brief in the pull request's job summary:** the scaffolded
  workflow writes the Markdown brief to `$GITHUB_STEP_SUMMARY` when a rubric
  covers the pull request or a trade-off is in play, with no added
  permission and without changing `whetstone/policy`.
- **Review capture (`wh change --from-diff`):** without an enforcer it lists
  the rules that already read the corrected files (`data.matching_rules`)
  with the command that tightens each, and one pointer for a correction that
  is a trade-off. `--append-criterion N --record-id <rubric> --rationale
  <why>` anchors a rubric criterion with the diff's changed lines (no
  context) and the reviewer's reason.
- **Skill and contract:** the Skill gains the decision brief, PR review mode
  and one-flow review capture; the `AGENTS.md` contract block puts the brief
  first. A test parses every `wh` invocation in the Skill, its references and
  the contract block against the CLI.

### Fixed

- Restating a principle with `wh change` (for example to add a trade-off)
  keeps its pack source and its rationale unless new ones are given; it used
  to rewrite a catalogue principle as the team's own and drop its reason.

## [0.22.0] - 2026-12-07

### Added

- **Lossless Markdown rulebook projection (`wh dash --format markdown [--detail]`):**
  Deterministic Markdown view rendered directly from `PageView` covering Purpose,
  Campaigns (with measures and idle markers), Categories/Owners, Principles
  (`yields_to`, uncategorized, and unserved gaps), Rules (hard checks and soft
  rubrics with stages, scope, proof, and trajectory), Unlinked Rules, Health &
  Coverage Gaps, Pending Drafts, and Retired entries. Bypasses piped-JSON
  fallback so agents always receive Markdown verbatim.
- **Append-only regression examples (`wh change`):**
  `--add-pass-example`, `--add-flag-example`, `--from-diff <ref> --append-examples`,
  `--add-criterion-pass`, and `--add-criterion-flag` append real-world false
  positives, escaped bugs, and rubric boundary cases without replacing prior
  examples, enforcing `MAX_RULE_EXAMPLES` (32) and re-evaluating fixtures on
  `--preview`.
- **Portable Whetstone Skill (`skills/whetstone/SKILL.md`):**
  Host-agnostic operator Skill over the 5-command CLI for Claude Code, Codex,
  Cursor, Antigravity, and Gemini CLI, encoding verbatim `wh dash --format
  markdown` display, onboarding, rule/rubric authoring, append-only feedback
  loops, effectiveness audits, held-out soft rubric calibration, and human
  governance handoff. Interactive TUI form expansion is frozen in favor of CLI +
  Skill.
- **Zero-DB over-time diagnostics & trajectory:**
  - Per-gate `duration_ms`, `files_in_scope`, `finding_count`, exact-code inline
    `suppression_count`, and `--base` `suppression_delta` on `wh check --json`
    (`data.gates[]`), scanning Rust (`#[allow]`/`#[expect]`), Python (`# noqa:`),
    and JS/TS (`eslint-disable*`/`biome-ignore`).
  - Honest scope-rot (`files_in_scope == 0`) detection without falsely flagging
    in-scope soft rubrics.
  - Git-derived per-rule `RuleTrajectory` (`tolerate` burn-down,
    `exclude`/`sweep_unsure` narrowing churn, strength promotions/demotions,
    proof depth, live `files_in_scope`, and `suppression_count`) surfaced in
    `wh explain`, `wh dash` (`D Metadata`), and `wh dash --format markdown`.
- **Git history backtesting (`wh check --rule <id> --history N` & `wh change --preview --history N`):**
  Read-only commit replay via `git cat-file --batch` for content-pure AST and
  `whetstone/checks/` script rules, measuring scope activity, historical flag
  rate, and match survival vs. fix-churn (with honest explanations for
  non-replayable enforcers).
- **Additive host-owned schemas:**
  Published `references/finding-outcome-v1.schema.json` (5-state PR/issue
  outcome taxonomy) and `references/rubric-judgement-v1.schema.json`
  (reasoning-before-verdict rubric receipt) and documented Forge Fix Rate / EFP
  and feedback-loop contracts in `planning/skill-cli-boundary.md`.
- **TUI & README polish:**
  Added a calm levitating animation to the orange diamond above the stationary
  V-chevron floor in both `wh dash` (`src/tui/anim.rs`) and the new
  `assets/logo.svg` at the top of `README.md`; removed the redundant inline
  `E Edit mission` cue next to the mission heading, renamed the Home footer
  shortcut to `E Edit Mission`, and simplified the inline mission editor title
  to `Edit Mission`.

### Changed

- Tightened `README.md` with broader team-and-agent judgment framing, a
  Contents table, and a standalone optional Agent Skill section installing via
  `npx skills add angusbezzina/whetstone`.
- Repository housekeeping: untracked `.beads/` and removed obsolete Rosetta
  configs/workflows and unused dotfiles.

## [0.21.0] - 2026-12-05

### Added

- Interactive terminal dashboard (`wh dash`, built with `ratatui`), working
  locally and over SSH/tmux. It reads `PageView` directly and writes only
  through `wh change`:
  - **Hierarchy navigation:** Home cover showing the purpose, active campaigns
    with live `count -> target` measures, and categorized principles (`@owner`,
    rule/proof tallies), drilling down into Category, Principle, Single Rule,
    Campaigns, and Changelog pages.
  - **Single Rule page:** Structured spec view with enforcement strength and
    right-aligned gate stages (`Commit · Push · CI`) or `Host Rubric (N
    criteria)`, plain-English check labels (`Rust AST query`, `Formatter`,
    `Linter`, `Test suite`, `Script`, `Command`) with wrapped queries and
    commands, scope/exclusions, `Test Cases` (`✗ Flag` / `✓ Pass` with live
    `F Test` results), and toggleable `D Metadata` (priority, sweep class,
    digest, history, and exact `wh` commands).
  - **Inline editing & rubrics:** Editing the Mission/Purpose on Home (`E`),
    principles, hard rules, soft rubrics, categories, and campaigns—and
    drafting new entries (`N`)—opens a structured inline bordered form inside
    the Whetstone interface with labeled wrapped fields, cursor editing, clear
    `Enter Save Draft` and `Esc Back to Dash` controls, and optional `Ctrl+O`
    `$EDITOR` handoff. Soft rubric rules also show their scope and numbered
    criteria (`Pass`, `Flag`, `Unsure`) on the Single Rule page and support
    adding (`A`), editing (`Enter`), and removing (`X`) criteria inline.
  - **Modals & responsive layout:** Actionable `Issues To Fix` (`!`), `Pending
    Drafts` (`P` with Accept/Withdraw), live filter (`/`), strength and
    principle pickers (`S`/`V`), retiring (`r`) and reloading (`Shift+R`),
    and a scrollable three-section `Keymap` (`?`), with wrapping and
    horizontal panning (`<`/`>`, `Shift+←/→`) for narrow terminals.
- Length bounds on rubric fields (`scope` up to 200 chars; criterion question,
  unsure note and example reason up to 300 chars; example input up to 1500
  chars) and rubric guidance in `wh change --from-diff` when no mechanical
  enforcer fits.

### Changed

- `wh dash --export <dir>` now writes a redesigned pure-Rust, zero-JavaScript
  static HTML page displaying the purpose, campaigns and measures, categories
  and owners, principles (including `yields to`), hard rules and soft rubrics,
  and changelog in a light/dark accessible layout.
- Guided onboarding (`wh init`) now runs inside the Rust TUI instead of opening
  a browser.

### Removed

- The React/Vite/Tailwind web dashboard (`web/`, `assets/dashboard/`), local
  HTTP/CSRF dashboard server (`src/dashboard.rs`, `src/dashboard_service.rs`),
  and the `wh dash --no-open` and `--bootstrap-file` flags.

## [0.20.0] - 2026-12-04

### Added

- The rulebook hierarchy, decided by the owner on 2026-12-04 and recorded in
  `planning/direction.md`. A rulebook states a purpose, campaigns under it
  (fixed targets, each with a why, a status and the rules it is measured
  by) and categories (tags principles share, each with an owner a host
  reads to route a finding). A principle may name its category, the
  campaign it serves and the principles it yields to, each with a reason; a
  yields-to cycle is refused, naming both principles. A rule may name a
  campaign of its own.
- `tolerate`, a third strength: the rule holds a count of breaks
  (`tolerated`) over the whole tree. The check fails when the count rises
  above it and passes otherwise, naming the lower count when it falls. The
  count only falls: `wh change` and `wh change --accept` refuse a raise, and
  a count of zero is written as `must`. Pre-commit leaves tolerate rules to
  pre-push and CI. A sweep files one finding per tolerate rule with breaks,
  carrying `count`, `tolerated` and every site.
- Soft validation: an enforcer of kind `rubric` holds 3 to 7 yes/no
  criteria, each with a pass and a flag example. A rubric rule is `should`;
  no tool runs it. `wh check` lists the rubric rules in scope in
  `data.judgement` for the host to judge and never changes its state for
  them, and their proof is `judged_by_host`. Flags: `--rubric-scope`,
  `--criterion`, `--criterion-pass`, `--criterion-flag`, `--criterion-unsure`.
- `wh explain --for <paths>`: the brief for files in hand. Every rule whose
  scope covers them (the same rules a check of those paths selects, also
  listed in `data.selection.in_scope`), each with its strength and count,
  proof, how it is checked and its chain; paths no rule reads are named.
  The agent contract in `AGENTS.md` asks for it before starting and before
  pushing.
- `wh explain <campaign id>` lists what serves a campaign and each measured
  rule's count against its target. The chain from a rule names its
  principle's category and owner and its campaign.
- `wh change --kind campaign|category`, and `--campaign`, `--category`,
  `--owner`, `--yields-to`/`--yields-reason`, `--status`, `--measure` and
  `--tolerate`. The dashboard's change body takes the same fields under
  `hierarchy`.
- A fourth, widest sweep class, `merge`: the host may open the fix and hand
  it to its own merge gate with no person, when the host's own guards pass.
  Whetstone carries the class on the rule and each finding and never merges.
  A rubric rule cannot take it, `wh change` refuses it for a rule its
  examples do not prove, and a sweep files a merge rule's findings as
  `draft_pr` while its proof has lapsed. Only a person widens to it.
  `wh act` opens a merge finding's fix as a pull request labelled
  `whetstone:merge`.
- Findings carry `campaign`, `category` and `owner` when the rulebook names
  them. `data.current` carries `purpose`, `campaigns` and `categories`, each
  principle's category, owner, campaign and yields-to, and each rule's
  `tolerated`, `validation` (hard or soft) and campaign.

### Changed

- The mission is now the purpose. The rulebook file says `purpose`, and a
  file that says `mission` still reads; the writer writes `purpose` on the
  next change. `wh change --kind purpose` and `wh init --purpose` take
  `mission` and `--mission` as aliases, `wh explain purpose` and `wh explain
  mission` give the same answer, and the envelope keeps `mission` beside
  `purpose` in `data.current` and in the chain.

### Adopting

- A rulebook that uses none of the new fields loads unchanged and gives the
  same verdicts, and its rules keep their digests.
- A binary older than 0.20.0 refuses a rulebook that says `purpose` or uses
  campaigns, categories, `tolerate`, a rubric or the `merge` sweep class.
- `findings.json` gains the class value `merge`. A host reads a class it
  does not know as `discuss`, the strictest, so a runner built for the
  three earlier classes never acts further than it did. Upgrade every machine and
  the CI action before the first change is accepted with 0.20.0.

## [0.19.1] - 2026-12-01

### Changed

- The dashboard opens on the mission and the principles. Each principle is
  one line with how many of its rules `wh` last reported proven, and how
  many fail; opening it shows the rules that serve it, and rules that
  serve no principle are one more line at the end. What to fix is a list
  with the fix on request, and Retired and the Changelog fold to one line.
  The title block, the hard and soft rule groups and the revision table
  are gone; principles are reworded, retired, written and adopted on their
  own lines. A principle's reason and the mission's reason stay in the
  rulebook and are no longer shown on the page.

### Fixed

- The release workflow's check of bare `wh --json` runs outside a
  repository, since bare `wh` now prints the rulebook map in one. v0.19.0
  was tagged but never published; 0.19.1 holds everything listed under
  0.19.0.

## [0.19.0] - 2026-12-01

### Changed

- CLI first, decided by the owner on 2026-11-30 and recorded in
  `planning/direction.md`: every capability is a `wh` request or a field of
  the envelope, and the dashboard renders the envelope and writes only
  through `wh change`.

### Added

- Rules prove themselves. A rule's examples are its fixtures:
  `wh check --fixtures [--rule <id>]` runs each example against the rule's
  own enforcer and reports the rule's proof (`proven`, `failing`,
  `no_evidence`, `unknown`, `not_run`; only `proven` is good). An AST
  example is parsed in memory; a command rule's example names a `fixture`
  directory (new optional field on an example) that the command runs in,
  in a scratch copy under `.git/whetstone/`. `wh change` runs the fixtures
  of every rule it writes and refuses one whose example fails or reaches no
  verdict (`--allow-unvalidated` writes it anyway). `wh check --ci --base`
  runs the fixtures of every rule the change touched; a must rule's
  failing fixture fails `whetstone/policy`, and annotations name it on the
  rulebook line. Proof is computed, never stored.
- The map in the terminal. Bare `wh` in a repository with a rulebook prints
  the mission, each principle with the rules that serve it and their proof,
  rules that serve none, health with a command per problem, and pending
  drafts with the principle links they add, remove or re-aim. `--json`
  carries the same as `wh dash --json` (`data.current`). `wh change` alone
  shows the pending drafts. `wh explain mission` and the chain from every
  rule and principle up to the mission.
- Rules written with plain flags: `--strength`, one of `--ast`/`--language`,
  `--lint`/`--code`, `--formatter`, `--test`, `--validator`, `--path`,
  `--exclude`, `--mode`, `--batch`, `--sweep-class`, `--sweep-priority`,
  `--unsure-*`, and `--flag-example`/`--pass-example` with their paths,
  reasons or fixtures. An edit to an existing rule changes only the fields
  it names; `--definition` still takes the whole rule as JSON.
- Rule templates as data (`wh change --template list`): `import-boundary`,
  `forbidden-api`, `naming` and `script`, each drafting a soft rule with a
  flag and a pass example that prove it.
- `wh change --from-diff <commit | a..b | patch>` seeds a fixture pair from
  a reviewer's correction.
- The authoring loop in the envelope: candidates from prose name their
  templates and the exact preview command, and every preview carries
  `data.loop` (the proof, why an example fails, the repository's matches,
  the next step). The agent contract block teaches it.
- Every `wh change` answer carries the command line that makes it
  (`data.command`, and `data.write_command` for a preview); the page shows
  it beside each action. The page shows each rule's proof, its examples
  with what the enforcer said, the principle links a draft changes, and
  edits examples, exclusions, mode, batching and strict mode, and drafts
  from a template.
- Every Health item names the records it is about and an exact command.
- The mission can carry its reason: `wh change --kind mission --content …
  --rationale …` writes an optional `rationale` beside the statement in
  `whetstone/rulebook.json`, as a principle has one. An agent proposing a
  new mission can now say why without accepting it. The dashboard shows the
  reason under the mission and edits it in place, and keeps it when only
  the statement is edited. A mission edit without `--rationale` carries no
  reason. An earlier `wh` refuses a rulebook whose mission has a reason.

### Fixed

- The dashboard styles a flag example as one (it tested for a label the
  data never carries).
- The dashboard can set `--serves` and `--require-served`, which it
  silently dropped; parity tests now fail when a change field or a page
  route has no command behind it.
- `wh change --kind mission` no longer refuses `--rationale` with "More
  owner input is required".

## [0.18.1] - 2026-11-11

### Fixed

- Release builds for macOS run on the `macos-15` runner. GitHub no longer
  accepts `macos-14`, so v0.18.0 was tagged but never published; 0.18.1
  holds everything listed under 0.18.0.

## [0.18.0] - 2026-11-11

### Added

- Rule commands keep the graphical session's `DISPLAY`, `WAYLAND_DISPLAY`,
  `XDG_RUNTIME_DIR`, `DBUS_SESSION_BUS_ADDRESS` and `XAUTHORITY` when the
  caller has them, so a check that drives a desktop app through the
  accessibility tree can reach the session on Linux. A variable the caller
  does not have stays absent.
- `wh init --action wire` brings `whetstone/checks/README.md` and the example
  script up to date when they still hold a text an earlier release wrote,
  and reports one a person edited (`data.scripts.refreshed` and
  `data.scripts.out_of_date`) without touching it. A repository wired before
  this release learns that exit 69 means no verdict by wiring again.
- `references/signal-strategies.md` explains how to write a check that needs
  an outside tool, session or permission, with agent-desktop as the worked
  example.

### Fixed

- A rule that reached no verdict (a timeout, a missing tool, a command that
  exits 69) is never counted as holding. The hooks' line counted every rule
  that ran, so `12 rule(s) hold; 2 should-rule flag(s)` meant 10; it now
  counts only the rules that passed, and names any should rule that reached
  no verdict. A check's summary names them too, and the envelope lists them
  as `data.no_verdict`.
- CI annotations name a rule that reached no verdict, with the reason:
  `::error` for a must rule, which fails `whetstone/policy`, and `::warning`
  for a should rule. Before, an unknown must rule failed the check with no
  annotation.
- A check in which no must rule ran no longer reports that a must rule's
  evidence is missing.
- A refusal only a person can get past (`--allow-commands`, widening a
  sweep class) says why the caller counts as an agent: the agent host's
  marker variable by name (for example `CLAUDECODE`, which a command typed
  through an agent's `!` prefix inherits), or a standard input that is not a
  terminal. It says to run the command in the person's own terminal; the
  check is exactly as strict.

## [0.17.3] - 2026-11-03

### Fixed

- The dashboard reads the rulebook again whenever its tab comes back into
  view and after any refused change, so a commit made in a terminal no
  longer leaves a stale pending band whose Accept silently does nothing.
- The sharing view no longer shows the pending band. An import's result says
  to commit only the files it wrote, and links to the rulebook to review and
  accept the drafts.

## [0.17.2] - 2026-11-03

### Changed

- The dashboard's sharing view is now one Share and import view. Share and
  Import sit side by side as equal choices, each with a line saying what it
  does, and the address names the side (`#share`, `#import`). Import is no
  longer a tab under Share.
- The title block's link to it is a Share / Import badge the size of the
  Editing badge; on the view it reads Rulebook and returns there. The view's
  title uses the section heading style.

### Fixed

- `install.sh` renames the new binary into place instead of copying over the
  old one. Copying over it reused the file, and macOS then killed the new
  binary on launch (exit 137), most often when a `wh dash` was still running.

## [0.17.1] - 2026-11-03

### Changed

- The dashboard's Share rules button is a primary button beside the
  Editing badge instead of a quiet link.
- The sharing view inverts the colour theme while it is open, so leaving
  the rulebook is unmistakable, and hides the Needs attention band.
- The export button reads Export pack.

## [0.17.0] - 2026-11-02

### Security

- `wh change --import-pack --preview` no longer runs a pack's commands. It
  promised a look but probed every rule, so previewing a pack from any file
  or URL ran its code. It now runs nothing and writes nothing, for every pack.
- A file or URL pack's commands and files now need `--allow-commands`, which
  only a person can pass. Without it, an import drafts the pack's principles
  and AST rules and lists the commands under `needs_consent`. This changes
  scripted imports, which must now ask a person. The built-in packs need
  no consent.

### Added

- Share rules in the dashboard (`#share`): tick rules into a pack and
  download it in one repository, then upload it in another, read every
  command and file, consent, and import what you choose. It also works in a
  new repository, before Setup is finished.
- Rule packs are now `whetstone.rule-pack.v2`
  ([schema](references/rule-pack-v2.schema.json)); v1 packs are still read.
  A pack carries the files its rules' commands name, from the commit, with
  their executable bit. A path outside the repository or under `.git`,
  `.githooks`, `.github` or `whetstone/principles` refuses the pack, and a
  file that differs is never overwritten: the rule that needs it is left out.
- `--only <id>` on export and import, `--keep-paths`, `--with-file`,
  `--pack-name` and `--pack-version` on export, and `--map-path <from>=<to>`
  on import. `--export-pack <file> --preview --json` returns what each rule
  needs to travel.
- An import reports `fails_today` for a rule whose command fails with no
  location, `principle_conflicts`, `principle_missing`, and rules that arrive
  covering every file.

- Exit 69 from a `test` or `validator` command means it could not reach a
  verdict, for example because a tool, permission or service it needs is
  unavailable. The rule is reported as unknown, never as a pass or a
  violation, and the command's last line of output is the reason. Every
  other non-zero exit still fails the rule. Repositories that are already
  wired keep their `whetstone/checks/README.md`, which does not mention it.

### Changed

- `wh change --accept` refuses while a drafted rule runs a file that is not
  committed, and the scripts it mentions, and prints the `git` command. It
  still commits the rulebook and only it. A rule already accepted is not
  judged again. This applies to every rule, not only imported ones.
- `wh change --withdraw` lists the untracked files only the withdrawn rules
  run. It deletes nothing.
- The default version of an exported pack is the rulebook's short commit
  instead of a timestamp, so one revision and one selection give one pack,
  byte for byte.

### Fixed

- An imported rule keeps the principle it serves, and a principle keeps its
  origin, so coverage holds across repositories.
- A command naming a file that does not exist is no longer validatable. A
  missing `node scripts/x.mjs` used to read as a rule that ran and matched.
- A rule that passes through several repositories keeps one provenance clause.

## [0.16.0] - 2026-10-21

### Added

- `exclude` on a rule and on a `sweep_unsure` entry: globs or prefixes,
  matched like `paths`, that the rule (or the doubt) never covers. An
  excluded path is out of scope in every mode: pre-commit, a base check, a
  plain check and the sweep. `wh explain`, the dashboard and the schema name
  it.
- `mode: change` on a rule: it runs only in a check against a base
  (pre-push, `wh check --ci --base`), and a sweep runs it to count its flags
  but files no finding. `wh check --sweep --format json` lists the counts as
  `data.counts` (`{rule, state, count}`), and `findings.json` is unchanged.
  `wh explain` says the mode. A plain check names the rules it left to a
  base in `data.selection.change_only`. Scripts still get `WH_MODE` and
  `WH_BASE`; the `[ "$WH_MODE" = base ] || exit 0` guard is no longer
  needed.
- `batch: by-file | by-crate` on a rule: a sweep files one finding per file,
  or per crate or package (the nearest directory above the file with a
  `Cargo.toml` or `package.json`). The finding's new `sites` field lists
  each flag as `{path, line, text}`; its fingerprint is the rule and the
  batch (`by-file:<path>` or `by-crate:<directory>`), and its
  `subjectDigest` covers every site's content. Doubtful sites are batched
  apart, each batch carrying its `unsure` reason. Unbatched rules keep their
  exact findings, and `wh explain` resolves a batch's fingerprint.

### Changed

- A rule without `exclude` no longer applies to `**/generated/**`. A rule
  that wants generated code says `"exclude": []`. Rules that name none of
  the new fields keep their digest.
- A lint or formatter rule's flags on files outside its scope (its `paths`
  and exclusions) are dropped; when every flag is outside it, the rule
  passes.

- The check summary labels a should rule's flag WARN instead of FAIL, so
  only a blocking failure reads FAIL.
- `--custom-principle` names the principle by its statement's first words
  (`principle.leave-the-campsite-cleaner`) instead of a hash, so it is easy
  to type into `--serves`. Different words that slug the same are numbered.

### Fixed

- `wh check --ci --base ... --format annotations` failed on a must flag
  outside the change without printing an annotation for it. Each such rule
  now gets one `::error` that names where its flags are.

## [0.15.0] - 2026-10-19

### Added

- Principle coverage: the chain from principle to rule is checked.
  `wh check` (but not `--staged` or `--sweep`) reports the principles no rule
  serves and the rules that serve none, in its summary and as
  `data.coverage`. The verdict and `findings.json` do not change.
  `wh dash --json` carries it as `data.current.principle_coverage`, and
  each principle carries `served_by`. The dashboard lists the rules that
  serve each principle as links, marks an unserved principle with a button
  that opens Add rule pre-filled, marks a rule that serves no principle,
  and adds a health line.
- `wh explain <principle id>` answers for a principle: its statement, the
  rules that serve it, or the `wh change ... --serves` command that would
  add one.
- `wh change --retire` refuses a principle that rules still serve and names
  them.
- Strict mode: an optional `require_served` field in the rulebook, drafted
  with `wh change --require-served true|false`. When it is on,
  `wh change --accept` refuses a rulebook with a gap and lists the gap. The
  dashboard shows it in the header, and the pending bar announces the
  refusal.

- A rule names the principle it serves. `wh change --kind rule ... --serves
  <principle id>` writes it as the rule's source (the id has to be a
  principle the rulebook holds), the dashboard's rule form has a Serves
  picker and each rule shows it, `wh explain` prints it, and every sweep
  finding carries it as `principle`, so a host can quote the why with the
  flag. The reusable Action adds a Serves line to what it opens.
- The agent contract tells an agent to read the rulebook's principles before
  planning and that `wh explain` names the principle a rule serves.
- `wh change --export-pack <file> --principles` writes the accepted
  rulebook's own principles as a principle pack
  (`whetstone.principle-pack.v1`, the shape pstack and `mattpocock` ship in)
  for another repository to install with `--import-pack`.

- A starting set of principles. A pack marks the principles it offers as a
  starting point (`starting`), `wh init --action agree --principle starting`
  drafts them, and the dashboard offers them with one button (Adopt the
  starting set) until the rulebook holds a principle. Each is an ordinary record, edited or retired with `wh change`;
  a retired one is not drafted again.
- A second built-in principle pack, `mattpocock`: the lessons of Matt
  Pocock's skills (deep modules, vertical slices, a feedback loop before a
  hypothesis, a shared domain language and more) in Whetstone's words, MIT,
  pinned to skills 1.3.1. The starting set takes six principles from pstack
  and four from this pack.

### Changed

- A rule serves a principle only when its source kind is `principle`.
- `wh change --accept` names a draft that was retired before it was ever
  committed, instead of writing an empty commit subject.
- A check without a rulebook points at `wh init --action agree` instead of a
  removed command.
- `wh dash --search`, `--as-of` and `--page-size` say in their help what
  they do: they narrow the changelog that `wh dash --json` returns.
- `wh dash` is one page: a one-line header, the pending changes with a
  field-level diff and the commit message accepting writes, one health line
  per problem, the mission, the principles (with the packs' principles to
  adopt), rules grouped Hard rules (must) and Soft rules (should) with each
  rule's own history, Add rule with starters and pack principles as
  suggestions, and a Changelog with a summary of what each commit changed.
  Setup shows only until a mission and a rule are committed, and every
  section but the mission folds.
- Values are edited where they stand: the mission, principles and every
  field of a rule; each edit writes a draft, and the changed text is
  redlined until it is accepted or withdrawn.
- The dashboard is built from `web/` (React, shadcn, Tailwind, Anime.js,
  Oswald, Vollkorn and JetBrains Mono) into `assets/dashboard/`, embedded
  in the binary; it still makes no third-party request.
- The `wh dash --json` view model changed shape: `current` holds `header`,
  `pending`, `health`, `mission`, `principles`, `groups`, `retired`,
  `suggestions`, `history`, `setup` and `coverage`. `rulebook`,
  `changelog`, `workflows` and `read_only` are unchanged.

## [0.14.0] - 2026-10-19

Whetstone becomes a repository's rulebook: enforced rules with a rationale
and an agent protocol, kept as `whetstone/rulebook.json` in the repository.
Five commands remain (`wh init`, `wh dash`, `wh change`, `wh check` and
the new `wh explain`).
Whetstone keeps no store and no host-specific code: hosts consume the
rulebook file, `findings.json` and the JSON envelope.

### Migration notes

- 0.14.0 reads only `whetstone/rulebook.json`. It does not read a Beads
  store, and records already in one stay there untouched.
- Private stores from 0.13 under `.git/whetstone/v1/<id>/private` are left
  on disk and nothing reads them. Once the export below is done, delete them
  with `rm -rf .git/whetstone` (that also clears old check evidence, which
  the next check writes again).
- To move a 0.13 store to the file, install the build at commit
  `20fb5fb06bb3e27103427af0ad62a0b7607770da`, tagged
  `rulebook-export-0.13` (`cargo install --git
  https://github.com/angusbezzina/whetstone --tag rulebook-export-0.13`),
  and run `whetstone init --action export` in the repository. It reads the shared Beads database and
  the private store and writes the latest accepted, shared revision of each
  principle and rule, with the mission, as `whetstone/rulebook.json`;
  records accepted only in that checkout, pending drafts and private
  retirements go to `whetstone/rulebook.drafts.json` for the owner to read.
  A rulebook that differs is replaced only with `--yes`. The details are in
  that commit's message. Then install 0.14.0, commit the file, and delete
  `whetstone/store.json` if it exists.
- `wh push` and `wh pull` are gone: share the rulebook the way you share any
  commit, and review rule changes in pull requests.
- The CI workflow is scaffolded once and then team-owned: to adopt the new
  one, delete `.github/workflows/whetstone.yml` and run `wh init --action
  wire --ci` again. It no longer sets up Node, and it adds the sweep on
  pushes to main.

### Added

- The rulebook is a file in the repository: `whetstone/rulebook.json`
  (`whetstone.rulebook.v1`, [schema](references/rulebook.schema.json)) holds
  the mission, the chosen principles and the rules, each rule with the
  sha256 digest of its canonical JSON. A revision is the commit that last
  touched the file, and the decision log is its Git history. `wh check`, the
  sweep, `wh change` and the dashboard read and write it; there is no record
  store.
- The CI scaffold (`wh init --action wire --ci`) runs the sweep on every
  push to main and uploads `findings.json` as the `scan-findings` artifact,
  next to the required `whetstone/policy` check on pull requests.
- Every rule `wh change` writes is probed first: its enforcer runs once on
  the repository, and a rule whose paths cover nothing, whose query does not
  parse, whose lint code is unknown or whose command cannot start is not
  written without `--allow-unvalidated`. Command enforcers get `WH_MODE`,
  `WH_RULE`, `WH_PATHS` and `WH_BASE`; scripts under `whetstone/checks/` run
  at pre-commit on the staged files.
- `wh init --action wire` writes the agent contract into `AGENTS.md`
  between markers (text outside them is kept) and scaffolds
  `whetstone/checks/` once: the script contract and a working example, which
  `wh init` then offers as a starter rule.
- `wh explain <fingerprint | rule id>`: the rule behind a finding, its
  enforcer, what it covers, how a sweep works it, the principle it serves
  and the commits that added or changed it, with their reasons. A
  fingerprint resolves from `findings.json` or by recomputing it.
- Principle packs (`whetstone.principle-pack.v1`,
  [schema](references/principle-pack-v1.schema.json)): pstack is the default
  pack in the binary, and a repository adds its own under
  `whetstone/principles/`. `--principle` takes `<id>` or `<pack>/<id>`; a
  principle from another pack is written with the pack's name and version.
- `wh change --from-text | --from-file` compiles prose (CONTRIBUTING, a
  style guide) into probed rule drafts where the text names its enforcer,
  and returns the rest as needing one; `--from-finding` drafts a must rule
  from a finding that keeps coming back. The dashboard's Rules view drafts
  from pasted text.
- A sweep finding of a formatter or lint rule whose tool can rewrite files
  carries the tool's own fix: an optional `fix` diff that applies with
  `git apply`, made on a throwaway copy (the working tree is never written).
  The findings shape is in [references](references/findings-v1.schema.json).
- `wh check --format annotations` prints each flag as a GitHub workflow
  command (`::error` for must, `::warning` for should); with `--base` only
  lines the change touched are annotated. The CI scaffold runs the required
  check this way.
- A reusable GitHub Action (`action.yml`) works a sweep's `findings.json` by
  class, as Messo does inside Virgil: a draft pull request per `draft_pr`
  finding (with its fix when it has one), an issue to approve per
  `confirm_first` and an issue to discuss per `discuss`, idempotent by
  fingerprint. The CI scaffold's `whetstone/work` job runs it on the
  sweep's findings when the repository variable `WHETSTONE_WORK` is on.
- Rule packs (`whetstone.rule-pack.v1`): `wh change --export-pack <file>`
  writes the committed rulebook's mission-independent rules and principles
  with a content digest (paths only with `--include-paths`); `wh change
  --import-pack <file|https URL|rust|typescript|python>` verifies it, probes
  each rule here and writes them as drafts. A principle pack imported the
  same way is installed under `whetstone/principles/`.
- The dashboard's Coverage view shows the parts of the repository no rule
  reads (by top-level directory and language) and the rules that read
  nothing. `wh dash --export <dir>` writes the accepted rulebook and its
  changelog as one static page with no script; the CI scaffold publishes it
  to GitHub Pages when `WHETSTONE_PAGES` is on.

### Changed

- `wh change` edits `whetstone/rulebook.json`. A change or a `--retire` is
  a draft, the edit in the working tree; `wh change --accept` commits the
  file, and only it, with the edits, the rules' new digests and the reasons
  in the message; `wh change --withdraw` restores the file's last commit. A
  retired rule or principle leaves the rulebook and is listed under its
  `retired` entries with the reason. The decision log is Git: `wh dash
  --trail` and the dashboard's changelog are the commits that touched the
  file, with author, date and message.
- `wh dash` shows `whetstone/rulebook.json` as the working tree holds it:
  each entry is accepted, edited or new against the file's last commit,
  and the dashboard lists the draft edits with Accept and Withdraw. Every
  dashboard write is a `wh change` (onboarding included): the rule form
  sets the sweep class, priority and doubts, accepted rules and principles
  retire with a reason, and the changelog is the file's Git log with the
  retired entries beneath it. `wh dash --json` names the rulebook's state
  and revision in place of the store, sync and progress sections, and
  lists no push or pull.
- Whetstone's own gates (pre-push, CI and the release job) check Whetstone
  with itself: `scripts/self-check.sh` runs `wh check --ci` over the whole
  tree against the must rules in Whetstone's committed
  `whetstone/rulebook.json` (clippy's `dead_code`, rustfmt, and an AST rule
  against `dbg!`, `todo!` and `unimplemented!`), and fails on any must
  finding or when no must rule ran. The pre-push hook and CI run three
  gates: clippy, the tests, and the self-check; no test needs `bd` or Python.
- `wh check --ci` refuses an uncommitted edit to the rulebook, and
  `wh check --rule <id>` with an id that is not in the rulebook is an error.
- The CI scaffold installs only the pinned `wh`: no Node, no secrets.
- `README.md`, `AGENTS.md`, `CLAUDE.md`, `PRODUCT.md`, `DESIGN.md`,
  `planning/direction.md` and `planning/skill-cli-boundary.md` describe the
  rulebook file, the five commands, the gates and the host contracts.
  Whetstone's own rulebook states its real mission.
- The crate ships only the manifest, the README, the changelog, `assets/`,
  `src/` and `references/`.
- `wh init --action agree` drafts the mission, principles and starter rules
  into `whetstone/rulebook.json` (`wh change --accept` commits them) and
  takes no `--expected-revision` or `--resume`; repeating it drafts only
  what is new. `wh init --action setup` installs the Git gates and scaffolds
  the CI workflow (`wire --hooks --ci`). Bare `wh` lists five workflows and
  names the rulebook file, and its tool report is gone.

### Fixed

- A checker's process group is signalled until it is empty, so a descendant
  forking as the group is killed can no longer hold its output open.
- Repeated sweep findings of one rule on one file are numbered in source
  order, so a flag added later in the file never changes an earlier
  finding's fingerprint (and never un-dismisses it in Messo).
- A check or sweep over a large repository with symlinks inside it succeeds:
  the report's code digest is Git's tree plus the bytes of the changed and
  untracked paths, a symlink counts as its link text, and there is no file
  cap. Paths that escape the project are still refused.

### Removed

- The record store, with `bd` and every Virgil-specific path: `wh push` and
  `wh pull` (and `--select`, `--include-ancestry`, `--canary` and
  `--confirm`), the private and shared Beads databases and the Virgil
  `rulebook` collection behind one `RecordStore` port,
  `whetstone/store.json`, `wh init --action store`, `wh init
  --store`, `--yes`, `--expected-revision` and `--resume`, `VIRGIL_VIA`, the
  minimum `bd` version and its install and upgrade commands, the response
  envelope's `expected_revision` and `resume_token`, the record envelope and
  its kinds (`references/agreement-record-v1.schema.json`, and
  `references/rule-v2.schema.json`, superseded by the rulebook schema),
  stored records read as retired history, `scripts/bd-timing.sh`, and the
  Python gates (ruff and the pytest black-box tests with the fake `virgil`).
  Records already in a Beads store stay there untouched; Whetstone no longer
  reads them.
- `wh change`'s proposal, local review and retirement records and the
  decision-history read model behind them: `wh change --accept <proposal>`
  and `--withdraw <proposal>` (both are now plain flags), `--expected-revision`,
  `--resume`, `--new-owner`, `--source`, `--expected-effect`, `--impact`,
  `--example` and `--conflict`, request-id idempotency, `wh dash --json`'s
  `history`, `history_state` and `history_detail`, the dashboard
  inspection's `expected_snapshot`, and the check report's
  `selection.skipped_drafts`.
- The legacy YAML rule scanner: `whetstone/rules`, the hidden `validate`,
  `eval` and `scan` commands, `wh check --path` and `--lang`, the
  `whetstone.native-scan` result and `raw_scan` data, the AST enforcer's
  fallback to a rule file by name, `wh change --migrate` (and the
  dashboard's Earlier records panel that ran it), and
  `references/rule-schema.yaml`. Whetstone no longer depends on `serde_yaml`
  or `toml`. A rule's `paths` scope a check or a sweep.
- The agent-host hook loop: `wh init --action wire --hooks` no longer writes
  Stop and SessionStart hooks into `.claude/settings.json`,
  `.codex/hooks.json` or `.cursor/hooks.json`, and `wh check --hook stop`,
  `wh dash --hook session-start`, `wh check --host` and the host checkpoint
  receipts are gone. The Git pre-commit and pre-push gates are the loop
  every tool passes through.
- Raised hands: `wh check --raise-hand`, `wh change --answer`, a rule's
  `hand_raise` triggers, the dashboard's Requests view and its Beads task
  queue, and the Virgil task route. A sweep finding's `unsure` is how a rule
  says it cannot decide.
- Review attestations and briefs: `wh check --attest`, `--brief` and their
  flags, the `review` and `brief` enforcers, and the `/interrogate` or named
  reviewer. The prove-it-works starter is offered only when a test command
  is detected.
- Jev: the question enforcer, judgment receipts, the driver's `ask` command
  and every TypeSafe call, redaction, local-only rules, shadow mode and the
  shadow badges, flag labels (`wh change --accept-flag` and
  `--dismiss-flag`), the tuning and hardening drafts they fed (`wh change
  --tune`, `--hardens`), per-rule flag statistics, the dashboard's Flags to
  label and Suggestions panels, and the Jev half of `wh eval`. The
  tests-only-when-asked starter is gone.
- The `design_tokens` and `public_surface` enforcers and their built-in
  scanners, and the ask-before-public-API starter: pre-commit runs AST rules
  only. A design token rule can be expressed as a validator rule.
- The `advisory` strength: a rule is must (blocks the gate) or should
  (flags, never blocks, and becomes a sweep finding). `wh change` refuses
  `advisory`.
- The rule-example half of `wh eval` (per-rule precision and recall over
  labelled examples): `wh eval` runs the scanner's golden examples and the
  pstack round trip.
- Lessons and the memory layer: `wh change --kind lesson`, `--admit`,
  `--supersede`, `--forget` and `--from-lesson`, the lesson anchor checks
  `wh check` recorded, the dashboard's Lessons panel and its Admit action,
  lesson sharing in `wh push`, the Virgil lessons backend and its import,
  `wh init --action memory`, `--group` and `whetstone/memory.json` (Virgil
  owns lessons itself).
- The verification skill and drive proofs: `wh init --action wire --host`
  and `--regenerate-driver` (wire now installs the Git gates and the CI
  workflow only), `wh init --action import`, the verification driver
  (`whetstone/verify/`, Node and Chrome), feature maps (`wh change --kind
  feature` and `--kind map`), map hygiene, the `drive` enforcer, flaky-proof
  quarantine, `wh check --feature`, `--step`, `--mutate` and
  `--maintain-outcome`, the dashboard's Features panel and feature editor,
  and the pstack round trip in `wh eval`. `wh check --sweep` prints its
  findings by default; `--format json` gives the envelope.
- Check receipts: `wh check` writes no record. Its report (now
  `whetstone.check-report.v1`, each finding's repair route in
  `recheck_command`) is the result, and a sweep's `findings.json` is the
  record a night sweep keeps. Gone with them: the dashboard's Checks view
  and its check runner, `/api/evidence`, the hosted dashboard mode and the
  receipt rows in the changelog and decision trail.
- Onboarding extras: `wh init --action exemplar` (`--from`, `--url`) and the
  dashboard's Exemplars step, the read-only repository discovery `wh init`
  and `wh dash` reported as `setup`, and the pstack skill detection in `wh
  init --action setup` with `--host`, its install commands and
  `whetstone/tools.lock.json`. The principle catalogue is read only from the
  copy compiled into `wh`.
- Project files that described or served the earlier direction: the
  dashboard design reference and its build and smoke scripts
  (`planning/direction-demo/`), the archived plans (`planning/archive/`),
  `planning/record-store.md`, the example clients (`examples/`), the root
  `SKILL.md`, `scripts/beads-repair.sh`, `.impeccable/` and
  `skills-lock.json`, and the legacy `whetstone/evals/`,
  `whetstone/context/`, `whetstone/whetstone.yaml` and
  `whetstone/.metrics.jsonl`.

## [0.13.0] - 2026-10-15

The first release of the rebuilt product. Whetstone is rebuilt around six
workflows and a verification skill that any agent can use. It replaces the
previous product line (0.1.0 to 0.12.0) and is not compatible with it.

**Direction change (2026-09-27).** The owner adopted the delegation plan
(`planning/direction.md`, Beads epic `whetstone-ppq`, which supersedes
`whetstone-k5r`). Rules get one strength and one enforcer: a mechanical check,
then a Jev question, then review. Checks move to git pre-commit, pre-push and
a required CI status, and onboarding becomes mission, pstack principles and
exemplar codebases. Several entries below describe code this plan removes:
the eight-decision agreement, key metrics, team activation through pull
requests, and gate exceptions. They stay here as a record of what was built.

### Added (memory as the whetstone, `whetstone-jpd`)

- Lessons: a `lesson` record (`whetstone.lesson.v1`) with subjects,
  audience, a store-stamped provenance, anchors, trust (inferred, validated,
  authoritative) and status (proposed, admitted, superseded, forgotten).
  `wh change --kind lesson` proposes one; `--admit`, `--supersede` and
  `--forget` are a person's (an agent's correction or forget is a proposal,
  an agent's admit is refused). Requests that supply provenance, and group
  lessons about something narrower than the group, are refused.
- Anchors: the paths a lesson names plus the writer's additions, hashed at
  write. `wh dash` and session start mark a lesson whose anchor changed as
  "may be stale" without a model call; `wh check` records each comparison as
  a `lesson_check` receipt.
- A pluggable lesson store behind `whetstone/memory.json`
  (`wh init --action memory`): Whetstone's Beads store standalone, or a
  Virgil group's lesson collection through `virgil lessons` only. Raised
  hands follow the switch: a Virgil task in the group's channel instead of
  `bd human`. Standalone, admitted group lessons travel with `wh push`;
  personal and unadmitted lessons never do.
- The Virgil backend speaks the shipped `virgil lessons` CLI (Virgil PRs
  #1021, #1036): proposals stay in Whetstone's store and a person's admit is
  their `virgil lessons remember` (validated; `--trust` is refused there);
  corrections rewrite in place with `--if-revision`, keeping `--about` and
  `--anchor`; Virgil's exit codes map to Whetstone's refusals (`read_again`,
  `unattached`, ...); staleness comes from Virgil's anchors and
  `list --changed`. An agent's writes carry `VIRGIL_VIA=agent:<host>`, and an
  agent's raised hand names the agent in the task.
- Flipping to Virgil migrates: `wh init --action memory --store virgil`
  checks the checkout's attachment, writes the admitted lessons outside the
  repository as the file `virgil lessons import-beads` reads (proposals
  beside it), and flips only when a person confirms with `--yes` that every
  key read back; anchored lessons are then re-anchored. `wh dash` counts the
  lessons left behind until then.
- The ladder: `wh change --kind rule --from-lesson <key>` drafts a shadow
  rule from an admitted lesson; accepting it cites the lesson, and `wh dash`
  walks rule, accepting review, lesson and anchors. Any rule can be in
  shadow (`shadow`), and shadow rules are promoted by `wh change --tune`.
- Sweep mode: a rule's `sweep` class (draft_pr, confirm_first, discuss) and
  `wh check --sweep --format findings`, a JSON array (`findings.json`, the
  shape Messo's `messo-ctl observe` reads) with one stable finding per flag
  of the rules below must. Each finding carries the rule's `sweep_priority`
  (0 to 4, default 2) and, where the rule's `sweep_unsure` paths or pattern
  cover the flag, an `unsure` reason; a doubt covering every flag is refused.

### Added (delegation plan, `whetstone-ppq`)

- Rule v2 (`references/rule-v2.schema.json`): one strength and exactly one
  enforcer (mechanical, Jev question or review), labelled examples, source,
  hand-raise triggers and privacy. Earlier standards and guidance are read as
  rules.
- Onboarding: `wh init --action setup` (Beads and pstack detection, one
  confirmed install, `whetstone/tools.lock.json`), mission plus pstack
  principles plus three starter rules in `--action agree`, and
  `--action exemplar` to draft rules from a codebase the owner admires.
- Jev questions through the driver's `ask` command with kernel-side
  redaction and local-only rules; shadow mode, confidence bars, and the rule
  that a Jev answer never passes a must rule.
- Gates: git pre-commit (`wh check --staged`), pre-push
  (`wh check --base <remote>`) and a required CI status (`--ci`), chaining any
  existing hook; Codex and Cursor stop hooks next to Claude's.
- Review attestations (`wh check --attest`), briefs (`--brief`), raised hands
  as `bd human` issues (`--raise-hand`, answered with `wh change --answer`),
  flag labels (`--accept-flag`, `--dismiss-flag`), false-flag rates, tuning
  drafts (`wh change --tune`), hardening candidates (`--hardens`), and
  `wh change --migrate` for earlier values, philosophy and YAML rules.
- Proof quality: flaky proofs are quarantined, and `wh check --mutate` runs
  declared mutations in an isolated worktree to catch hollow proofs.
- `wh eval` scores each rule's examples by enforcer and checks the pstack
  round trip.
- The generated verification skill carries `rules/*.md` and
  `whetstone.verify.json` (`references/verify-skill-v1.schema.json`).

### Removed

- The eight-decision onboarding, core values, implementation philosophy and
  key metrics as live kinds, policy exceptions, scopes, PR-manifest activation,
  repair-host sockets and transport, and mandates. Their stored records are
  still read byte-exactly as retired kinds and can never be written.

### Fixed

- Answering a raised hand works on bd 1.1.2, the minimum supported version,
  whose `bd human respond` cannot open the store. The answer is recorded the
  same way: a `Response:` comment and the close reason `Responded`.
- A Chrome profile the driver cannot remove (Chrome still writing it) no
  longer turns a real verdict into `unknown`.
- A second `wh change` (or `--accept`) without `--request-id` no longer
  collides with the first: the default request id is derived from the
  change's input.
- Pre-push checks exactly what is pushed: the hook passes the pushed commit,
  and the check refuses when that commit is not checked out or tracked files
  have uncommitted changes; untracked files are not part of the push.
- A review attestation binds to the tree it reviewed, so it stops holding as
  soon as the checked content changes (one more commit included).
- Committing Whetstone's own wiring, a change with no file an AST rule reads,
  a whitespace-only signature change, a new module with public items, or a
  change outside a path-scoped review no longer blocks a commit; neither
  does a repository whose rules all run at pre-push, or whose only rules are
  in shadow.
- Staged checks record no receipts, which brings pre-commit to about 1.5s.
- `wh init --action agree` replays exactly, resumes a half-written batch,
  accepts the mission already in force, and writes nothing when stale; batch
  writes work beside retired records.
- The Stop hook no longer claims a hand was raised when none could be filed.

### Documentation

- README, AGENTS, CLAUDE, PRODUCT, SKILL and the planning docs now describe
  the delegation plan, and separate what exists today from what is planned.
  The storage and trust-boundary ADRs and the R0 prune inventory moved to
  `planning/archive/` with superseded notes.

### Added

- **Six workflows** with one JSON envelope (`whetstone.command-response.v1`):
  `wh init`, `wh dash`, `wh change`, `wh check`, `wh pull` and `wh push`. Every
  workflow that writes accepts `--dry-run`.
- **A private project agreement.** `wh init` records the owner's eight
  decisions (mission, desired outcome, values, philosophy, owner, first
  safeguard and its scope, revision triggers, first gate) in a private store
  under `.git/whetstone/`. Nothing is committed or shared. Run by a person
  before any agreement exists, it opens the dashboard's guided onboarding and
  logs each recorded step to the terminal; `--no-open` prints the decisions
  and the exact command instead. Machine callers always get the JSON envelope.
- **A verification skill for any agent.** `wh init --action wire` generates a
  skill, feature map and driver from the accepted records and writes the same
  bytes into `.claude/skills`, `.cursor/skills` or `.agents/skills`. Feature
  files follow pstack's four-section format, so pstack's skills work on them
  unchanged. `wh init --action import` turns edited or pstack-generated skills
  back into drafts.
- **Proof, not claims.** `wh check` runs every gate and records receipts bound
  to their evidence. A pass without evidence is unknown, never green.
  - `--feature <id>` drives one feature; `--step` adds the change's own
    assertions to the receipt.
  - `--changed` proves what a change touched; `--base <revision>` includes
    committed work.
  - `--sweep` drives every feature and reports each as proven, failed,
    unreachable or skipped, with map hygiene findings.
- **A verification driver** (`whetstone/verify/drive.mjs`, Node 22, no
  dependencies) for web, CLI and HTTP apps: isolated launches, doctor checks,
  screenshots and cleanup that keeps evidence.
- **A dashboard** (`wh dash`) with four views: Dashboard (mission, what needs
  attention, metrics, gates), Foundations, Checks (every gate's last run and
  its evidence) and Changelog (searchable decision history). `wh dash --trail`
  exports the decision trail as TSV.
- **Agent hosts.** Claude Code gets hooks: session context at start and failed
  checks handed back to the same session at stop, at most three times. Other
  agents check in with `wh check --changed --host <name>`.
- **Team sync.** `wh push` shares an exact, confirmed package, and private
  drafts never leave the machine. `wh pull` never runs anything it receives.
- **Team activation.** A shared rule becomes binding only through a pull
  request approved by a different account on a protected branch. CI enforces
  activated rules with `wh check --required`, restores tampered checkers from
  their pinned versions, and reports reviewed, expiring exceptions as excepted,
  never passing.
- **Maintenance.** Map drift and hygiene show up as attention items, and
  `wh check --maintain-outcome` records the result of a maintain pass.
- **A design system.** The dashboard follows the Whetstone logo: black and
  orange, white and orange in light mode, with ShadCN token names
  (`--background`, `--foreground`, `--muted`, `--primary`, `--ring`, ...) in
  the dashboard's own CSS. Every option is present as a quiet ghost and the
  one live thing is struck in orange; states are marks, not hues (a lit disc
  for pass, an orange cross for fail, a ring for unknown or stale, a dashed
  ring for draft). No boxes or rules; the tokens and rules are in `DESIGN.md`.

### Changed

- Records are stored in Beads (`bd` 1.1.2 or later) instead of Whetstone's own
  Dolt repository. The `dolt` binary is no longer needed.

### Removed

- The previous product line: its terminal UI, packs, legacy commands, Python
  runtime and generated artifacts. See the Git history above for its notes.
