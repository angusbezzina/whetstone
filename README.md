<div align="center">
  <img src="assets/logo.svg" alt="Whetstone" width="84" height="84" />
  <h1>Whetstone</h1>
  <p><strong>Ensure your team and their agents make decisions as you would — without you in the room.</strong></p>
</div>

Whetstone turns your repository's purpose, principles, and standards into one committed rulebook — `whetstone/rulebook.json` — enforced mechanically at Git hooks and CI alongside rubrics for judgment calls. It keeps no database, calls no model, and holds the same bar no matter which teammate or coding agent wrote the code.

## Contents

- [Why Whetstone](#why-whetstone)
- [Quick start](#quick-start)
- [The five commands](#the-five-commands)
- [How rules work](#how-rules-work)
- [Dashboard and exports](#dashboard-and-exports)
- [Gates, scans, and CI](#gates-scans-and-ci)
- [Agent Skill (recommended)](#agent-skill-recommended)

---

## Why Whetstone

Scaling your judgment across a team and their coding agents breaks down between prose docs and bare linters:

| Approach | Enforced automatically? | Captures your *why* & trade-offs? | Structured for agents & CI? |
| --- | --- | --- | --- |
| `AGENTS.md` / docs | No — easily ignored or forgotten | Yes | No |
| Raw linters & formatters | Yes | No — bare errors without context | Partially |
| **Whetstone** | **Yes** (pre-commit, pre-push, CI) | **Yes** (purpose → principles → rules & rubrics) | **Yes** (typed JSON envelope & `findings.json`) |

- **Codified judgment, one committed file.** `whetstone/rulebook.json` ([schema](references/rulebook.schema.json)) holds your purpose, principles (including which yields to which), mechanical rules, and soft rubrics. Revisions are Git commits, the decision log is Git history, and changes go through normal pull requests.
- **Same bar for every contributor and tool.** Pre-commit, pre-push, and the required `whetstone/policy` CI check run wherever code is committed or pushed — across teammates, editors, and coding agents alike.
- **Zero store, zero model calls.** Whetstone requires only `git`. It holds no external database and never invokes an LLM; hosts (CI, GitHub Actions, or coding agents) read its typed outputs directly.

---

## Quick start

### 1. Install

Requires only `git`:

```bash
curl -fsSL https://raw.githubusercontent.com/angusbezzina/whetstone/main/install.sh | sh
wh --help   # lists init, dash, change, check, and explain
```

Or build from source (Rust 1.80+):

```bash
cargo build --release
mkdir -p ~/.local/bin
cp target/release/whetstone ~/.local/bin/whetstone
ln -sf ~/.local/bin/whetstone ~/.local/bin/wh
```

> Releases before v0.13.0 are an earlier product. If `wh --help` lists commands other than the five below, check `which -a wh`.

### 2. Commit and wire your first rulebook

```bash
# Guided terminal setup (or run the non-interactive commands below)
wh init

# Non-interactive equivalent
wh init --action agree \
  --purpose "What this project exists to do." \
  --principle starting --starter all
wh change --accept --rationale "Adopt the first rulebook."

# Wire Git pre-commit/pre-push hooks, CI workflow, and AGENTS.md contract block
wh init --action setup
```

`--action agree` drafts `whetstone/rulebook.json` (a starter rule with no fixtures yet may block unproven for 30 days, and the output says so) using built-in principle packs (`pstack`, `mattpocock`, or custom `--custom-principle` / `whetstone/principles/*.json`). `wh change --accept` commits only the rulebook. `--action setup` installs chaining Git hooks, scaffolds `.github/workflows/whetstone.yml` and `whetstone/checks/`, and adds a short `AGENTS.md` contract block. Every init action supports `--dry-run`.

---

## The five commands

| Command | Purpose |
| --- | --- |
| `wh init` | Inspect the repo, draft purpose/principles/starter rules, and wire hooks and CI. |
| `wh dash` | Open the interactive terminal dashboard, print Markdown/TSV/JSON, or export HTML. |
| `wh change` | Draft, edit, preview, probe, ratchet, import/export, retire, accept, or withdraw rulebook changes. |
| `wh check` | Run gates (`--staged`, `--base`, `--ci`), `--scan`, `--fixtures`, or `--history N`. |
| `wh explain` | Explain any rule, finding, principle, campaign or `purpose`, list the `decisions` owed, or give the decision brief for a change (`--for <paths>`, `--base <ref>`, `--format markdown`). |

Running bare `wh` inside a repository prints a read-only map of your rulebook. Every command accepts `--json` (and emits JSON automatically when piped), returning one typed `whetstone.command-response.v1` envelope ([schema](references/command-response-v1.schema.json)) with machine-readable exit codes and never prompting.

---

## How rules work

Every rule lives under a clear chain — **Purpose → Campaigns → Principles (in Categories) → Rules** — so every check traces back to a reason.

### Strengths

| Strength | Behavior |
| --- | --- |
| `must` | Blocks pre-commit, pre-push, and CI gates (`FAIL`). Needs a flag and a pass example. |
| `tolerate` | Tracks an existing debt count across the tree. Fails pre-push/CI only if breaks rise; the count only falls, and at `0` the rule is written as `must`. |
| `should` | Reports warnings without blocking gates and emits findings during `wh check --scan`. |

A `should` or `tolerate` rule is a trial, so it carries a date to decide it by ([Deciding on evidence](#deciding-on-evidence)).

### Enforcers

| Kind | Enforcer | How it runs |
| --- | --- | --- |
| **Hard** | `formatter` / `lint` (`--code`) / `test` | Delegates to your repository's native formatter, linter, or test command. |
| **Hard** | `ast` (`--language`) | Tree-sitter query (`@match`) for type-independent syntax native tools miss ([signal strategies](references/signal-strategies.md)). |
| **Hard** | `validator` | Executable script under `whetstone/checks/` emitting `path:line message` (contract in `whetstone/checks/README.md`). |
| **Soft** | `rubric` | `should`-only; 3–7 yes/no/unsure criteria with pass/flag examples surfaced for a host to judge (`judged_by_host`, never blocks in `wh`). A criterion a tool can check graduates into a hard rule. |

### Drafting, proving, and iterating

Every rule drafted with `wh change` is **probed** against the repository before writing so broken queries, missing tools, or empty scopes fail fast. Rules prove themselves with runnable `--flag-example` and `--pass-example` fixtures:

```bash
# Draft a proven AST rule serving a principle (add --preview to test without writing)
wh change --kind rule --record-id rule.no-dbg --serves principle.clean-code \
  --content "Source has no dbg! macro." --rationale "Debug output is unfinished work." \
  --strength must --path 'src/**' \
  --ast '((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))' --language rust \
  --flag-example 'fn f() { dbg!(1); }' --flag-path src/lib.rs \
  --pass-example 'fn f() {}' --pass-path src/lib.rs

# Prove examples, backtest over Git history, and append regressions over time
wh check --fixtures
wh check --rule rule.no-dbg --history 50
wh change --kind rule --record-id rule.no-dbg \
  --add-pass-example 'fn doc() {}' --pass-path src/lib.rs --preview
wh change --from-diff HEAD --append-examples --kind rule --record-id rule.no-dbg --preview
```

### The decision brief and review corrections

Before a change, `wh explain --for <paths>` (or `--base <ref>` for a branch, `--format markdown` for a readable page) gives the rules that cover those files and only the part of the rulebook above them that they lead to: the principles they serve with their reasons, the trade-offs in play (`X yields to Y`), the campaigns they serve, the rubrics to grade the change against and, for files no rule reads, the purpose and the principles' statements. When a check passes but a rubric covers the change, it ends with `Judgement owed (not checked by wh): …` and the exact brief command, because no tool judged it.

After a review, `wh change --from-diff <commit> --json` lists the rules that already read the corrected files with the command that tightens each: `--append-examples` for a hard rule, or `--append-criterion <N> --rationale <why>` to anchor a rubric criterion with the changed lines and the reviewer's reason. When no rule reads those files, it says so and returns the command that drafts a new rule (`data.draft_rule`): the removed lines as flag examples, the added lines as pass examples, each at its file, and `--path` set to the diff's files, with `<...>` placeholders for what only you can say (the id, the statement, the reason, the principle, the strength and the enforcer). Fill them in and run it; it previews the rule against those examples.

```bash
wh explain --base main --format markdown
wh change --from-diff HEAD --json
wh change --from-diff HEAD --append-criterion 2 --kind rule --record-id rule.api-names \
  --rationale "A noun-only name hides the side effect." --preview
```

### Deciding on evidence

**A must rule needs proof.** A check never seen to fail proves nothing, so `wh change` refuses to write a must rule without a flag and a pass example its enforcer can run, `--accept` refuses one written by hand, and `wh check --ci` fails on one already in the rulebook. A command rule is proven by fixtures, or by examples with a path when it runs a `whetstone/checks/` script; prose proves nothing. A rule may block unproven until a date, with a reason: `--unproven-until` and `--unproven-reason`. With no rule named, they cover every unproven must rule, which is how an existing rulebook adopts this:

```bash
wh change --unproven-until 2027-03-31 --unproven-reason "Adding examples rule by rule."
wh change --accept
```

**Every other rule has a decision date.** A new should or tolerate rule gets `review_by`, 30 days on (`wh change --kind defaults --review-days <N>` sets the period). Past it, `wh check` ends with `Decision owed: …`, which never changes the verdict. `wh explain decisions` (`--history <N>` to replay each rule, `--format markdown`) gives the facts and one command per outcome: promote, tighten, extend or retire.

**The facts come from Git, side by side and never as a score.** `wh explain <rule>` shows what a rule *caught* (flagged commits that a later commit fixed), how it was *fought* (exclusions, narrowing edits, inline suppressions) and what *escaped* it (examples a correction added). An exclusion can say why and until when; once past its day, a check names it (`Expired: …`), it keeps excluding, and a decision is owed.

**A tolerated count only falls.** When a check finds fewer breaks than a rule holds, it says so (`Ratchet: …`), and `wh change --ratchet` lowers the counts to what was measured. A command that fails with a status other than 1 gives no count.

**A rubric criterion can graduate.** When a tool can answer a criterion, `--graduate` moves it into a hard rule, which its examples must prove. Anchors that name a file become examples of that rule; prose anchors are listed and left behind, and when none is carried only a person can graduate the criterion. When the last criterion leaves, the rubric is retired. `--calibration <file>` records how a host's judge compared with people, as whole counts, and `wh explain <rubric>` says whether that is `never`, `stale` or `current`.

```bash
wh change --kind rule --record-id rule.no-dbg --exclude 'src/gen/**' \
  --exclude-reason "Generated by the build." --exclude-until 2027-01-31
wh change --kind rule --record-id rule.api-names --review-by 2027-04-30 --review-reason "One more release."
wh change --ratchet --preview
wh change --kind rule --record-id rule.no-panic --graduate rule.errors=1 --preview
```

### Keeping the rulebook small

A rule that runs the same check as another (the same enforcer over the same files in the same mode) is refused when it is drafted, naming the rule that already runs it; prose and starter drafts skip it by name. A `whetstone/checks/` script that reads `$WH_RULE` runs a different check for each rule that names it, so rules sharing one are not repeats.

Rules already in the rulebook that are worth retiring are named once wherever you look: a closing `Worth retiring:` line in `wh check`, a Health item in `wh dash` and the bare `wh` map, and the reason with the exact command in `wh explain <rule>` (`data.retire_candidates` in the JSON). Each carries one mechanical reason, never a score: **duplicate** (it repeats another rule's check, so every break is reported twice), **scope rot** (it reads no file, so it cannot flag) or **fought, not followed** (a lint rule whose inline suppressions outnumber the files that hold it without one, or an AST or script rule narrowed at least twice since it was written, whose added exclusions cover more files than it still reads). A candidate never changes a verdict or enters `findings.json`, nothing is said when there are none, and only a person retires a rule (`wh change --retire <id> --rationale <why>`).

To see which rules do the work, `wh explain <rule>` says when an AST or `whetstone/checks/` script rule last flagged in the last 50 commits (`Last flagged: <sha> (<date>) <subject>`, `data.last_flagged`), and the rule's grid in `wh dash` shows the same, above Test Cases; a script rule whose replay takes more than 3 seconds gets the `wh check --rule <id> --history 50` command instead, and other enforcers get nothing. It is information only: it never makes a rule worth retiring or changes a verdict.

You can also seed rules from built-in templates (`wh change --template list`), prose (`--from-file CONTRIBUTING.md`), diffs (`--from-diff HEAD`), findings (`--from-finding <fingerprint>`), or shareable rule packs (`--import-pack rust|typescript|python|<path-or-url>` and `--export-pack`; [schema](references/rule-pack-v2.schema.json)). An exported pack leaves out the rules that need a script or fixture file, and names them, unless you pass `--with-scripts`. See [CLI patterns](skills/whetstone/references/cli-patterns.md) for the full recipe reference.

### Onboarding from the guidance you already have

A repository that already wrote its judgment down in AGENTS.md, skills, editor rules or runbooks onboards from that prose. `wh init` lists the tracked guidance (`data.onboarding.guidance`: each file, its bytes and how many candidate rules it holds, agent files first, with the exact compile command), reading only tracked files, skipping vendored trees and counting a symlinked CLAUDE.md once. `wh change --from-file` takes several files and quoted globs (`--from-file AGENTS.md --from-file 'docs/**/*.md'`): every candidate carries its `file`, `line` and `end_line`, `data.files` sums each file (`bytes`, `candidates`, `drafted`, `not_validatable`, `needs_enforcer`, `already_covered`), a file over 256 KiB is named and skipped rather than read in part, and past 64 candidates `data.continue` gives the command that goes on from the next (`--start-at <N>`). A command the prose names is never run: it comes back as `suggested_enforcer` for a person to draft on purpose.

A rule drafted from prose records the sentence in its `source.prose` (path, lines and text), and `--source-prose <file>:<line>` records the same on a rule drafted by hand; `wh explain <rule>` and the rule's view in `wh dash` show it. When the rule is accepted, mechanical and proven by its examples, `wh change --accept` names the prose it makes redundant in `data.superseded` (marked `stale` when the lines no longer say it) and the prose rules it leaves out in `data.unproven_prose`. wh never edits the prose: the host deletes it in a change a person reviews. The `prose-budget` template then holds what remains, per file, at a count that only falls. The [Skill](skills/whetstone/references/onboarding-existing-guidance.md) carries the whole path and ends by recommending an optional blinded ablation of the remaining guidance ([recipe](skills/whetstone/references/guidance-ablation.md), [result schema](references/guidance-ablation-v1.schema.json)), which a host runs and wh never reads.

---

## Dashboard and exports

`wh dash` opens a keyboard-driven terminal dashboard (`ratatui`) that works identically locally or over SSH/tmux. Browse the hierarchy, inspect proof and over-time trajectory (`wh explain <rule>`), decide the rules past their review date, run fixtures, review pending diffs, and accept or withdraw drafts — press `?` for shortcuts or pass `--read-only` to disable edits.

Non-interactive projections read the exact same view model:

- `wh dash --format markdown` (`--detail` for examples/rubrics) — deterministic Markdown for PR comments, CI summaries, or agents.
- `wh dash --trail` — Git-backed decision log as TSV.
- `wh dash --json` — structured rulebook state, revision, and changelog.
- `wh dash --export <dir>` — standalone, zero-JS static HTML page for browsers or GitHub Pages (`WHETSTONE_PAGES=on`).

---

## Gates, scans, and CI

```bash
wh check                                           # working tree (includes uncommitted drafts)
wh check --staged                                  # pre-commit: AST & script rules on staged files
wh check --base origin/main                        # pre-push: changes since base + tolerate counts
wh check --ci --base "$BASE" --format annotations  # CI gate: committed rulebook only + GitHub annotations
wh check --scan > findings.json                    # emit findings for rules below must
```

- **Fail-closed:** Unknown or unavailable evidence (broken query, missing tool, timeout, uncommitted rulebook edits under `--ci`) never passes, and under `--ci` neither does a must rule with no proof and no live allowance. Failures include repair instructions and the exact recheck command.
- **What a blocking rule catches:** a failing `wh check --ci` lists the rules that flagged in `data.failed_must`, and `--format annotations` ends with one `whetstone/policy failed: <rule id>` line for each. The scaffolded workflow copies those lines to the job summary, so a host can count them over its run history.
- **Scans (`findings.json`):** Emits stable `fingerprint`, `subjectDigest`, `agentsMay` (`discuss`, `confirm_first`, `draft_pr`, `merge`; `class` repeats it for older readers), `priority`, `editBudget` when one is named, rationale, principle/category/owners metadata, and optional `fix` diffs ([schema](references/findings-v1.schema.json)). `--sweep`, the earlier name, still works.
- **When a rule flags:** each rule below must says what happens to its flags in one `when_flagged` block: `agents_may`, `edit_budget`, `priority`, `batch` and `unsure`. A rule that leaves out `agents_may`, `edit_budget` or `priority` inherits the rulebook's `defaults.when_flagged`, and failing that the built-in value (`discuss`, `flagged_lines_only`, `2`). A rubric never inherits `merge` (a `merge` default gives it `draft_pr`) or an edit budget. Only a person widens any of them, the defaults included:

  ```bash
  wh change --kind defaults --agents-may confirm_first --priority 3   # what every rule inherits
  wh change --kind defaults --priority default                         # back to the built-in value
  wh change --kind rule --record-id rule.no-print --agents-may default # the rule inherits again
  wh change --accept
  ```

  In `wh dash`, the rule's **When flagged** row tags an inherited value `· default`, and `T` on Home opens the Defaults page.
- **Decision brief on pull requests:** When a rubric covers a pull request or a trade-off between principles is in play, the scaffolded `whetstone/policy` job writes `wh explain --base … --format markdown` to the job summary. It needs no extra permission and never changes the verdict; otherwise it writes nothing.
- **Reusable GitHub Action ([`action.yml`](action.yml)):** Consumes `findings.json` according to what each rule says agents may do — opening draft PRs, approval issues, or discussion issues idempotently. Enable the scaffolded `whetstone/work` job by setting repository variable `WHETSTONE_WORK=on`.

---

## Agent Skill (recommended)

**Implementing the Skill is completely optional.** The short `AGENTS.md` contract block installed by `wh init --action setup` plus Whetstone's Git and CI gates already enforce your rulebook for any coding agent that runs shell commands.

However, if you work with coding agents regularly (Claude Code, Codex, Cursor, Antigravity, Gemini CLI, etc.), we **recommend** installing the portable Whetstone Skill ([`skills/whetstone/SKILL.md`](skills/whetstone/SKILL.md)). It teaches your agent how to collaborate with `wh` directly:

- **Decision briefs:** Reads `wh explain --for <paths>` (or `--base <branch>`) before touching code, so the agent follows the rules, the principles' reasons and the trade-offs on the first pass, and grades its change against the rubrics before pushing.
- **PR review as the owner:** Runs the hard checks, then grades the brief's rubric criteria with file:line citations and names the trade-offs a change went with or against.
- **Verbatim rulebook views:** Displays `wh dash --format markdown` without hallucinating or paraphrasing your hierarchy.
- **Guided authoring & soft rubrics:** Drafts proven mechanical rules (`--preview`) and judges soft rubric criteria with explicit reasoning before verdict.
- **Feedback loops & audits:** Turns a reviewer's correction into an existing rule's examples or a rubric criterion's anchors (`--from-diff`), false positives or escaped bugs into append-only regression examples and audits rule effectiveness from the decisions owed and Git history (`wh explain decisions`, `--history N`).
- **Hardening rubrics:** Reads a criterion's anchors for a pattern a tool can check, drafts the hard rule, and graduates the criterion into it.
- **Human governance:** Agents only draft edits via `wh change`; accepting changes into Git remains a human decision.

### Installing the Skill

```bash
npx skills add angusbezzina/whetstone
```

Or copy [`skills/whetstone/`](skills/whetstone/SKILL.md) into your host's skills directory (for example `.agents/skills/whetstone` or `~/.claude/skills/whetstone`). See [`SKILL.md`](skills/whetstone/SKILL.md), [`cli-patterns.md`](skills/whetstone/references/cli-patterns.md), and [`effectiveness-and-calibration.md`](skills/whetstone/references/effectiveness-and-calibration.md) for the full workflows.
