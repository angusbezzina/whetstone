---
name: whetstone
description: Operate a repository's Whetstone rulebook through the five-command `wh` CLI (`init`, `dash`, `change`, `check`, `explain`). Use when onboarding a repository to Whetstone, displaying the rulebook hierarchy, drafting or tightening hard rules and soft rubrics, judging rubric criteria against a diff, closing false-positive or escaped-bug feedback loops, explaining findings, or auditing rule effectiveness.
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
- **Human governance:** A rule takes force only when a person commits `whetstone/rulebook.json`. Agents draft changes and stop for human acceptance; never attempt to widen `--sweep-class` or pass `--allow-commands` as an agent.

## Core Workflows

### 1. Pre-Edit Brief & Checking
Before editing files, and again before pushing:
1. Ask for the scope brief: `wh explain --for <path>... --json`. Read every applicable rule, its strength (`must`, `tolerate`, `should`), its chain up to purpose, and any soft rubric criteria.
2. Check staged changes before commit (`wh check --staged --json`) and branch changes before push (`wh check --base <default-branch> --json`).
3. On a failed `must` rule: repair the code (never weaken the rule) and recheck with the exact `recheck_command` returned in the finding. On a `tolerate` rule: never raise its tolerated count; lower it when breaks fall (`wh change --kind rule --record-id <id> --tolerate <lower>`).
4. To understand any rule, principle, campaign, finding fingerprint, or `purpose`: run `wh explain <target> --json`.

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
4. Show the drafted hierarchy verbatim with `wh dash --format markdown`, then hand off acceptance (`wh change --accept --rationale "Adopt initial rulebook."`) and gate wiring (`wh init --action wire --hooks --ci`).

### 3. Authoring & Proving Rules (Hard Checks & Soft Rubrics)
Always start new rules as `should` (or `tolerate <count>` when adopting on existing debt) and prove them with examples before promoting to `must`.

**Hard rules (mechanical enforcers):**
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

**Soft rubrics (host-judged residual judgment):**
Only create a soft rubric for what remains *after* splitting out every mechanically checkable part of a principle.
1. Ask the owner for real repository examples of good and bad diffs.
2. Draft a `should` rule with `--rubric-scope` and 3–7 yes/no `--criterion` questions, each anchored with `--criterion-pass N=<text>`, `--criterion-flag N=<text>`, and optional `--criterion-unsure N=<when to abstain>`.
3. Preview with `--preview --json`, write the draft without `--preview`, and hand off calibration and acceptance to the owner.

For copy-pasteable flag recipes (templates, campaigns, categories, `yields-to`, packs, scripts), see [references/cli-patterns.md](references/cli-patterns.md).

### 4. Judging Soft Rubrics
When `wh explain --for <paths> --json` or `wh check --json` (`data.judgement[]`) surfaces a soft rubric:
1. Evaluate each numbered criterion independently against the diff within the rubric's `scope`.
2. **Reasoning before verdict:** For every criterion, write brief concrete evidence citing file/line first, then emit `yes` (holds), `no` (flags), or `unsure` (abstain when context is insufficient or matches the criterion's `unsure` clause).
3. Never treat a rubric as a mechanical pass and never claim it satisfies or blocks a `must` gate.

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
  3. Tighten the rule (`--exclude <glob>` or a narrower `--ast` query) in the same `wh change` command until `proof` returns to `proven`, then write the draft without `--preview`.
- **Escaped bug / reviewer correction (commit, range, or patch):**
  ```bash
  wh change --from-diff <commit|a..b|patch> --append-examples \
    --kind rule --record-id <rule-id> --preview --json
  ```
  Verify the appended before→after flag/pass pair holds (or tighten the enforcer until it does), then write the draft.
- **Soft rubric disagreement:**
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
2. Collect zero-DB diagnostics: `wh check --json` (`duration_ms`, `files_in_scope`, `finding_count`, `suppression_count`, `suppression_delta`), `wh explain <rule-id> --json` (`data.trajectory`: scope rot, inline suppressions, `exclude`/`sweep_unsure` narrowing churn, `tolerate` burn-down, strength trajectory, proof depth), and for AST/`whetstone/checks/` script rules, `wh check --rule <rule-id> --history 50 --json` (and `wh change --preview --history 50 --json` for candidate edits).
3. Report raw, honest per-rule facts — **never** compute a blended health score or A–F grade, and **never** treat 0 flags on `main` as a dead `must` rule (check `files_in_scope` and `--history` scope activity instead).
4. Propose concrete next commands: `--add-pass-example` to tighten false positives, `--from-diff <commit> --append-examples` for escaped bugs, promote proven low-noise `should` rules (`< 10%` historical flag rate) to `must`, or `--retire` dead weight.

### 7. Held-Out Soft Rubric Calibration
To verify soft rubrics stay grounded instead of becoming theatre:
1. Sample 20–50 held-out real repository diffs touching the rubric's `paths` — **never** evaluate a rubric on the examples inside its own prompt.
2. Collect owner ground-truth labels (`pass` / `flag` / `unsure`) per criterion and run the host judge using the reasoning-before-verdict schema (`references/rubric-judgement-v1.schema.json`).
3. Report per criterion: chance-corrected **Cohen's $\kappa$** (`< 0.6` → rewrite/split/retire), **flag precision** (target `>= 90%`, `< 10%` EFP), **`unsure` rate** (`5–20%` sweet spot; `0%` overconfident, `> 35%` underspecified), and **discriminability** (flag criteria answering `yes` 100% of the time).
4. Fold disagreements back with `--add-criterion-pass` / `--add-criterion-flag` and re-calibrate whenever `rule_digest` or `judge_model` changes.

See [references/effectiveness-and-calibration.md](references/effectiveness-and-calibration.md) for full audit and calibration tables and formulas.

### 8. Human Governance Handoff
After writing any draft into `whetstone/rulebook.json`:
1. Display the current state and pending diffs verbatim via `wh dash --format markdown` (or summarize only the exact pending diff returned by `wh change --json` if the full map was already shown).
2. Stop and give the person the exact acceptance options:
   - Terminal: `wh change --accept --rationale "<why>"` (or `wh change --withdraw` to discard)
   - Interactive TUI: `wh dash` → `P` (Pending Drafts) → `A` (Accept)
3. On teams with branch protection, remind the person that accepting commits `whetstone/rulebook.json` for review via pull request.
