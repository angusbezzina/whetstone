---
name: whetstone
description: Operate a repository's Whetstone rulebook through the five-command `wh` CLI (`init`, `dash`, `change`, `check`, `explain`). Use when onboarding a repository to Whetstone, displaying the rulebook hierarchy, getting the pre-edit decision brief for files or a branch, reviewing a PR against the rulebook, drafting or tightening hard rules and soft rubrics, judging rubric criteria against a diff, turning a PR review correction into a rule or rubric, graduating a rubric criterion into a hard rule, closing false-positive or escaped-bug feedback loops, explaining findings, deciding rules past their review date, or auditing rule effectiveness.
---

# Whetstone Operator Skill

Use the `wh` CLI as the sole engine for reading, checking, and drafting edits to `whetstone/rulebook.json`. Never invent state, never bypass Git hooks (`--no-verify`), never touch `.git/whetstone/`, and never reference commands outside the five public commands: `wh init`, `wh dash`, `wh change`, `wh check`, `wh explain`.

## Golden Rule: Verbatim Hierarchy Display

Whenever the user asks to **view, inspect, summarize, or audit** the rulebook:

1. Run `wh dash --format markdown` (add `--detail` when inspecting examples or rubric anchors).
2. Present its output **verbatim** in your reply — do **not** reconstruct, summarize, or paraphrase the Purpose → Campaigns → Categories → Principles → Rules & Validations → Gaps → Drafts → Retired tree from raw JSON.
3. Place any analysis, recommendations, or follow-up commands strictly **below** the verbatim block.

`wh dash --format markdown` always emits Markdown directly from `PageView` even when stdout is piped, guaranteeing zero drift between CLI, TUI, and agent output.

## Working Discipline

- **High confidence or silence:** Prefer five trusted rules to fifty noisy ones. Choose native linters and formatters before AST queries; use `ast` only for type-independent structure native tools miss; never use raw regex as an enforcement strategy.
- **Honest states:** `unknown`, `stale`, `not_run`, `no_evidence`, and `judged_by_host` are never passes. Never claim a green check proves more than the rules that ran.
- **Machine-readable calls:** Pass `--json` on operational calls (`init`, `change`, `check`, `explain`) to read the `whetstone.command-response.v1` envelope (`state`, `summary`, `blocking_questions`, `permitted_actions`, `data`).
- **Human governance:** A rule takes force only when a person commits `whetstone/rulebook.json`. Agents draft changes and stop for human acceptance; never attempt to widen `--agents-may` or `--edit-budget`, or pass `--allow-commands` as an agent.

## Core Workflows

### 1. Pre-Edit & Pre-PR Decision Brief, Then Checking
Before editing files, and again before pushing:
1. Get the decision brief: `wh explain --for <path>... --format markdown` for files in hand, or `wh explain --base <default-branch> --format markdown` for a branch or PR (`--json` for the envelope: `data.rules`, `data.rubrics`, `data.principles`, `data.campaigns`, `data.fallback`). When the user asks what applies, show it **verbatim**.
2. Read it before designing: the **Purpose**, the **Trade-offs in play** (where `X` yields to `Y`, decide for `Y`), each **Principle**'s reason, the **Campaigns** served, the **Judgement** rubrics to grade against, and the **Hard checks** that will run. For a file no rule reads, hold to the purpose and the principle statements in **Uncovered paths**; run bare `wh` for the map when that is not enough.
3. Check staged changes before commit (`wh check --staged --json`) and branch changes before push (`wh check --base <default-branch> --json`).
4. On a failed `must` rule: repair the code (never weaken the rule) and recheck with the exact `recheck_command` returned in the finding. On a `tolerate` rule: never raise its tolerated count; when the check prints `Ratchet: …`, draft the lower counts with `wh change --ratchet` (`--record-id <id>` for one rule, `--preview` to look first).
5. When a passed check ends with `Judgement owed (not checked by wh): …`, grade the change against each named rubric before pushing (Workflow 4: reasoning before verdict, file:line citations) and report the answers. A passed check never judged them.
6. The closing lines `Unproven: …`, `Expired: …` and `Decision owed: …` are about the rulebook, not the change in hand. Tell the person; run `wh explain decisions` when a decision is owed (Workflow 6). `Unproven` fails `wh check --ci` when the rule has no live allowance.
7. To understand any rule, principle, campaign, finding fingerprint, or `purpose`: run `wh explain <target> --json`.

