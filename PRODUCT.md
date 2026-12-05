# Product

## Platform

terminal (TUI) + static html export

## Stack

A single Rust binary (`wh`). Interactive `wh dash` (and `wh init` guided
setup) runs a `ratatui` TUI directly over `src/projection/page.rs` and
writes only through `CommandService` (`wh change`). There is no Node
toolchain, no embedded JavaScript bundle, and no local HTTP server.
`wh dash --export <dir>` writes a standalone, zero-JS static HTML page
directly from Rust (`src/service/export.rs`) for people without `wh`
installed or for GitHub Pages.

## What Whetstone is

The top of [README.md](README.md) states the product, and
[planning/direction.md](planning/direction.md) holds the fixed decisions.
The dashboard has to carry four facts from them:

- The rulebook is one committed file, `whetstone/rulebook.json`. It holds
  the purpose, the campaigns under it, the principles (each may name a
  category, its owner and what it yields to) and the rules.
- Each rule has two orthogonal axes:
  - **Gate strength:** `must` blocks the gate; `tolerate` holds a count of
    breaks and blocks only a rise above it; `should` reports and never
    blocks.
  - **Validation:** **hard check** (one mechanical enforcer: `ast`, `lint`,
    `formatter`, `test`, `validator`, proven by its examples) or **soft
    rubric** (3 to 7 yes/no criteria with pass/flag examples that a host
    judges, never proven mechanically and never blocking).
- A revision is a commit, and the changelog is the file's Git history.
- Agents and hosts read the same file via `--json` and `findings.json`.
  `wh dash` is the person's terminal view of the exact same `PageView`.

What makes it different:
- Only a mechanical pass passes a must rule.
- Unknown, stale, skipped or unavailable evidence is never reported as
  success.
- Every rule carries its rationale, and every flag names the rule
  responsible and how to recheck it.
- A rule changes only by an edit a person commits.

## Users and job

Primary user: a software engineer or small engineering team lead who lives
in the terminal, tmux/SSH, and an editor. They are also the accountable
project owner. In seconds they want to see:
- how the purpose trickles down through campaigns and categories into
  principles, rules and hard/soft validations;
- which drafts are waiting to be accepted and what links they change;
- what needs fixing (unwired gates, unserved principles, failing proofs);
- what changed in the rulebook, when and by whom.

The terminal is the primary surface ([CLI first](planning/direction.md#cli-first)):
bare `wh` prints the styled rulebook map straight to stdout, and `wh dash`
opens the interactive TUI. Every action writes through `wh change` and
stays a draft until accepted. The dashboard is not a task tracker, a fleet
console or a CI replacement.

## Surfaces

1. **Bare `wh` (instant map):** Read-only styled tree printed to stdout
   (plain when piped or under `NO_COLOR`): purpose, campaigns with
   measured counts, principles by category/owner with serving rules,
   health and pending drafts.
2. **Interactive `wh dash` (Notebook TUI):**
   - **Single centered notebook page** (max `94` cols, clean down to
     `80×24`) with an animated isometric Whetstone logo on the cover and
     smooth `outExpo` page-turn transitions (`1`–`9` / `Enter` / `→` to
     turn forward, `←` / `Backspace` to turn back, `[` / `]` to flip
     sibling rules, `c` for Contents, `g` for Changelog).
   - **Page 1 — Cover & Table of Contents:** Animated Whetstone logo +
     wordmark, **Purpose / Mission** + rationale up top, **Campaigns**
     with live `count → target` measures, and a dotted-leader **Table of
     Contents** of **Categories** (`@owner`, counts, page numbers) plus
     **Changelog & Retired**.
   - **Category → Principle → Rule pages:** Turn into a Category to see
     its Principles (with mechanical proof tallies kept separate from
     rubrics); turn into a Principle to see it at the top with its
     serving Rules underneath; turn into a Rule to see its Gate &
     Validation stamps and either its **Hard check** (command/query +
     animated `commit · push · CI` gate-pass sweep + `MUST FLAG`/`MUST
     PASS` examples) or its **Soft rubric** (`scope` + numbered yes/no
     criteria with `PASS`/`FLAG`/`unsure`). Plumbing stays folded under
     **Margin notes (`d`)**.
   - **Overlays & fast actions:**
     - `p` Pending changes: field-level before/after diffs, principle link
       changes, exact Git commit message preview, and `a` Accept / `w` Withdraw.
     - `!` To fix: health diagnostics with exact `wh` fix commands and
       `Enter` to turn straight to the affected rule/principle.
     - `f` Fixtures: run `wh check --fixtures` live.
     - `s` Strength picker (`must` / `tolerate` / `should`; rubrics locked
       to `should`), `v` Link principle, `r` Retire, `e` Edit page in
       `$EDITOR` (auto-probed on save), `n` New record (including a
       3-criterion soft rubric starter template).
   - **Guided Setup (`wh init`):** When no purpose and rule are committed
     yet, a short 3-step terminal screen (Purpose, Starters / Principles,
     Wire hooks & CI) ending in one commit.
3. **Static export (`wh dash --export <dir>`):** Zero-JS, pure-Rust static
   HTML (`<dir>/index.html`) showing the full committed trickle-down
   cascade (Purpose, Campaigns, Categories/Owners, Principles, Rules with
   hard checks and soft rubric criteria, Retired, Changelog) for readers
   without `wh` installed or for GitHub Pages.

## Durable constraints

- Honest states: missing, unknown, stale, not-run and judged-by-host are
  explicit and never look like a mechanical pass.
- No blended health score, no gamification, no tracker or fleet-console
  behaviour.
- CLI and TUI share `src/projection/page.rs` directly; schema parity is
  checked at compile time and verified with `TestBackend` snapshot tests.
- Every TUI write goes through `CommandService::execute(ServiceRequest::Change(...))`
  and stays a draft until a person accepts it.
- Works cleanly over SSH/tmux, adapts to narrow terminals (`80×24`
  single-pane drilldown, `≥100` cols two-pane), adapts to both light and
  dark terminal themes (`Color::Reset`), and honors `NO_COLOR`.
- Static HTML export makes zero third-party requests, executes zero
  scripts, holds WCAG AA contrast in light and dark mode, and wraps
  cleanly down to 320px.

## Terminology

Purpose (formerly mission), campaign, category, owner, principle, rule,
gate strength (`must`, `tolerate`, `should`), validation (`hard check` vs
`soft rubric`), proof (`proven`, `failing`, `no_evidence`, `unknown`,
`not_run`, `judged_by_host`), rulebook, draft, accepted, retired, check,
finding, sweep.
