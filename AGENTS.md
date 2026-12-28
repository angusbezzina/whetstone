# Agent instructions for Whetstone

This file is for an agent or a person working on Whetstone itself. What
Whetstone is, and how to use it, is stated once, at the top of
[README.md](README.md). Where it is going is fixed in
[planning/direction.md](planning/direction.md). Read both before planning
any work.

## Document map

| Question | Answered in |
| --- | --- |
| What is Whetstone, and how do I install and use it? | [README.md](README.md) |
| How do I work on this repository (gates, tracker, release)? | this file |
| What does Claude Code read first? | [CLAUDE.md](CLAUDE.md), a pointer to this file |
| Which decisions are fixed, and what was removed for good? | [planning/direction.md](planning/direction.md) |
| What does Whetstone own, what do hosts own, and what are the contracts between them? | [planning/skill-cli-boundary.md](planning/skill-cli-boundary.md) |
| Who uses the dashboard, what is on it, and what must it never do? | [PRODUCT.md](PRODUCT.md) |
| What does the dashboard look like? | [DESIGN.md](DESIGN.md) |
| What changed, and what is not released yet? | [CHANGELOG.md](CHANGELOG.md) |
| What exact shape do the file, the envelope, the findings, a rule pack and a principle pack have? | [references/](references) (`*.schema.json`) |
| Which enforcer fits a concern, and how does a check that needs an outside tool report? | [references/signal-strategies.md](references/signal-strategies.md) |
| What is a script enforcer's contract? | `whetstone/checks/README.md` in a wired repository, written from `src/scripts.rs` |
| What is open now? | `bd ready` |

## Where the product lives in the code

The README describes the behaviour. This section says where each part is
and what must not move.

- **The file.** `src/rulebook.rs` reads and writes `whetstone/rulebook.json`
  ([schema](references/rulebook.schema.json)). The reader is strict and the
  writer keeps entries sorted by id. A revision is the commit that last
  touched the file. A rule's digest is the sha256 of its canonical JSON.
- **Rules.** `src/domain/rule.rs` defines the three strengths (must,
  should, tolerate) and the six enforcers (five mechanical, and the rubric
  a host judges). `src/domain/mod.rs` defines the purpose, campaigns,
  categories and principles. `Rulebook::coverage()` in `src/rulebook.rs` is the one
  computation of the chain from principle to rule; `wh check`, `wh dash`,
  `wh explain` and `wh change` all read it. Every rule `wh change` writes is probed first (`src/probe.rs`),
  including those from onboarding, prose compilation and pack imports.
- **Gates.** `src/wire.rs` installs the pre-commit hook (`wh check --staged`,
  AST and script rules) and the pre-push hook (`wh check` for the pushed
  commits). It also scaffolds `assets/ci/whetstone.yml`, which runs the
  required status `whetstone/policy` as
  `wh check --ci --base … --format annotations`.
