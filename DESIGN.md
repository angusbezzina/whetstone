# Design System: Whetstone (Terminal Notebook)

## North Star: A Calm Field Rulebook You Turn Pages Through

`wh dash` is designed like a **bound engineering notebook**, not a noisy
multi-pane console. One calm, centered page sits on screen at a time
(max width `94` cols, clean down to `80×24`), bounded on the left by a
subtle spine (`┃`) and divided by thin horizontal rules (`─`).

## Page-Turn Flow

1. **Page 1 — Cover & Table of Contents:**
   - **Animated isometric Whetstone logo** (`src/tui/anim.rs`, crisp
     Unicode half-blocks with a gentle honing-edge light glint) beside the
     `W H E T S T O N E` wordmark, project, branch/revision and health.
   - **Purpose / Mission** right up top in bold statement + quiet rationale.
   - **Campaigns** listed cleanly underneath with live `count → target`
     measures (selectable to turn to that campaign's page).
   - **Table of Contents** with dotted leaders (`····· p. N →`) listing
     every **Category** (`@owner`, principle & rule counts) plus
     **Changelog & Retired**.
2. **Category Page:** Lists the **Principles** in that category with quiet
   tallies (`1/1 hard proven · 1 rubric`) — rubrics never penalize
   mechanical proof counts.
3. **Principle Page:** Shows the **Principle** prominently at the top with
   its quiet rationale and optional `YIELDS TO` note, and the **Rules**
   serving it underneath.
4. **Rule Page:** Shows the **Rule**, its **Why**, and 3 crisp stamps
   (**Gate strength** · **Validation** · **Proof**), followed by:
   - **Hard check:** exact command/query, animated **`commit → push → CI`**
     gate-pass stage sweep, and `MUST FLAG` / `MUST PASS` examples.
   - **Soft rubric:** `Judges: <scope>` and numbered yes/no criteria with
     `PASS` / `FLAG` snippets and `unsure:` guidance.
   - Plumbing (`paths`, `exclude`, `sweep`, `history`, `wh` commands)
     stays folded under **Margin notes (`d`)**.
5. **Changelog & Retired Page:** Dated Git decision log with struck/added
   diffs and retired entries.

## Color & Motion Discipline

- **Theme-adaptive ink (`Color::Reset`):** Never paints opaque backgrounds
  or hardcodes white/black ink, so it adapts automatically to light and
  dark terminals.
- **Orange budget (`#e66c3a`):** Spent only on the isometric Whetstone
  logo, active cursor/selection (`›`), uncommitted deltas (`Δ`), failures
  (`!`/`✗`), and `MUST` gate emphasis.
- **`NO_COLOR`:** Collapses orange to bold styling; every state remains
  distinguishable by glyph (`◈`, `›`, `Δ`, `✓`, `✗`, `○`, `◆`, `!`).
- **Motion (`src/tui/anim.rs`):** 260ms `outExpo` page-turn slide &
  hairline plotting, 460ms `commit → push → CI` gate-pass stage sweep on
  hard rule pages, and a calm periodic honing glint across the isometric
  stone logo. `Animator::settled()` keeps `TestBackend` snapshots 100%
  deterministic.

## Static HTML Export (`wh dash --export <dir>`)

A standalone zero-JS HTML file generated directly in Rust
(`src/service/export.rs`) with WCAG AA contrast in light and dark modes,
zero third-party requests, and responsive layout down to 320px.
