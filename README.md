<div align="center">
  <img src="assets/logo.svg" alt="Whetstone" width="84" height="84" />
  <h1>Whetstone</h1>
  <p><strong>A repository's rulebook for humans and coding agents.</strong></p>
</div>

Whetstone sits between `AGENTS.md` (prose an agent may read, and nothing enforces) and a linter (enforced, with no rationale and nothing an agent can act on). One committed file — `whetstone/rulebook.json` — holds your repository's purpose, principles, and rules, backed by mechanical Git and CI gates, host-judged soft rubrics, a portable agent Skill, and a terminal dashboard. Every command answers in one typed JSON envelope, and sweeps emit `findings.json` for any host to work.

- **One committed file.** `whetstone/rulebook.json` ([schema](references/rulebook.schema.json)) stores the purpose, campaigns, categories/owners, principles, and rules. A revision is a Git commit, the decision log is Git history, and a rule change is a pull request.
- **Enforced with rationale.** Every rule declares its strength (`must`, `tolerate`, or `should`), its validation (mechanical enforcer or soft rubric), and the principle it serves.
- **Gates where every tool passes.** Pre-commit, pre-push, and the required `whetstone/policy` CI check run the same rules regardless of which human or agent wrote the code.
- **Zero-store, host-agnostic.** Whetstone keeps no database and calls no model. Hosts — an agent session, the reusable GitHub Action, or a maintenance controller — read the rulebook, the command envelope, and `findings.json`.

---

## Quick start (< 5 minutes)

### 1. Install

Requires only `git`:

```bash
curl -fsSL https://raw.githubusercontent.com/angusbezzina/whetstone/main/install.sh | sh
wh --help   # lists init, dash, change, check, and explain
```

Or build from source:

```bash
cargo build --release
mkdir -p ~/.local/bin
cp target/release/whetstone ~/.local/bin/whetstone
ln -sf ~/.local/bin/whetstone ~/.local/bin/wh
```

> Releases before v0.13.0 are an earlier product. If `wh --help` lists commands like `extract`, `pack`, or `mcp`, an older binary is ahead on your `PATH` (`which -a wh`).

### 2. Commit your first rulebook

```bash
wh init                     # guided terminal onboarding (or --no-open / --json)
wh init --action agree --purpose "What this project exists to do." \
  --principle starting --starter all
wh change --accept --rationale "Adopt the first rulebook."
wh init --action setup      # wire pre-commit/pre-push hooks, CI workflow, and AGENTS.md contract
```

- **Principles:** `--principle starting` selects the starter set from the built-in packs (`pstack` and `mattpocock`). Pick individual principles with `--principle <pack>/<id>`, write your own with `--custom-principle`, or add repo packs under `whetstone/principles/<name>.json` ([schema](references/principle-pack-v1.schema.json)).
- **Drafts & wiring:** `--action agree` writes drafts to the working tree; `wh change --accept` commits `whetstone/rulebook.json` and only it. `--action setup` (`--action wire --hooks --ci`) installs chaining Git hooks, scaffolds `.github/workflows/whetstone.yml` and `whetstone/checks/`, and writes a `<= 25`-line contract between `whetstone:agent-contract` markers in `AGENTS.md`. Every init action accepts `--dry-run`.

### 3. Add the portable Skill (optional, recommended for coding agents)

For passive compliance, the `AGENTS.md` contract block is enough — an agent needs only a shell. For conversational onboarding, rule and rubric authoring, verbatim rulebook display, feedback loops, and rule audits across Claude Code, Codex, Cursor, Antigravity, or Gemini CLI, copy [`skills/whetstone/`](skills/whetstone/SKILL.md) into your host's skills directory (for example `~/.agents/skills/whetstone/` or `.claude/skills/whetstone/`).

---

## How it works: three layers over one file

### 1. `wh` CLI — five commands, one envelope

| Command | Purpose |
| --- | --- |
| `wh init` | Inspect the repo, draft purpose, principles, and starter rules, and wire Git hooks and CI. |
| `wh dash` | Open the interactive terminal dashboard, print Markdown/TSV/JSON, or export static HTML. |
| `wh change` | Draft edits, retire rules, preview/probe changes, import/export packs, and accept or withdraw drafts. |
| `wh check` | Run rules at pre-commit, pre-push, CI, sweep, `--fixtures`, or `--history N`. |
| `wh explain` | Explain any rule, finding fingerprint, principle, campaign, `purpose`, or `--for <paths>` brief. |