- **Findings.** `src/service/check/findings.rs` writes `findings.json`
  ([schema](references/findings-v1.schema.json)): `fingerprint`,
  `subjectDigest`, `class`, `priority`, `title`, `responsibility`, and when
  present `principle`, `unsure`, `campaign`, `category`, `owner`, `owners`, `count`
  and `tolerated` (a tolerate rule's one finding), `sites` (a batched or
  tolerate rule's finding) and `fix`. The shape is a contract: add fields, never change one.
- **The envelope.** `src/service/mod.rs` builds
  `whetstone.command-response.v1`
  ([schema](references/command-response-v1.schema.json)) for every command.
- **The decision brief.** `src/projection/brief.rs` is what `wh explain
  --for <paths>` and `--base <ref>` return: one `BriefView` (the covering
  rules, the principles they serve, the trade-offs and campaigns in play,
  and a bounded fallback for unread paths) behind the envelope's JSON, the
  terminal text and `--format markdown`.
- **Proof and dates.** `Rule::lacks_proof` in `src/domain/rule.rs` is the
  one definition of an unproven must rule (`Rule::can_run` says which
  examples count); `src/service/change.rs` refuses to write or accept a new
  one and `src/service/check/proofs.rs` names it and fails CI. `src/date.rs`
  is the calendar date behind every dated field, and `WH_TODAY` stands in
  for today in tests.
- **Decisions and outcomes.** `src/projection/decisions.rs` is the one list
  of rules owed a decision (`wh check`, `wh explain decisions`, the map and
  `wh dash` read it) with the command for each outcome;
  `src/projection/trajectory.rs` holds caught, fought and escapes. In
  `src/service/check/`, `decisions.rs`, `exclusions.rs` and `slack.rs` add
  the `Decision owed:`, `Expired:` and `Ratchet:` lines, which never change
  a verdict. `src/service/ratchet.rs` lowers the counts.
- **Rubrics.** `src/service/rubric.rs` graduates a criterion and records a
  calibration; `src/projection/rubric.rs` is what `wh explain <rubric>` says
  of each criterion.
- **The agent contract.** `src/contract.rs` is the block `wh init --action
  wire` writes between the `whetstone:agent-contract` markers in a
  repository's `AGENTS.md`. Keep it under 25 lines and true to the commands.
- **Packs.** The principle packs pstack and mattpocock are
  `assets/pstack/principles.json` and `assets/mattpocock/principles.json`,
  loaded by `src/catalogue.rs`. Rule packs, including the built-in rust,
  typescript and python packs, live in `src/service/packs.rs`
  ([schema](references/rule-pack-v2.schema.json)): `src/service/pack_export.rs`
  writes one, `src/service/pack_import.rs` reviews and applies one,
  `src/service/pack_files.rs` holds what a pack may carry and where it may
  write, and `src/projection/pack.rs` is the plan the page and the CLI share; a
  rule that needs a script or fixture file is left out without
  `--with-scripts`. Reading a pack runs nothing; its commands and files need a
  person's consent.
- **Hosts.** `action.yml` is the reusable Action. Its hidden runner is
  `wh act` (`src/act.rs`). The Action is a host like any other: it uses only
  the three contracts in
  [planning/skill-cli-boundary.md](planning/skill-cli-boundary.md).

The public surface is exactly `wh init`, `wh dash`, `wh change`, `wh check`
and `wh explain`. New behaviour goes into these five, never into a new
top-level command. `wh act` is not for people.

## How this repository checks itself

Whetstone is wired by hand, not by `wh init --action wire`. There are three
reasons:

- **The gates are wider than the wired hook.** They run clippy, the tests
  and the build. `.githooks/pre-push` runs all three gates below.
  `scripts/self-check.sh` is the third gate: it runs `wh check --ci` against
  Whetstone's own `whetstone/rulebook.json`, then `wh check --fixtures`,
  and fails unless every must rule is proven by its examples.
- **This file is the agent contract here.** A wired contract block would
  repeat less than this file says.
- **There is no pre-commit hook.** Pre-push and CI are the gates.

The rulebook holds the owner's judgment, not only catalogue rules: the
purpose (the README's goal); one campaign, putting the owner's review
judgment in the rulebook; two of the owner's own principles, simple and
versatile, beside three pstack principles, with the trade-offs
`planning/direction.md` settles as `yields_to` (versatile yields to simple
and to subtract-before-you-add, and minimize-reader-load to
prove-it-works); seven must rules, listed below; and one should rubric,
`rule.contracts-hold`, which a host judges. It now holds one criterion, that
new output stays silent when nothing applies to its reader: three were
graduated into must rules on 2026-12-28 (the command surface, the contracts
only added to, and the host-neutral code). The must rules:

- rustfmt, and clippy's `dead_code`;
- an AST rule against `dbg!`, `todo!` and `unimplemented!`;
- an AST rule against a network client or database crate in `src/`;
- an AST rule holding the command enum in `src/cli/mod.rs` to the five
  commands and the hidden `act`;
- an AST rule against an agent, editor or CI vendor's environment variable
  name in `src/`, outside `src/act.rs`. The six names in `AGENT_MARKERS`
  (`src/service/mod.rs`), which tell an agent from a person, are the only
  ones it allows, and a seventh is a change to the rule;
- a script, `whetstone/checks/contracts-only-added-to.sh`, that fails when a
  property a `references/*.schema.json` had at the latest release tag is
  gone. It needs the tags: without one reachable from `HEAD` it reaches no
  verdict, which fails the self-check, so CI checks out the full history.

Each must rule carries a flag and a pass example: the AST rules' are source
text, the rustfmt and clippy rules' are small crates under
`whetstone/fixtures/`, and the script's are directories there whose
`baseline/` stands in for the release. Changing any of this is the owner's
decision. Record it here when it changes.

## Product invariants

The fixed decisions in [planning/direction.md](planning/direction.md) hold
in every change. Three more that the code keeps:

- The JSON envelope and the TUI describe the same file: both read the
  typed projections in `src/projection/` directly, and the TUI invents no
  state.
- A rule changes only by an edit to the file that a person commits.
- A check's evidence goes under `.git/whetstone/` and is never a record.
- CLI first: every capability is a `wh` request or an envelope field, and
  the TUI holds no policy logic of its own — it borrows `PageView` directly
  and writes only through `CommandService` (`wh change`). The TUI parity
  and snapshot tests in `tests/tui_dash.rs` fail when `wh dash` drifts from
  `PageView` or bypasses `wh change`.

## High confidence or silence

- Prefer five trusted rules to fifty noisy ones.
- Use native linters and formatters when they express the concern.
- Use AST rules only for type-independent structure that native tools miss
  ([signal strategies](references/signal-strategies.md)).
- Raw regex is not an enforcement strategy.
- Cite current primary documentation and state when a capability is unknown.
- Never claim a green check proves more than the rules it ran.

## Do not restore

What was removed for good is listed under "Removed from direction" in
[planning/direction.md](planning/direction.md), and the Python tooling went
with it. Do not restore old modules, commands, fixtures or compatibility
paths as shortcuts. The last revision of the earlier product is
`1b7fd8c341b8a5aaea742c564092fbcca26b51bb`; inspect it read-only. Preserve
`whetstone/rulebook.json`, `.beads/` and `.git/info/exclude`.

## Issue tracking

Whetstone's own work is tracked in Beads with `bd`. Beads holds tasks only;
it is not part of the product.

```bash
bd ready
bd show <id>
bd update <id> --status in_progress
bd close <id>
bd dolt pull
bd dolt push
```

If local Beads state is broken, start with `bd doctor` and the
non-destructive `bd bootstrap`. Never put task ids in code, comments, tests,
commit messages or pull request text.

## Design work

Interactive `wh dash` (and `wh init` guided setup) is a Rust TUI in
`src/tui/` (`ratatui`) following [DESIGN.md](DESIGN.md) and
[PRODUCT.md](PRODUCT.md). Static browser sharing is generated directly from
Rust in `src/service/export.rs` (`wh dash --export <dir>`): zero JavaScript,
zero Node, and zero third-party requests. A checkout may still hold untracked
`whetstone/.personal/` or `.impeccable/` directories left behind by earlier
work; `wh` never reads them, so leave them uncommitted.

## Research

Before technical research, get the current date. Prefer current-year and
prior-year primary sources, official docs, changelogs and migration guides.
Verify that an API or configuration exists in the dependency version in use,
and flag stale material.

## Rules and source changes

Whetstone's own rules are in its committed `whetstone/rulebook.json`,
changed with `wh change` and committed like any file. The check fails closed
for a malformed rulebook, an unusable AST query, unavailable required
tooling and a vacuous gate.

Preserve unrelated work. Do not hide failures by weakening tests, deleting a
required gate or bypassing hooks. Comments say what the code does now; delete
dead code rather than gating it.

## Required gates before every push

CI and the pre-push hook run these exact three gates:

```bash
cargo clippy --all-targets --all-features -- -D warnings
cargo nextest run --no-fail-fast && cargo test --doc
cargo build && scripts/self-check.sh target/debug/whetstone
```

The self-check is Whetstone checking itself: `wh check --ci` over the whole
tree against the must rules in Whetstone's own `whetstone/rulebook.json`
(the seven listed under "How this repository checks itself"), then each
rule's examples. It fails on any must finding or unknown evidence, when no
must rule ran, and when a must rule is not proven by its examples. It needs
`jq` and the release tags (`git fetch --tags`). The tests run under `cargo-nextest`
(`cargo install cargo-nextest --locked`); `cargo test --doc` covers doc
tests. No gate needs `bd`, Python or Node. The hook prints each step's
seconds and the total. The budget is 2 minutes for the hook on a warm cache
and 10 minutes for CI's quality job; when a run goes over, find the slow
step and cut it rather than loosening the budget or skipping a gate.

At the start of a session that may push, make sure the hook is active:

```bash
test "$(git config core.hooksPath)" = ".githooks" || git config core.hooksPath .githooks
test -x .githooks/pre-push || chmod +x .githooks/pre-push
```

Never use `--no-verify`.

## Session completion

Before ending a work session:

1. File Beads issues for remaining work and update current statuses.
2. Run the three gates for code changes and any task-specific checks.
3. Commit only intended changes.
4. Run `git pull --rebase`, `git push`, and `bd dolt push`.
5. Verify `git status` is clean and up to date with origin.
6. Report the change, the automated evidence, any manual evidence, the
   tracker state and what was published, separately.

Work is not complete until the push succeeds. A session that changed no
file and no issue has nothing to commit or push; it reports what it found.

## Release protocol

Before a release, pass all gates, update `CHANGELOG.md`, set the matching
version in `Cargo.toml`, commit `chore: release vX.Y.Z`, tag the same
version, push commit and tag, wait for `release.yml`, inspect the release,
and test the installer. Never force-push or delete a published tag, and
never tag a version that differs from `Cargo.toml`.
