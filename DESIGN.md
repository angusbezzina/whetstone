# Design System: Whetstone (Terminal Standards Sheet)

## North Star: Calm Standards Sheet in the Terminal

Whetstone's interface follows the restraint of modern terminal-native tools
(Claude Code, Codex) paired with Whetstone's editorial identity: **hierarchy
comes from whitespace, weight, indentation, and hairline Unicode rules —
never from nested double borders or heavy boxes.**

## Color & Theme Discipline

The TUI never paints an opaque background color and never hardcodes white
or black foreground text. Using `Color::Reset` lets the sheet adapt natively
to both light and dark terminal themes.

- **Ink (`Color::Reset`):** Primary statements, prose, active titles, and
  `✓ PROVEN` marks.
- **Dim (`Modifier::DIM`):** Hairline separators (`─`, `│`, `├`, `└`),
  metadata (`commit · push · CI`), paths, short hashes, and folded hints.
- **Whetstone Orange (`Color::Rgb(230, 108, 58)`):** Spent strictly within
  the Orange Budget:
  - active selection marker (`›`) and focused header accents;
  - uncommitted revision marks (`Δ`) and added lines in diffs;
  - failures (`✗ FAIL`), health problems (`!`), and `MUST` gate emphasis.
- **`NO_COLOR`:** When `NO_COLOR` is set (non-empty), orange collapses to
  bold/reverse styling with zero color escape codes; every status remains
  distinguishable by glyph (`›`, `Δ`, `✓`, `✗`, `○`, `◆`, `!`).

## Layout Geometry

- **Wide (`width >= 100` cols):** Two-pane master-detail split separated by
  a single `│` hairline (`42%` trickle-down tree left, `58%` reading sheet
  right). Both panes scroll independently.
- **Narrow (`width < 100` cols, clean down to `80×24`):** Single-pane
  drilldown. The trickle-down tree fills the width; `Enter` opens the full-
  width reading sheet for the selected item; `Esc` / `Backspace` returns.
- **Header (2 rows + `─` hairline):**
  - Row 1: `WHETSTONE` wordmark · project · `branch @ rev` · mode badge
    (`[EDIT]` / `[READ-ONLY]`) · right-aligned `Δ N pending` / `! N to fix`.
  - Row 2: Active filter banner (`/query`, `campaign: …`, `category: …`) or
    quiet 1-line summary.
- **Footer (1 row + optional status bar):**
  - Context-aware, zero-memorization key hints (`↑↓ move · Enter inspect · d details · f fixtures · e edit · n new · p pending · ! to fix · / filter · ? help · q quit`).
  - Status/warning bar sits directly above the footer; warnings and probe
    refusals stay visible until dismissed (`Esc`) or replaced by the next
    action.

## Trickle-Down Tree & Reading Sheet

- **Expanded by default:** Opening `wh dash` immediately reveals the full
  chain: `Purpose` → `Campaigns` (with live `count → target`) → `Principles`
  (`[category · @owner]`, mechanical tally `2/2 proven` + quiet `1 rubric`)
  → 1-line `Rules` (`must`/`tol≤N`/`should` · `hard`/`rubric` · proof mark).
  Retired and Changelog start collapsed at the bottom.
- **Read-first Rule Sheet:** Shows only 4 calm blocks upfront:
  1. Statement + Gate & Validation line (`MUST · blocks gate` / `HARD · lint · commit · push · CI · ✓ PROVEN` or `SOFT · rubric (3 criteria) · ◆ JUDGED BY HOST`)
  2. **Why** (rationale prose)
  3. **Validation** (enforcer command/query, or rubric `scope` + numbered yes/no criteria with `flag:` / `pass:` / `unsure:`)
  4. **Proof & Examples** (per-example verdicts)
  All mechanical plumbing (`paths`, `exclude`, `mode`, `sweep`, `priority`,
  `batch`, `serves`, `source`, `history`, `id/digest`, `wh` commands) folds
  behind `d` (`Details`) with a 1-line summary.
- **Zero painful TUI forms:** Fast toggles use inline `↑↓` + `Enter`
  pickers (`s` strength, `p` pending accept/withdraw); prose-heavy edits
  (`e` edit, `n` new record/rubric) hand off cleanly to `$EDITOR` on a
  structured template and auto-probe on save.

## Static HTML Export (`wh dash --export <dir>`)

A single zero-JS, self-contained HTML file generated directly in Rust
(`src/service/export.rs`). Uses the same Standards-Sheet visual grammar:
square corners, hairline borders, `prefers-color-scheme` light/dark tokens,
WCAG AA text contrast (`#c2410c` on `#ffffff` = 5.18:1 in light; `#ef7d4e`
on `#0b0c0f` = 7.18:1 in dark), semantic `<h1>`–`<h3>` headings, collapsible
`<details>` for rubric criteria and commit diffs, and clean wrapping down
to 320px.