Bare `wh` is read-only: inside a repository with a rulebook it prints the map (purpose, campaigns, principles by category, rules and proof, health fixes, and pending drafts). Every command accepts `--json` and returns `whetstone.command-response.v1` ([schema](references/command-response-v1.schema.json)) without prompting — and emits that envelope automatically whenever stdout is piped. Exit codes map to envelope states: `0` success, `1` violated, `2` bad argument, `3` unknown, `4` unavailable, `5` needs decision (preview), `6` needs input, `7` stale, `8` conflict.

### 2. Portable Skill — conversational authoring & judging

[`skills/whetstone/SKILL.md`](skills/whetstone/SKILL.md) teaches agent hosts how to operate `wh`: request pre-edit briefs (`wh explain --for <paths>`), display the hierarchy verbatim (`wh dash --format markdown`), draft and prove rules, judge soft rubrics with reasoning before verdict, fold false positives and escaped bugs back as append-only regressions, and run rule-effectiveness audits. Agents draft via `wh change` and leave acceptance (`wh change --accept` or `wh dash`) to a person.

### 3. `wh dash` (TUI) & `--export` (HTML) — deterministic human viewers

`wh dash` opens a calm `ratatui` terminal dashboard that works identically locally or over SSH/tmux. It reads the same `PageView` projection bare `wh` prints and writes only through `wh change` (interactive TUI form expansion is frozen in favor of the CLI and Skill).

- **Navigate:** `1`–`9`, `Enter`/`→`, `←`/`Backspace`, and `[`/`]` move across Home, Categories, Principles, and Rules (hard checks with stage indicators and examples, or soft rubrics with criteria; `d` toggles metadata).
- **Act:** `p` pending diffs (`a` accept / `w` withdraw), `!` issues to fix, `f` live `wh check --fixtures`, `s` strength, `v` link principle, `r` retire, `e` inline edit (`Ctrl+O` for `$EDITOR`), `n` new draft, `m` campaigns, `c` changelog, `/` filter, `?` help. Pass `--read-only` to disable edit actions.
- **Non-interactive projections:**
  - `wh dash --format markdown` (add `--detail` for examples and rubric anchors) — deterministic, lossless Markdown for agents, PR comments, and CI summaries.
  - `wh dash --trail` — decision log as TSV (`ts`, `phase`, `decision`, `why`, `evidence`, `result`).
  - `wh dash --json` — rulebook state, revision, and changelog (narrow with `--search <text>`, `--as-of <UTC>`, `--page-size <1-200>`).
  - `wh dash --export <dir>` — standalone, zero-JS static HTML page for browsers or GitHub Pages (`WHETSTONE_PAGES=on`).

---

## Rule shapes & proving

### Strengths

| Strength | Behavior |
| --- | --- |
| `must` | Blocks pre-commit, pre-push, and CI gates (`FAIL`). |
| `tolerate` | Holds a whole-tree count of existing breaks. Blocks at pre-push and CI only if the count rises; `wh change --accept` refuses a raised count, and reaching `0` promotes the rule to `must`. Sweeps file one finding with `count`, `tolerated`, and `sites`. |
| `should` | Reports as `WARN`, never blocks gates, and emits findings during `wh check --sweep`. |

### Validation: hard enforcers vs. soft rubrics

| Kind | Enforcer | How it runs |
| --- | --- | --- |
| **Hard** | `formatter` / `lint` (`--code`) / `test` | Runs your native formatter, linter code, or test command. |
| **Hard** | `ast` (`--language`) | Tree-sitter query (`@match`) for type-independent syntax native tools miss ([signal strategies](references/signal-strategies.md)). |
| **Hard** | `validator` | Script under `whetstone/checks/` (no shell; receives `WH_MODE`, `WH_RULE`, `WH_PATHS`, `WH_BASE`; exits `0` pass, `69` unknown, other fail; emits `path:line message` or `path: message`). Full contract in `whetstone/checks/README.md`. |
| **Soft** | `rubric` | `should`-only; 3–7 yes/no/unsure criteria with pass/flag examples. Surfaced in `data.judgement` for a host to judge; proof is `judged_by_host` and it never passes or blocks in Whetstone. |

### Hierarchy, scope & sweep fields

Rules sit under `purpose` (`mission` in pre-v0.20.0 rulebooks still reads as `purpose`), `campaigns` (`--measure`), `categories` (`--owner`), and `principles` (`--serves`, `--yields-to`). Whetstone tracks the principle-to-rule chain across `wh check`, `wh dash`, and `wh explain`; a principle served by rules cannot be retired while served, and `wh change --require-served true` refuses `wh change --accept` on any gap.

