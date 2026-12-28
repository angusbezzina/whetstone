# Rule Effectiveness Audit & Soft Rubric Calibration

Use these two operator workflows to assess **validation quality** and **rule value** over time using only Git history, the live repository, and additive host receipts—zero database, zero daemon, and zero blended health scores.

## Hard Prohibitions (Never Violate)

1. **Never invent a blended health score** (no A–F grades, 0–100 scores, or weighted composites). Present raw, verifiable per-rule facts side by side.
2. **Never treat 0 flags on `main` as a dead `must` rule.** A healthy `must` rule prevents violations from ever reaching `main`. Measure whether it is active via `files_in_scope` and `--history N` scope activity (`commits_in_scope`), not by counting violations on `main`.
3. **Never self-grade a soft rubric on the examples inside its own prompt.** Prompt examples are training anchors; calibration must run exclusively on held-out real repository diffs.

---

## Workflow A: Project Rulebook Effectiveness Audit

Run when the owner asks "are our rules actually helping?", "which rules are noisy or stale?", or before graduating `should` rules to `must`.

### Step 1 — Display the full rulebook verbatim
Run `wh dash --format markdown` and print its output **verbatim** before any analysis.

### Step 2 — Start from the decisions owed
```bash
wh explain decisions --history 50 --json
```
`data.decisions[]` holds each rule past its review date or with an exclusion past its last day: `reasons`, `age_days`, `trajectory`, `last_flagged`, `retire_candidate`, `history`, `stalled` for a tolerated count that has not fallen, `rubric` for a rubric, and one runnable command per outcome in `commands` (promote, tighten, extend, retire; renew or drop an expired exclusion). A person picks the outcome.

### Step 3 — Gather zero-DB diagnostics for the other rules
1. **Per-gate runtime, scope & inline suppressions:**
   ```bash
   wh check --json
   ```
   Read `data.gates[]`: `duration_ms`, `files_in_scope`, `finding_count`, `suppression_count` (and `suppression_delta` when checking with `--base <ref>`).
2. **Per-rule Git trajectory:**
   For every rule under review:
   ```bash
   wh explain <rule-id> --json
   ```
   Read `data.trajectory`:
   - `files_in_scope` / `scope_rot` (`0` files = dead path after a refactor)
   - `suppression_count` (exact-code inline `#[allow(...)]`, `# noqa:`, `eslint-disable`, `biome-ignore`)
   - `tolerate_history` (falling burn-down e.g. `42 -> 28 -> 9` vs. unchanged for months = stalled debt)
   - `narrowing_churn` (repeated commits editing `exclude` or `when_flagged.unsure` = chronic friction)
   - `strength_trajectory` (`should -> must`, `must -> should`, `tolerate -> must`)
   - `proof_depth` (`total_examples`, `added_post_creation`, `cited_examples`)
   - `caught` (commits among the last 50 whose flag a later commit fixed; `null` when a replay cannot say, which is not zero)
   - `fought` (`exclusions` it names now, `narrowing_edits` since it was written, inline `suppressions`). One added exclusion is in both of the first two, so never add them up.
   - `escapes` (examples a correction added with `--from-diff`: what the rule missed; `by_criterion` for a rubric). A correction usually adds a flag and a pass example, and each counts.
3. **Git history backtesting (AST & `whetstone/checks/` script rules):**
   ```bash
   wh check --rule <rule-id> --history 50 --json
   ```
   Read `data.history[0]`:
   - `commits_in_scope / commits_inspected` — scope activity (0 in-scope commits over 50 commits = dormant rule)
   - `historical_flag_rate` — target `< 10%` (`< 1 / 10` commits) before promoting `should -> must`
   - `commits_fixed_later` vs. `commits_survived_to_head` — high survival across idioms flags likely Effective False Positive (EFP) risk!
   - `commits_no_verdict` — commits where the script reached no verdict; the flag rate leaves them out
   - A rule that cannot be replayed reports `replayable: false` and why in `not_replayable` (`enforcer_kind`, `command_not_self_contained`, `tool_missing`); do not fabricate replay numbers for it.
   - To test a candidate fix before writing: `wh change --kind rule --record-id <rule-id> ... --preview --history 50 --json`.
4. **What a blocking rule catches in CI:**
   A must rule's catches never reach `main`, so count them where they happen. When rules flag, `wh check --ci --format annotations` ends with one `whetstone/policy failed: <rule id>` line per blocking rule (`data.failed_must` in the JSON), and the scaffolded workflow copies the lines to the job summary. Count them per rule over your CI's run history, one per pull request rather than one per run. A rule that reached no verdict or lacks proof fails the check without such a line; one that lacks proof is an `::error` on the rulebook.
5. **Optional Forge / host outcomes (when the host tracks PR/issue outcomes):**
   If the repository uses `references/finding-outcome-v1.schema.json` or GitHub PR/issue history (`wh act` markers):
   - **Fix Rate** = `merged / (merged + closed_unmerged)`
   - **Effective False-Positive (EFP) Rate** = `(dismissed_fp + quiet_closed) / total_acted` (Tricorder trigger: `> 10%` EFP → audit, narrow, or retire).

### Step 4 — Report raw per-rule facts & concrete next commands
Present a plain Markdown table of raw facts per rule (Strength, Proof & Examples, `files_in_scope`, `duration_ms`, Inline Suppressions, Narrowing Churn, Caught, Fought, Escapes, Tolerate Trajectory, History Flag Rate / Fixed vs. Survived), followed by specific action commands:

- **Scope rot (`files_in_scope == 0`):** Update paths (`wh change --kind rule --record-id <id> --path '<new-glob>' --preview`) or retire (`wh change --retire <id> --rationale "Scope removed in refactor."`).
- **High EFP / surviving idioms / high suppression rate (`> 10–25%`):** Append false positive with `--add-pass-example` and narrow `--exclude` or `--ast`, or `--retire` if the signal isn't worth the friction.
- **Escaped bug:** Lock it in permanently with `wh change --from-diff <commit> --append-examples --kind rule --record-id <id> --preview` (for a rubric, `wh change --from-diff <commit> --append-criterion <N> --kind rule --record-id <id> --rationale <why> --preview`).
- **Stable, proven `should` rule (`< 10%` historical flag rate, low survival noise):** Propose graduation (`wh change --kind rule --record-id <id> --strength must --preview`).
- **Expired exclusion:** It still excludes. Renew it with a later day (`wh change --kind rule --record-id <id> --renew-exclude '<glob>' --exclude-until 2027-06-30`) or drop it with the command in `commands.drop_exclusions`.
- **Tolerated count above what is found (`data.tolerate_slack`):** Lower it (`wh change --ratchet`). At zero the rule is written as must, unproven until a date if it lacks examples: add them.
- **Stalled `tolerate` rule:** Confirm with the owner whether to burn down remaining breaks or convert/retire.

---

## Workflow B: Held-Out Soft Rubric Calibration

Soft rubrics (`enforcer.kind == "rubric"`) never run mechanically. Calibrate them empirically whenever a rubric is created, its scope or a criterion changes (`wh explain <rubric-id>` then says the recorded calibration is `stale`), or the host `judge_model` changes.

### Step 1 — Sample 20–50 held-out real repository diffs
Select 20–50 recent commits touching the rubric's `paths` (e.g., `git log -n 50 --format='%H %s' -- <paths>`). Verify none of those diffs appear inside the rubric's existing `criteria[].examples`.

### Step 2 — Collect owner ground-truth labels
For each sampled diff and each numbered criterion `1..K`, ask the owner to label `pass` (`yes`), `flag` (`no`), or `unsure` with a one-line reason on disagreements or edge cases.

### Step 3 — Run the host judge (reasoning before verdict)
For each sampled diff, evaluate the rubric strictly in the shape of `references/rubric-judgement-v1.schema.json`:
- Include `rule`, `rule_digest`, `criteria_digest`, `commit`, `judge_model`, and `criteria[]` with `{index, reasoning, answer: "yes" | "no" | "unsure", evidence?}`.
- Always write concrete diff evidence in `reasoning` *before* choosing `answer`.

### Step 4 — Compute per-criterion calibration metrics
For every criterion `1..K`, compute and report raw metrics (never average across criteria into one hidden grade):

| Metric | Formula / Meaning | Action Threshold |
| --- | --- | --- |
| **Cohen's $\kappa$** | Chance-corrected agreement between judge and owner (`(p_o - p_e) / (1 - p_e)`) | `< 0.60` → rewrite, split, or retire criterion |
| **Flag precision** | `true_flags / (true_flags + false_flags)` on non-`unsure` judgements | Target `>= 90%` (`< 10%` EFP) |
| **Abstention (`unsure`) rate** | `unsure_count / total_diffs` | Sweet spot `5–20%`; `0%` = overconfident, `> 35%` = underspecified |
| **Discriminability** | Fraction of diffs where the criterion answers `no` or `unsure` | `100%` `yes` across 20–50 diffs → dead/uninformative criterion (tighten or retire) |

### Step 5 — Fold disagreements back into the rubric
For every judge/owner disagreement, append the real held-out boundary case directly to criterion `N` without replacing existing anchors:

```bash
wh change --kind rule --record-id <rubric-id> \
  --add-criterion-pass '1=<snippet> — <owner rationale>' \
  --add-criterion-flag '2=<snippet> — <owner rationale>' \
  --preview --json
```

If a criterion's `unsure` boundary needs sharpening, update the rubric draft and hand off `wh change --accept` to the owner. Either edit makes a calibration stale, so judge the held-out diffs again before recording one.

### Step 6 — Record the result
Write the counts of the run that judged the rubric as it now stands to a JSON file, one entry per criterion:

```json
{
  "judge": "<judge model>",
  "samples": 24,
  "criteria_digest": "sha256:<the criteria_digest judged>",
  "criteria": [
    {"criterion": 1, "agree": 20, "disagree": 2, "flags": 6, "flags_confirmed": 5, "unsure": 2}
  ]
}
```

The counts are whole numbers: `flags` is the diffs the judge flagged, `flags_confirmed` those the owner flagged too. `date` is optional (today). `criteria_digest` comes with the rubric in `data.judgement[]` and `data.rubrics[]`: with it, wh refuses the file when the scope or a criterion changed since. `rule_digest` is stricter: any edit to the rule, such as a new review date, refuses the file. Then draft it and hand off acceptance:

```bash
wh change --kind rule --record-id <rubric-id> --calibration calibration.json
```

A criterion with three or more anchors from corrections, or one the judge never flagged and never disagreed on, is marked `read_for_pattern` in `wh explain <rubric-id> --json`: see whether a tool can answer it (Workflow 7b in the Skill).