### 2. Onboarding & Curation
When a repository has no committed rulebook:
1. Inspect without writing: `wh init --json`. Review detected starter rules (`data.onboarding.starters`) and loaded principle packs (`pstack`, `mattpocock`).
2. Align with the owner on one crisp Purpose statement, a small set of principles (typically 3–5), and narrow starter rules the repo can actually hold cleanly today.
3. Draft the initial rulebook:
   ```bash
   wh init --action agree \
     --purpose "<one-sentence purpose>" \
     --principle <pack/id> \
     --starter <starter-id> --json
   ```
   The summary names a starter rule that may block unproven until a date: tell the person, and add a flag and a pass fixture before the day.
4. Show the drafted hierarchy verbatim with `wh dash --format markdown`, then hand off acceptance (`wh change --accept --rationale "Adopt initial rulebook."`) and gate wiring (`wh init --action wire --hooks --ci`).
5. Wiring CI (`wh init --action setup`, or `--action wire --ci`) also puts the decision brief in a pull request's job summary whenever a rubric covers it or a trade-off is in play; there is nothing to toggle.

### 2b. Onboarding a Repository That Already Has Guidance
When `wh init --json` lists files in `data.onboarding.guidance`, start from that prose, not a blank page. wh lists, compiles, probes and proves; you sort and draft; a person accepts and reviews every deletion. Follow [references/onboarding-existing-guidance.md](references/onboarding-existing-guidance.md):
1. Show the guidance table; agree with the person which files go first (root agent guidance before long runbooks).
2. Compile them: `wh change --from-file <file> --from-file '<glob>' --preview --json`; follow `data.continue` until `data.remaining` is 0. A command the prose names is never run: it comes back in `needs_enforcer` with `suggested_enforcer`.
3. Sort every candidate: **restates code** (propose deleting it, citing the code that says it), **enforceable** (draft a narrow rule with examples and `--source-prose <file>:<line>`), **judgment** (a short rubric criterion or principle rationale), or keep.
4. The person accepts (`wh change --accept --json`); then `wh check --fixtures`. Delete exactly the lines in `data.superseded` (skip `stale` entries until re-found by their text) and the restated lines the person confirmed, in one change they review. **Never delete prose whose rule is unproven** (`data.unproven_prose`) or a rubric's.
5. Hold what is left with the `prose-budget` template, report what happened to every claim, and recommend the guidance ablation ([references/guidance-ablation.md](references/guidance-ablation.md)): optional, about twelve agent runs per task plus judging.

### 3. Authoring & Proving Rules (Hard Checks & Soft Rubrics)
Always start new rules as `should` (or `tolerate <count>` when adopting on existing debt) and prove them with examples before promoting to `must`. A must rule needs at least one flag and one pass example its enforcer can run (for a command rule, `--flag-fixture` and `--pass-fixture`, or an example with a path when it runs a `whetstone/checks/` script): `wh change` refuses to write or accept a new one without both. Only when the person asks for it, let one block unproven for a while with `--unproven-until <date> --unproven-reason '<why>'`. A new `should` or `tolerate` rule gets a date to decide it by.

**Hard rules (mechanical enforcers):**
0. Prune before you add: read `data.current.retire_candidates` from `wh --json` (each rule worth retiring, its `reason`, `why` and `retire` command) and `wh explain --for <paths> --json` for the rules already reading those files. Tighten or replace a held rule before drafting another; a draft that repeats a held rule's check is refused, naming that rule. Propose a candidate's retirement to the person with its reason; draft it (`wh change --retire <rule-id> --rationale "<why>"`) only when they ask, and they accept it.
1. Pick the narrowest enforcer: native `formatter` / `lint` (`--lint <cmd> --code <code>`) → `test` → `ast` (`--ast <query> --language <lang>`) → script `validator` under `whetstone/checks/`.
2. Draft with `--preview --json` and at least one `--flag-example` and one `--pass-example` (plus `--serves <principle-id>`):
   ```bash
   wh change --kind rule --record-id rule.<name> \
     --content "<what must hold>" --rationale "<why>" \
     --strength should --serves <principle-id> \
     --path '<glob>' --ast '<query with @match>' --language <rust|typescript|python> \
     --flag-example '<bad snippet>' --flag-path <path> \
     --pass-example '<good snippet>' --pass-path <path> \
     --preview --json
   ```
