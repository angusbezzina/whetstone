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
    rubric** (3 to 7 yes/no criteria, fewer once some have graduated into
    hard checks, with pass/flag examples that a host judges, never proven
    mechanically and never blocking).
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

The interface is split into three clean layers:
1. **`wh` CLI:** the engine, gates, `PageView`, `--json` envelope, deterministic
   `wh dash --format markdown` projection, and `--export` static HTML.
2. **Portable Whetstone Skill (`skills/whetstone/SKILL.md`):** the primary
   conversational authoring, rubric judging, feedback-loop, and audit interface
   across agent hosts (Claude Code, Codex, Cursor, Antigravity, Gemini CLI).
3. **`wh dash` (TUI) & `--export` (HTML):** deterministic human viewers for
   auditing, reviewing diffs, accepting commits, and sharing static pages.
   TUI form expansion is frozen in favor of CLI + Skill. The dashboard changes
   the rulebook only through `wh change`, and each change stays a draft until
   accepted; the one other write is a person's own editor on a
   `whetstone/checks/` script, opened from the Script page. The dashboard is
   not a task tracker, a fleet console or a CI replacement.

## Surfaces

1. **CLI projections (bare `wh` & `wh dash --format markdown`):** Read-only
   views directly from `PageView` — bare `wh` for an instant terminal summary,
   and `wh dash --format markdown [--detail]` for a deterministic, lossless
   Markdown cascade (always Markdown even when piped) that agents display
   verbatim without paraphrasing.
2. **Portable Whetstone Skill (`skills/whetstone/SKILL.md`):** Host-agnostic
   conversational workflows over the 5-command CLI for onboarding, hard-rule
   proving loops, soft-rubric authoring/judging, append-only false-positive &
   escaped-bug capture, and human acceptance handoff.
3. **Interactive `wh dash` (Minimalist TUI — human viewer, form expansion frozen):**
   - **Single calm sheet** (the terminal's full width, prose paragraphs no
     wider than `104` cols, clean down to `80×24`; on a short terminal Home
     opens on its lists and `↑ More` / `↓ More` says what is off screen) with the
     animated 4-row × 7-column square diamond logo on Home, collapsing to a
     single-line breadcrumb bar off Home, hanging-indent wrapping that keeps
     left-gutter whitespace intact, dynamic screen-wide aligned column rails,
     and capitalized footer shortcuts (`↑↓ Select`, `Enter Open`, `M Campaigns`,
     `C Changelog`, `T Defaults`, `H Home`, `[` / `]` sibling rules).
   - **Home:** Capitalized editorial **Project Title & Mission** at the top,
     narrow top/bottom-bordered revolving **`CAMPAIGNS ▸`** ticker directly
     below, and strictly aligned sections with no borders between them:
     **Issues** (`!` health items & white drafts) → **Decisions** (rules past
     their review date or with an expired exclusion; `Enter` offers promote,
     tighten, extend and retire, or renew and drop for the exclusion)
     → **Categories** (when `>= 2`
     categories) or **Principles** directly (when `0–1` categories, with
     `✓ 1/1 verified` checkmarks) → **Retired** at the bottom. Changelog is
     opened via **`C`** rather than crowding Home.
   - **Defaults page (`T` from Home):** a full page in the stack, breadcrumb
     `Defaults`: what a rule inherits when it does not say what happens to
     its flags itself (Agents may, Edit budget, Priority). A value the
     rulebook sets reads plainly; Whetstone's built-in one is dim and tagged
     `· built-in`. `Enter` on a row opens its picker, whose first choice,
     `Use built-in`, drops the rulebook's value; the change is a draft like
     any other.
   - **Category → Principle → Rule drill-down:** Open a Category to see its
     Principles (mechanical proof tallies kept separate from rubrics); open a
     Principle to see it at the top with its serving Rules (`✓ Verified` /
     `◆ Judged by host`) underneath; open a Rule to see its statement and
     rationale over one aligned grid. A **Hard check**'s grid reads Enforces
     (with the animated `Commit · Push · CI` sweep), Check, Scope (with the
     files it matches), Except, From, When flagged (what an agent may do
     with its flags, how far it may edit, the priority and any batching; a
     value the rule inherits is dim and tagged `· default`, and when it
     inherits all three the row is one line; absent on a must rule, which
     files no finding), Unsure and Last flagged (when an AST or script rule last
     flagged, date first), then Test Cases. In an editable dashboard `↑↓`
     select the Enforces, Check, Scope, Except and When flagged rows and
     `Enter` edits the selected one through the picker or form that writes
     it. A **Soft rubric** shows its `Checklist` of numbered criteria with
     `✓ Pass`, `✗ Flag`, `Unsure`. Technical plumbing stays folded under
     **`Metadata (D)`**.
   - **Script page:** on a rule that runs a `whetstone/checks/` script, `O`
     opens the script as a page of its own (line numbers, no wrapping, `< >`
     to pan); `E` there opens it in the person's `$VISUAL` / `$EDITOR`, and
     the page reads the file again when the editor exits.
   - **Modals with pinned footers:** Auto-sized modals (`Issues To Fix`,
     `Pending Drafts`, `Picker`, `Prompt`, `Help`) keep commands pinned to the
     bottom modal footer, show explicit `Fix:` guidance, and let `Enter` wire
     missing Git hooks & CI directly.
   - **Overlays & fast actions:**
     - `p` Pending changes: field-level before/after diffs, principle link
       changes, exact Git commit message preview, and `a` Accept / `w` Withdraw.
     - `!` To fix: health diagnostics with exact `wh` fix commands and
       `Enter` to turn straight to the affected rule/principle.
     - `f` Fixtures: run `wh check --fixtures` live.
     - `s` Strength picker (`must` / `tolerate` / `should`; rubrics locked
       to `should`), `W` When flagged (what an agent may do with the rule's
       flags, its edit budget, the priority and batch, each picker opening
       with `Use default` to inherit; not on a rubric), `v` Link principle, `r` Retire, `e` Inline editor
       (`Ctrl+O` for `$EDITOR`, auto-probed on save), `n` New record
       (including a 3-criterion soft rubric starter template). On a hard
       rule's page `Enter` on a selected grid row opens the strength picker,
       the When flagged picker, or the inline editor on that row's field, so
       `s` and `W` stay keys but leave the footer.
     - `o` Script: a script rule's `whetstone/checks/` script as its own page.
   - **Guided Setup (`wh init`):** When no purpose and rule are committed
     yet, a short 3-step terminal screen (Purpose, Starters / Principles,
     Wire hooks & CI) ending in one commit.
4. **Static export (`wh dash --export <dir>`):** Zero-JS, pure-Rust static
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
- Every TUI change to the rulebook goes through
  `CommandService::execute(ServiceRequest::Change(...))` and stays a draft
  until a person accepts it. The one other write is a person's own editor on
  a `whetstone/checks/` script, opened from the Script page; it never
  touches `whetstone/rulebook.json`.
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
`not_run`, `judged_by_host`), when flagged (what happens to a rule's
flags: agents may, edit budget, priority, batch, unsure), agents may (what
an agent may do with a rule's flags: `discuss`, `confirm_first`,
`draft_pr`, `merge`), edit budget (how far an agent's fix may edit),
defaults (what a rule inherits when it names no value of its own), rulebook,
draft, accepted, retired, check, finding, scan (formerly sweep).
