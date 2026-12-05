# Design System: Whetstone (Terminal TUI)

## North Star: Minimalist, Scannable Engineering Rulebook

`wh dash` renders a single calm terminal sheet (max width `108` cols, clean
down to `80×24`) with no broken side frames or synthetic page numbers, using
plain text labels and strictly aligned columns across every section.

## Screen Hierarchy

1. **Dynamic 4-Row Header:**
   - **Animated 4-row × 7-column (`1.05:1` square) isometric diamond logo**
     (`src/tui/anim.rs`, paired true-color half-blocks `▀`/`▄`/`█` faithful to
     the 3-tone orange diamond over an ink V-chevron, with a gentle specular
     honing glint).
   - **Line 1:** `Whetstone vX.Y.Z` (plus `[Read-only]` when read-only).
   - **Line 2 (dynamic):** `<repo> · <branch> · <path>` on Home, adapting into
     breadcrumbs (`Category › Principle › rule.id`) on sub-pages.
   - **Line 3:** Plain-text status and shorthand date (`1 issue · 1 draft · Updated Dec 5`,
     or `All clean · Updated Dec 5`). Drafts stay crisp white/ink, never orange.
2. **Home (`Page::Contents`):**
   - **Project Name & Mission** right at the top (titled with the repository's
     own name, never `"PURPOSE"`).
   - **Revolving Campaigns Ticker** (`CAMPAIGNS ▸`) inside a narrow top and
     bottom border, looping active campaigns and measures continuously (`M`
     opens the full Campaigns screen). Omitted when a repo has no campaigns.
   - **Aligned Sections (no borders between them, no Changelog on Home):**
     1. **Issues** (health items and uncommitted drafts, omitted when clean).
     2. **Categories** (when a repo defines `>= 2` categories) **or
        Principles** directly (when a repo defines `0–1` categories).
     3. **Retired** at the bottom (omitted when empty).
   - Every row across all sections shares identical column boundaries
     (`cursor | glyph | title | summary | right-aligned metric/date`) with
     proper singular/plural grammar (`1 principle · 1 rule`).
3. **Drill-Down Screens:**
   - **Category (`Page::Category`):** Category name, `@owner`, summary, and
     aligned `Principles` table.
   - **Principle (`Page::Principle`):** Principle statement, rationale,
     optional `Yields to`, and aligned `Rules` table.
   - **Rule (`Page::Rule`):** Statement, rationale, plain-English 3-part
     summary (`Blocks Push & CI` / `Blocks if > N breaks` / `Advisory only` ·
     `Automatic (<tool>)` / `Host Rubric (<N> criteria)` · `✓ Verified` /
     `◆ Judged by host`), followed by:
     - **Hard check:** `How It Checks` command, animated `□ Commit ■ Push ■ CI`
       gate-pass sweep, and compact `Examples` (`✗ Flag` / `✓ Pass` · `✓ Held`).
     - **Soft rubric:** `Checklist · Judges: <scope>` and numbered yes/no
       criteria with `✓ Pass`, `✗ Flag`, and `Unsure:`.
     - Plumbing (`paths`, `exclude`, `sweep`, `digest`, `wh` CLI commands)
       stays folded under **`▸ Details (D)`**.
   - **Campaigns (`M`), Changelog (`C`), and Retired:** Dedicated views
     reachable by keyboard shortcut or selection, with `H` returning Home.
4. **Capitalized Footer:** Clear, properly capitalized key hints (`↑↓ Select`,
   `Enter Open`, `M Campaigns`, `C Changelog`, `E Edit`, `N New`, `? Help`,
   `Q Quit`).

## Color & Motion Discipline

- **Theme-adaptive ink (`Color::Reset`):** Never paints opaque backgrounds,
  adapting cleanly to light and dark terminals. The chevron base of the
  diamond logo uses `Color::Reset` so it stays light on dark backgrounds and
  dark on light backgrounds automatically.
- **White drafts:** Uncommitted draft counts and labels render in white/ink
  (`Color::Reset`), never orange.
- **Orange budget (`#e66c3a`):** Spent only on the diamond logo, active
  selection cursor (`›`), `CAMPAIGNS ▸`, blocking (`MUST`) emphasis, and
  hard failures.
- **`NO_COLOR`:** Collapses color to bold/dim styling; every state remains
  distinguishable by plain text and glyph.
- **Motion (`src/tui/anim.rs`):** Specular honing glint on the square diamond
  logo, continuous circular ticker on `CAMPAIGNS ▸`, `outExpo` divider
  plotting, and 460ms `Commit -> Push -> CI` stage sweep. `Animator::settled()`
  keeps `TestBackend` snapshots 100% deterministic.

## Static HTML Export (`wh dash --export <dir>`)

A standalone zero-JS HTML file generated directly in Rust
(`src/service/export.rs`) with WCAG AA contrast in light and dark modes,
zero third-party requests, and responsive layout down to 320px.