3. Read `data.loop`: iterate on the query, scope, or examples until `proof == "proven"` and `repository.samples` match only real violations.
4. Repeat without `--preview` to write the draft, show the diff, and hand off acceptance.

A script rule proves itself on directories: one small project it must flag and one it must pass. The script runs in a copy of each, so make them hold only the files that show the break:
```bash
# whetstone/fixtures/no-raw-sql/flag/src/db.rs holds a raw_sql(...) call; pass/src/db.rs holds query(...)
wh change --kind rule --record-id rule.no-raw-sql \
  --content "SQL goes through query()." --rationale "<why>" --strength should \
  --path 'src/**' --validator 'sh whetstone/checks/no-raw-sql.sh' \
  --flag-fixture whetstone/fixtures/no-raw-sql/flag \
  --pass-fixture whetstone/fixtures/no-raw-sql/pass --preview --json
```
Commit the script and its fixtures before the person accepts the rule: `--accept` refuses a rule whose script is not committed.

**Soft rubrics (host-judged residual judgment):**
Only create a soft rubric for what remains *after* splitting out every mechanically checkable part of a principle.
1. Ask the owner for real repository examples of good and bad diffs.
2. Draft a `should` rule with `--rubric-scope` and 3–7 yes/no `--criterion` questions, each anchored with `--criterion-pass N=<text>`, `--criterion-flag N=<text>`, and optional `--criterion-unsure N=<when to abstain>`.
3. Preview with `--preview --json`, write the draft without `--preview`, and hand off calibration and acceptance to the owner.

For copy-pasteable flag recipes (templates, campaigns, categories, `yields-to`, packs, scripts), see [references/cli-patterns.md](references/cli-patterns.md).

