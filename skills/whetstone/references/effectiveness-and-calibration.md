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

### Step 2 — Gather zero-DB diagnostics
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
3. **Git history backtesting (AST & `whetstone/checks/` script rules):**
   ```bash
   wh check --rule <rule-id> --history 50 --json
   ```
   Read `data.history[0]`:
   - `commits_in_scope / commits_inspected` — scope activity (0 in-scope commits over 50 commits = dormant rule)
   - `historical_flag_rate` — target `< 10%` (`< 1 / 10` commits) before promoting `should -> must`
   - `commits_fixed_later` vs. `commits_survived_to_head` — high survival across idioms flags likely Effective False Positive (EFP) risk!
   - Non-replayable enforcers (`lint`, `formatter`, `test`, `rubric`) honestly report `replayable: false`; do not fabricate replay numbers for them.
   - To test a candidate fix before writing: `wh change --kind rule --record-id <rule-id> ... --preview --history 50 --json`.
4. **Optional Forge / host outcomes (when the host tracks PR/issue outcomes):**
   If the repository uses `references/finding-outcome-v1.schema.json` or GitHub PR/issue history (`wh act` markers):
   - **Fix Rate** = `merged / (merged + closed_unmerged)`
   - **Effective False-Positive (EFP) Rate** = `(dismissed_fp + quiet_closed) / total_acted` (Tricorder trigger: `> 10%` EFP → audit, narrow, or retire).

### Step 3 — Report raw per-rule facts & concrete next commands
Present a plain Markdown table of raw facts per rule (Strength, Proof & Examples, `files_in_scope`, `duration_ms`, Inline Suppressions, Narrowing Churn, Tolerate Trajectory, History Flag Rate / Fixed vs. Survived), followed by specific action commands:

- **Scope rot (`files_in_scope == 0`):** Update paths (`wh change --kind rule --record-id <id> --path '<new-glob>' --preview`) or retire (`wh change --retire <id> --rationale "Scope removed in refactor."`).
- **High EFP / surviving idioms / high suppression rate (`> 10–25%`):** Append false positive with `--add-pass-example` and narrow `--exclude` or `--ast`, or `--retire` if the signal isn't worth the friction.
- **Escaped bug:** Lock it in permanently with `wh change --from-diff <commit> --append-examples --kind rule --record-id <id> --preview` (for a rubric, `wh change --from-diff <commit> --append-criterion <N> --kind rule --record-id <id> --rationale <why> --preview`).
- **Stable, proven `should` rule (`< 10%` historical flag rate, low survival noise):** Propose graduation (`wh change --kind rule --record-id <id> --strength must --preview`).
- **Stalled `tolerate` rule:** Confirm with the owner whether to burn down remaining breaks or convert/retire.

---

## Workflow B: Held-Out Soft Rubric Calibration

Soft rubrics (`enforcer.kind == "rubric"`) never run mechanically. Calibrate them empirically whenever a rubric is created, its `digest` changes, or the host `judge_model` changes.

### Step 1 — Sample 20–50 held-out real repository diffs
Select 20–50 recent commits touching the rubric's `paths` (e.g., `git log -n 50 --format='%H %s' -- <paths>`). Verify none of those diffs appear inside the rubric's existing `criteria[].examples`.

### Step 2 — Collect owner ground-truth labels
For each sampled diff and each numbered criterion `1..K`, ask the owner to label `pass` (`yes`), `flag` (`no`), or `unsure` with a one-line reason on disagreements or edge cases.

### Step 3 — Run the host judge (reasoning before verdict)
For each sampled diff, evaluate the rubric strictly in the shape of `references/rubric-judgement-v1.schema.json`:
- Include `rule`, `rule_digest`, `commit`, `judge_model`, and `criteria[]` with `{index, reasoning, answer: "yes" | "no" | "unsure", evidence?}`.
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

If a criterion's `unsure` boundary needs sharpening, update the rubric draft and hand off `wh change --accept` to the owner. Re-run held-out calibration whenever `rule_digest` or `judge_model` changes.
