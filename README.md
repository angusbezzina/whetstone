<div align="center">
  <img src="assets/logo.svg" alt="Whetstone" width="84" height="84" />
  <h1>Whetstone</h1>
  <p><strong>A repository's rulebook for humans and coding agents.</strong></p>
</div>

Whetstone turns your repository's engineering standards into one committed file — `whetstone/rulebook.json` — enforced at Git hooks and CI with clear rationales that both people and coding agents can act on. It keeps no database, calls no model, and enforces the same rules no matter which human or AI tool wrote the code.

## Contents

- [Why Whetstone](#why-whetstone)
- [Quick start](#quick-start)
- [The five commands](#the-five-commands)
- [How rules work](#how-rules-work)
- [Dashboard and exports](#dashboard-and-exports)
- [Gates, sweeps, and CI](#gates-sweeps-and-ci)
- [Agent Skill (recommended)](#agent-skill-recommended)
- [Documentation and contributing](#documentation-and-contributing)

---

## Why Whetstone

Teams using coding agents run into a gap between prose guidelines and bare linters:

| Approach | Enforced automatically? | Explains *why* & links to principles? | Structured for agents & CI? |
| --- | --- | --- | --- |
| `AGENTS.md` / docs | No — agents can ignore or forget it | Yes | No |
| Raw linters & formatters | Yes | No — bare errors without context | Partially |
| **Whetstone** | **Yes** (pre-commit, pre-push, CI) | **Yes** (purpose → principles → rules) | **Yes** (typed JSON envelope & `findings.json`) |

- **One committed file.** `whetstone/rulebook.json` ([schema](references/rulebook.schema.json)) is the single source of truth. Revisions are Git commits, the decision log is Git history, and rule changes go through normal pull requests.
- **Same gates for every tool.** Pre-commit, pre-push, and the required `whetstone/policy` CI check run wherever code is committed or pushed — across humans, editors, and coding agents alike.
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

`--action agree` drafts `whetstone/rulebook.json` using built-in principle packs (`pstack`, `mattpocock`, or custom `--custom-principle` / `whetstone/principles/*.json`). `wh change --accept` commits only the rulebook. `--action setup` installs chaining Git hooks, scaffolds `.github/workflows/whetstone.yml` and `whetstone/checks/`, and adds a short `AGENTS.md` contract block. Every init action supports `--dry-run`.

---

## The five commands

| Command | Purpose |
| --- | --- |
| `wh init` | Inspect the repo, draft purpose/principles/starter rules, and wire hooks and CI. |
| `wh dash` | Open the interactive terminal dashboard, print Markdown/TSV/JSON, or export HTML. |
| `wh change` | Draft, edit, preview, probe, import/export, retire, accept, or withdraw rulebook changes. |
| `wh check` | Run gates (`--staged`, `--base`, `--ci`), `--sweep`, `--fixtures`, or `--history N`. |
| `wh explain` | Explain any rule, finding, principle, campaign, `purpose`, or `--for <paths>` pre-edit brief. |

Running bare `wh` inside a repository prints a read-only map of your rulebook. Every command accepts `--json` (and emits JSON automatically when piped), returning one typed `whetstone.command-response.v1` envelope ([schema](references/command-response-v1.schema.json)) with machine-readable exit codes and never prompting.

---

## How rules work

Every rule lives under a clear chain — **Purpose → Campaigns → Principles (in Categories) → Rules** — so every check traces back to a reason.

### Strengths

| Strength | Behavior |
| --- | --- |
| `must` | Blocks pre-commit, pre-push, and CI gates (`FAIL`). |
| `tolerate` | Tracks an existing debt count across the tree. Fails pre-push/CI only if breaks rise; automatically promotes to `must` at `0`. |
| `should` | Reports warnings without blocking gates and emits findings during `wh check --sweep`. |

### Enforcers

| Kind | Enforcer | How it runs |
| --- | --- | --- |
| **Hard** | `formatter` / `lint` (`--code`) / `test` | Delegates to your repository's native formatter, linter, or test command. |
| **Hard** | `ast` (`--language`) | Tree-sitter query (`@match`) for type-independent syntax native tools miss ([signal strategies](references/signal-strategies.md)). |
| **Hard** | `validator` | Executable script under `whetstone/checks/` emitting `path:line message` (contract in `whetstone/checks/README.md`). |
| **Soft** | `rubric` | `should`-only; 3–7 yes/no/unsure criteria with pass/flag examples surfaced for a host to judge (`judged_by_host`, never blocks in `wh`). |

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

You can also seed rules from built-in templates (`wh change --template list`), prose (`--from-file CONTRIBUTING.md`), diffs (`--from-diff HEAD`), findings (`--from-finding <fingerprint>`), or shareable rule packs (`--import-pack rust|typescript|python|<path-or-url>` and `--export-pack`; [schema](references/rule-pack-v2.schema.json)). See [CLI patterns](skills/whetstone/references/cli-patterns.md) for the full recipe reference.

---

## Dashboard and exports

`wh dash` opens a keyboard-driven terminal dashboard (`ratatui`) that works identically locally or over SSH/tmux. Browse the hierarchy, inspect proof and over-time trajectory (`wh explain <rule>`), run fixtures, review pending diffs, and accept or withdraw drafts — press `?` for shortcuts or pass `--read-only` to disable edits.

Non-interactive projections read the exact same view model:

- `wh dash --format markdown` (`--detail` for examples/rubrics) — deterministic Markdown for PR comments, CI summaries, or agents.
- `wh dash --trail` — Git-backed decision log as TSV.
- `wh dash --json` — structured rulebook state, revision, and changelog.
- `wh dash --export <dir>` — standalone, zero-JS static HTML page for browsers or GitHub Pages (`WHETSTONE_PAGES=on`).

---

## Gates, sweeps, and CI

```bash
wh check                                           # working tree (includes uncommitted drafts)
wh check --staged                                  # pre-commit: AST & script rules on staged files
wh check --base origin/main                        # pre-push: changes since base + tolerate counts
wh check --ci --base "$BASE" --format annotations  # CI gate: committed rulebook only + GitHub annotations
wh check --sweep > findings.json                   # emit findings for rules below must
```

- **Fail-closed:** Unknown or unavailable evidence (broken query, missing tool, timeout, uncommitted rulebook edits under `--ci`) never passes. Failures include repair instructions and the exact recheck command.
- **Sweeps (`findings.json`):** Emits stable `fingerprint`, `subjectDigest`, `class` (`discuss`, `confirm_first`, `draft_pr`, `merge`), `priority`, rationale, principle/category/owner metadata, and optional `fix` diffs ([schema](references/findings-v1.schema.json)).
- **Reusable GitHub Action ([`action.yml`](action.yml)):** Consumes `findings.json` according to each rule's sweep class — opening draft PRs, approval issues, or discussion issues idempotently. Enable the scaffolded `whetstone/work` job by setting repository variable `WHETSTONE_WORK=on`.

---

## Agent Skill (recommended)

**Implementing the Skill is completely optional.** The short `AGENTS.md` contract block installed by `wh init --action setup` plus Whetstone's Git and CI gates already enforce your rulebook for any coding agent that runs shell commands.

However, if you work with coding agents regularly (Claude Code, Codex, Cursor, Antigravity, Gemini CLI, etc.), we **recommend** installing the portable Whetstone Skill ([`skills/whetstone/SKILL.md`](skills/whetstone/SKILL.md)). It teaches your agent how to collaborate with `wh` directly:

- **Pre-edit briefs:** Checks `wh explain --for <paths>` before touching code so the agent follows rules on the first pass.
- **Verbatim rulebook views:** Displays `wh dash --format markdown` without hallucinating or paraphrasing your hierarchy.
- **Guided authoring & soft rubrics:** Drafts proven mechanical rules (`--preview`) and judges soft rubric criteria with explicit reasoning before verdict.
- **Feedback loops & audits:** Turns false positives or escaped bugs into append-only regression examples and audits rule effectiveness over Git history (`--history N`, suppressions, and scope rot).
- **Human governance:** Agents only draft edits via `wh change`; accepting changes into Git remains a human decision.

### Installing the Skill

Copy [`skills/whetstone/`](skills/whetstone/SKILL.md) into your host's skills directory (project-level such as `.agents/skills/whetstone`, or user-level such as `~/.claude/skills/whetstone`):

```bash
DEST=.agents/skills/whetstone   # or ~/.claude/skills/whetstone
BASE=https://raw.githubusercontent.com/angusbezzina/whetstone/main/skills/whetstone
mkdir -p "$DEST/references"
curl -fsSL "$BASE/SKILL.md" -o "$DEST/SKILL.md"
curl -fsSL "$BASE/references/cli-patterns.md" -o "$DEST/references/cli-patterns.md"
curl -fsSL "$BASE/references/effectiveness-and-calibration.md" -o "$DEST/references/effectiveness-and-calibration.md"
```

See [`skills/whetstone/SKILL.md`](skills/whetstone/SKILL.md), [`cli-patterns.md`](skills/whetstone/references/cli-patterns.md), and [`effectiveness-and-calibration.md`](skills/whetstone/references/effectiveness-and-calibration.md) for the full workflows.

---

## Documentation and contributing

Read [AGENTS.md](AGENTS.md) before contributing. All changes must pass the three pre-push and CI gates (`cargo clippy`, `cargo nextest` + doc tests, and `scripts/self-check.sh`).

| Topic | Location |
| --- | --- |
| Contributor workflow, gates, and invariants | [AGENTS.md](AGENTS.md) |
| Fixed product decisions and direction | [planning/direction.md](planning/direction.md) |
| Whetstone vs. host ownership and contracts | [planning/skill-cli-boundary.md](planning/skill-cli-boundary.md) |
| Dashboard product and design specs | [PRODUCT.md](PRODUCT.md), [DESIGN.md](DESIGN.md) |
| Schemas (`rulebook`, `envelope`, `findings`, packs) and signal strategies | [references/](references) |
| Portable Agent Skill and CLI recipes | [skills/whetstone/SKILL.md](skills/whetstone/SKILL.md) |
| Release history | [CHANGELOG.md](CHANGELOG.md) |

Licensed under the MIT license (see [Cargo.toml](Cargo.toml)).