| Rule field | Values | Default when absent |
| --- | --- | --- |
| `paths` | Globs or prefixes in scope | Whole repository |
| `exclude` | Globs or prefixes excluded in every mode (`--exclude none` for `[]`) | `["**/generated/**"]` |
| `mode` | `tree` or `change` (`change` runs only against a base; sweeps count without filing) | `tree` |
| `batch` | `by-file` or `by-crate` (one sweep finding with `sites`) | One finding per flag |
| `sweep` | `discuss`, `confirm_first`, `draft_pr`, or `merge` (only a person widens; `merge` requires a proven mechanical rule, else downgrades to `draft_pr`) | `discuss` |
| `sweep_priority` | `0` (most urgent) to `4` | `2` |
| `sweep_unsure` | `paths`/`exclude`/`matching` + `reason` where flags are doubtful | Every flag is sure |

### Drafting, probing & starting points

Every added or re-aimed rule is **probed** against the repository before writing (`data.probes`); broken queries, unknown lint codes, missing scripts, or empty scopes are refused unless `--allow-unvalidated` is passed. Add `--preview` to inspect any change without writing, or pass `--definition <json>` for a single compact object.

```bash
# Hard rule (AST) serving a principle
wh change --kind rule --record-id rule.no-dbg --serves principle.clean-code \
  --content "Source has no dbg! macro." --rationale "Debug output is unfinished work." \
  --strength must --path 'src/**' \
  --ast '((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))' --language rust \
  --flag-example 'fn f() { dbg!(1); }' --flag-path src/lib.rs \
  --pass-example 'fn f() {}' --pass-path src/lib.rs

# Soft rubric (should only, 3–7 criteria)
wh change --kind rule --record-id rule.names --strength should \
  --content "Names say what things do." --rationale "Readers." --rubric-scope "the diff" \
  --criterion "Is each function name a verb phrase?" --criterion-pass 1='fn load()' --criterion-flag 1='fn data()' \
  --criterion "Is each name free of abbreviations?" --criterion-pass 2=count --criterion-flag 2=cnt \
  --criterion "Does each name match its use?" --criterion-pass 3=total --criterion-flag 3=x

# Tolerance, hierarchy, edits, and lifecycle
wh change --kind rule --record-id rule.no-dbg --tolerate 12
wh change --kind campaign --record-id campaign.no-debug --content "Zero dbg! calls." --rationale "Noise." --measure rule.no-dbg=0
wh change --kind category --record-id security --owner @security-team
wh change --kind principle --record-id principle.safe --category security --campaign campaign.no-debug \
  --yields-to principle.ship --yields-reason "A release outranks polish."
wh change --retire rule.no-dbg --rationale "Covered by clippy::dbg_macro."
wh change --accept --rationale "Why these edits."   # or: wh change --withdraw
```

You can also seed rules from templates (`import-boundary`, `forbidden-api`, `naming`, `script`), prose, diffs, recurring findings, or rule packs ([schema](references/rule-pack-v2.schema.json)):

```bash
wh change --template list
wh change --template import-boundary --param language=rust --param from='src/handlers/**' --param forbidden=storage --preview
wh change --from-file CONTRIBUTING.md           # deterministic; never guesses with a model
wh change --from-diff HEAD                      # before->flag, after->pass (commit, a..b, or patch)
wh change --from-finding <fingerprint>          # promote a recurring finding
wh change --export-pack rules.pack.json         # --only, --keep-paths/--include-paths, --with-file, or --principles
wh change --import-pack rules.pack.json --preview   # reads only; runs/writes nothing
wh change --import-pack rust                    # built-in: rust, typescript, python (or file/https URL)
wh change --import-pack rules.pack.json --allow-commands  # person-only consent for external commands/files
```

### Proving rules (`--fixtures`) & append-only regressions

`wh check --fixtures` (with optional `--rule <id>`) runs each rule's examples against its own enforcer — in-memory for AST rules (paths outside `paths` must pass, proving scope too), or in scratch copies under `.git/whetstone/` for command fixtures (`--flag-fixture` / `--pass-fixture`, conventionally `whetstone/fixtures/<rule>/<name>/`). `wh check --ci --base` automatically runs fixtures for every rule touched by the change.