### 4. Judging Soft Rubrics (and Pre-Land Scan Checks)
When `wh explain --base <ref> --json` (`data.rubrics[]`, `data.principles[].yields_to`), `wh explain --for <paths> --json`, or `wh check --json` (including `--ci --base <ref> --json` and `--scan --json`, `data.judgement[]` and `data.tradeoffs[]`) surfaces a soft rubric:
1. Evaluate each numbered criterion independently against the diff within the rubric's `scope`, recording `rule`, `rule_digest` and `criteria_digest` alongside any active `yields_to` trade-offs.
2. **Reasoning before verdict:** For every criterion, write brief concrete evidence citing file/line first, then emit `yes` (holds), `no` (flags), or `unsure` (abstain when context is insufficient or matches the criterion's `unsure` clause).
3. Never treat a rubric as a mechanical pass and never claim it satisfies or blocks a `must` gate. Mechanical rules declare how far an agent's fix may edit via `--edit-budget` (`flagged_lines_only`, `same_file_mechanical`, `delete_symbol`, `cross_file`; emitted as `editBudget` in `findings.json`, beside `agentsMay`); a rule that names none inherits the rulebook's `defaults.when_flagged` (`wh change --kind defaults`), and `default` clears a rule's own value. Only a person widens `--agents-may` or `--edit-budget`, on a rule or in the defaults, and rubrics never carry an edit budget.

### 4b. PR Review Mode ("Review as the Owner")
When asked to review a branch or PR against the rulebook:
1. Run the hard checks first: `wh check --base <base> --json`. Then get the brief: `wh explain --base <base> --format markdown` (purpose, trade-offs in play, principles, rubrics, hard checks).
2. Evaluate every rubric criterion the brief lists, reasoning before verdict, with concrete file:line citations (`yes`, `no` or `unsure`).
3. Write the review citing exact rule ids, principle ids and the `yields_to` trade-offs a decision went with or against. Never claim a rubric satisfies or blocks a `must` gate; the gate is `wh check`'s alone.

### 5. Closing the Feedback Loop (Append-Only Regressions)
Never overwrite a rule's existing regression corpus when fixing a false positive, escaped bug, or rubric disagreement — **append** the real case so it stays locked in permanently:

- **False positive ("rule cried wolf") on a hard rule:**
  1. Append the innocent code as a pass example with `--preview --json`:
     ```bash
     wh change --kind rule --record-id <rule-id> \
       --add-pass-example '<snippet>' --pass-path <file> \
       --pass-reason '<why this is valid>' --preview --json
     ```
  2. Confirm `data.loop` flips `proof` to `failing` (reproducing the false positive).
  3. Tighten the rule (a narrower `--ast` query, or `--exclude <glob> --exclude-reason '<why>'`, with `--exclude-until <date>` when it is temporary; `--exclude` replaces the list, so repeat the globs the rule keeps) in the same `wh change` command until `proof` returns to `proven`, then write the draft without `--preview`.
- **Reviewer correction ("turn my review into a rule"; a commit, range or patch):**
  1. Find what already reads the files: `wh change --from-diff <commit|a..b|patch> --json`, then read `data.matching_rules` and the ready commands in `permitted_actions`.
  2. Branch:
     - An existing hard rule should have caught it:
       ```bash
       wh change --from-diff <spec> --append-examples --kind rule --record-id <rule-id> --preview --json
       ```
       Verify the appended before→after flag/pass pair holds (or tighten the enforcer until it does), then write the draft.
     - An existing rubric should have caught it: append the changed lines to the criterion they answer, with the reviewer's reason:
       ```bash
       wh change --from-diff <spec> --append-criterion <N> --kind rule --record-id <rubric-id> --rationale "<why the before flags>" --preview --json
       ```
     - The correction is a trade-off, not a pattern (the reviewer preferred one principle over another): add the `yields_to`, with its reason, to the principle with `wh change --kind principle` (the pointer in `permitted_actions` restates its current trade-offs); a diff has nothing to add there.
     - A new concern: draft a narrow hard rule (or a boundary validator or lint), or split residual judgment into a soft rubric; validate with `--preview --history 50`. When no rule reads the files, `data.draft_rule.command` (also first in `permitted_actions`) already carries the removed lines as `--flag-example`, the added lines as `--pass-example` and the diff's files as `--path`: replace each `<...>` placeholder (id, `--content`, `--rationale`, `--serves`, strength, and the enforcer: `--ast`/`--language` or the flag that fits) and run it. Nothing is guessed: a diff that only adds lines has no flag example (`data.draft_rule.missing`), so add one.
  3. Write the draft and hand off acceptance to a person (Workflow 8).
- **Soft rubric disagreement (no diff to hand):**
  Append the real boundary case directly to criterion `N` without disturbing other criteria:
  ```bash
  wh change --kind rule --record-id <rule-id> \
    --add-criterion-pass '1=<input> — <why it passes>' \
    --add-criterion-flag '2=<input> — <why it flags>' \
    --preview --json
  ```

### 6. Project Rulebook Effectiveness Audit
When asked whether rules are working, noisy, stale, or ready to graduate (`should -> must`):
1. Print `wh dash --format markdown` **verbatim** first.
2. Start from what is owed: `wh explain decisions --json` (`--history 50` to replay each rule) lists every rule past its review date or with an expired exclusion, with its facts and a command per outcome in `commands`. Put the facts beside the outcomes and let the person choose; extending needs their reason.
3. For the other rules, collect zero-DB diagnostics: `wh check --json` (`data.retire_candidates`: each rule worth retiring with one mechanical reason, `duplicate`, `scope_rot` or `fought_not_followed`; `duration_ms`, `files_in_scope`, `finding_count`, `suppression_count`, `suppression_delta`), `wh explain <rule-id> --json` (`data.trajectory`: scope rot, inline suppressions, `exclude`/`when_flagged.unsure` narrowing churn, `tolerate` burn-down, strength trajectory, proof depth, and `caught`, `fought` and `escapes`; `data.last_flagged`: the newest of the last 50 commits an AST or `whetstone/checks/` script rule flagged at (a script replay past 3 seconds gives the `--history` command instead), information only and never a reason to retire), and for AST/`whetstone/checks/` script rules, `wh check --rule <rule-id> --history 50 --json` (and `wh change --preview --history 50 --json` for candidate edits).
4. Report raw, honest per-rule facts — **never** compute a blended health score or A–F grade, and **never** treat 0 flags on `main` as a dead `must` rule (check `files_in_scope` and `--history` scope activity instead).
5. Propose concrete next commands: `--add-pass-example` to tighten false positives, `--from-diff <commit> --append-examples` (or `--append-criterion <N>` for a rubric) for escaped bugs, promote proven low-noise `should` rules (`< 10%` historical flag rate) to `must`, or `--retire` dead weight, starting with the `retire_candidates` (a person decides and accepts).

### 7. Held-Out Soft Rubric Calibration
To verify soft rubrics stay grounded instead of becoming theatre:
1. Sample 20–50 held-out real repository diffs touching the rubric's `paths` — **never** evaluate a rubric on the examples inside its own prompt.
2. Collect owner ground-truth labels (`pass` / `flag` / `unsure`) per criterion and run the host judge using the reasoning-before-verdict schema (`references/rubric-judgement-v1.schema.json`).
3. Report per criterion: chance-corrected **Cohen's $\kappa$** (`< 0.6` → rewrite/split/retire), **flag precision** (target `>= 90%`, `< 10%` EFP), **`unsure` rate** (`5–20%` sweet spot; `0%` overconfident, `> 35%` underspecified), and **discriminability** (flag criteria answering `yes` 100% of the time).
4. Fold disagreements back with `--add-criterion-pass` / `--add-criterion-flag`, then judge again: a changed criterion makes a calibration stale.
5. Record the run that judged the rubric as it stands: write its whole counts to a JSON file, draft them with `wh change --kind rule --record-id <rubric-id> --calibration <file>`, and hand off acceptance. Re-calibrate when `wh explain <rubric-id>` says `stale` or the judge model changes.

See [references/effectiveness-and-calibration.md](references/effectiveness-and-calibration.md) for full audit and calibration tables and formulas.

### 7b. Harden a Rubric
A rubric criterion whose good and bad cases share a pattern belongs in a hard rule. Whetstone judges nothing here: finding the pattern is your work, and the rule's examples prove it.
1. Read the criteria: `wh explain <rubric-id> --json`. `data.rubric.criteria[]` counts each one's anchors and those from corrections (`escaped`); `read_for_pattern` marks the ones worth reading first. The anchors themselves are in `data.rule.enforcer.criteria[].examples`.
2. State in one sentence what the flag anchors share and the pass anchors lack. If you cannot, stop: the criterion stays judgment.
3. Walk the ladder and take the first rung that holds the sentence: make the break impossible (structure or types), a native lint, an AST query, a script, a test. The first rung is a code change to propose to the person, not a rule to graduate into.
4. Draft the hard rule and graduate the criterion in one preview:
   ```bash
   wh change --kind rule --record-id rule.<name> \
     --content "<what must hold>" --rationale "<why>" --strength should --serves <principle-id> \
     --path '<glob>' --ast '<query with @match>' --language <rust|typescript|python> \
     --graduate <rubric-id>=<N> --preview --json
   ```
   For a rule the rulebook already holds, `--record-id` and `--graduate` are enough. Add `--history 50` to see what an AST or `whetstone/checks/` script rule would have flagged.
5. Read `data.graduation`: `carried` anchors name a file and become the rule's examples; `not_carried` ones are prose, so write a `--flag-example` and `--pass-example` for what they said. The request is refused when the rule gets a carried anchor wrong or ends unproven: correct the rule, not the anchor. When `carried` would be empty it is refused to an agent: give the criterion an anchor the rule can run (`--from-diff <commit> --append-criterion <N>`), or hand the command to the person. Check too that `data.loop`'s repository matches are real breaks.
6. If the hard rule covers only part of the question, do not graduate: draft it on its own and keep the criterion.
7. Write the draft without `--preview` and hand off acceptance. The rubric records what graduated, its later criteria move down by one, and the last one to leave retires it.

### 8. Human Governance Handoff
After writing any draft into `whetstone/rulebook.json`:
1. Display the current state and pending diffs verbatim via `wh dash --format markdown` (or summarize only the exact pending diff returned by `wh change --json` if the full map was already shown).
2. Stop and give the person the exact acceptance options:
   - Terminal: `wh change --accept --rationale "<why>"` (or `wh change --withdraw` to discard)
   - Interactive TUI: `wh dash` → `P` (Pending Drafts) → `A` (Accept)
3. On teams with branch protection, remind the person that accepting commits `whetstone/rulebook.json` for review via pull request.