| Proof | Meaning |
| --- | --- |
| `proven` | At least one flag and one pass example ran, and every example matched expectation. |
| `failing` | An example's actual verdict differed from expected. |
| `no_evidence` | No runnable example, or only one kind (`flag` or `pass`). |
| `unknown` | Enforcer could not reach a verdict (parse error, missing tool, exit `69`, timeout). |
| `not_run` | Command fixtures exist but have not run for this rule digest. |
| `judged_by_host` | Soft rubric rule — evaluated by a host, never proven mechanically. |

When a rule cries wolf, misses a bug, or triggers a rubric disagreement, **append** the real case instead of replacing prior examples:

```bash
# Hard rule false positive -> lock in valid code, then tighten query or --exclude
wh change --kind rule --record-id rule.no-dbg \
  --add-pass-example 'fn doc() {}' --pass-path src/lib.rs --pass-reason "Valid usage" --preview

# Hard rule escaped bug -> append before/after hunks from a commit, range, or patch
wh change --from-diff HEAD --append-examples --kind rule --record-id rule.no-dbg --preview

# Soft rubric disagreement -> append a boundary anchor to criterion N
wh change --kind rule --record-id rule.names \
  --add-criterion-pass '1=fn parse_url() — verb phrase' \
  --add-criterion-flag '2=fn cfg_mgr() — cryptic abbreviation' --preview
```

### Over-time diagnostics (`wh explain` & `--history N`)

```bash
wh explain rule.no-dbg                    # enforcer, proof, chain, commits, and trajectory (scope rot, suppressions, narrowing churn)
wh explain --for src/main.rs src/lib.rs   # pre-edit brief: every rule & rubric covering these files
wh check --rule rule.no-dbg --history 50  # replay AST or whetstone/checks/ rules over last N commits (1–200)
wh change --kind rule --record-id rule.no-dbg --path 'src/**' --preview --history 50
```

`--history N` replays content-pure AST and script rules across Git history without touching the working tree, measuring scope activity, historical flag rate, and fix-churn before promoting a rule to `must`.

---

## Gates, sweeps & GitHub Action

```bash
wh check                                        # working tree (drafts included)
wh check --staged                               # pre-commit: AST & script rules on staged files (checked whole)
wh check --base origin/main                     # pre-push: changes since base (+ whole-tree tolerate counts)
wh check --ci --base "$BASE" --format annotations  # required CI check (committed rulebook only, GitHub annotations)
wh check --rule rule.no-dbg                     # single rule
wh check --dry-run                              # show rules and exact commands without running
wh check --sweep > findings.json                # rules below must -> findings array
```

- **Fail-closed:** Unknown or unavailable evidence (bad query, missing tool, timeout, uncommitted edits under `--ci`) is never a pass. Every failure prints its repair route and recheck command.
- **Sweeps (`findings.json`):** One finding per flag (or per batch with `sites`, or one per `tolerate` rule with `count`/`tolerated`), carrying stable `fingerprint`, `subjectDigest`, `class`, `priority`, `title`, `responsibility`, and when present `principle`, `campaign`, `category`, `owner`, `unsure`, and `fix` (a diff ready for `git apply`). The CI workflow uploads `scan-findings` on pushes to `main` ([schema](references/findings-v1.schema.json)).
- **Reusable GitHub Action (`action.yml`):** Works `findings.json` by class — opens a draft PR for `draft_pr`/`merge` (applying `fix` when present), an approval issue for `confirm_first`, and a discussion issue for `discuss`, parking `unsure` findings. Idempotent markers update items only when the flagged code changes. Enable the scaffolded `whetstone/work` CI job by setting repository variable `WHETSTONE_WORK=on`.

---

## Contributing & docs map

Read [AGENTS.md](AGENTS.md) before changing Whetstone. The three gates documented there (`cargo clippy`, `cargo nextest` + doc tests, and `scripts/self-check.sh`) run in `.githooks/pre-push` and CI and must pass before every push.

| Topic | Location |
| --- | --- |
| Contributor workflow, gates & invariants | [AGENTS.md](AGENTS.md) |
| Fixed product decisions & what was removed | [planning/direction.md](planning/direction.md) |
| Whetstone vs. host ownership & contracts | [planning/skill-cli-boundary.md](planning/skill-cli-boundary.md) |
| Portable agent Skill & CLI recipes | [skills/whetstone/SKILL.md](skills/whetstone/SKILL.md) |
| Dashboard product & design spec | [PRODUCT.md](PRODUCT.md), [DESIGN.md](DESIGN.md) |
| Schemas (`rulebook`, `command-response`, `findings`, packs, rubrics) & signal strategies | [references/](references) |
| Release history | [CHANGELOG.md](CHANGELOG.md) |
