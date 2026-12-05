# Design System: Whetstone (Terminal TUI)

## North Star: Minimalist, Scannable Engineering Rulebook

`wh dash` renders a single calm terminal sheet (max width `108` cols, clean
down to `80×24`) with no broken side frames or synthetic page numbers, using
plain text labels and strictly aligned columns across every section.

## Screen Hierarchy

1. **Header (Home vs. Sub-pages):**
   - **Home & Setup:** 4-row brand header with the animated 4-row × 7-column
     (`1.05:1` square) isometric diamond logo (`src/tui/anim.rs`, paired
     true-color half-blocks `▀`/`▄`/`█` faithful to the 3-tone orange diamond
     over an ink V-chevron, with a gentle specular honing glint), beside
     `Whetstone vX.Y.Z`, canonical `<repo> · <branch> · <~/path>`, and plain-text
     status + shorthand date (`2 issues · 1 draft · Updated Dec 5`, or
     `✓ All clean · Updated Dec 5`). Drafts stay crisp white/ink, never orange.
   - **Off Home (all sub-pages):** Collapses to a single 1-line breadcrumb bar
     (`◆ Whetstone › Category › Principle › rule.id` on the left, quiet status +
     shorthand date on the right) above a thin divider — never repeating the
     4-row logo.
2. **Home (`Page::Contents`):**
   - **Editorial Project Title & Mission** right at the top: capitalized,
     wide-tracked project name with an accent underline (`W H E T S T O N E` /
     `─────────────────`) above a word-wrapped mission paragraph that preserves
     exact left-gutter whitespace on every line.
   - **Revolving Campaigns Ticker** (`CAMPAIGNS ▸`) inside a narrow top and
     bottom border, looping active campaigns and measures continuously (`M`
     opens the full Campaigns screen). Omitted when a repo has no campaigns.
   - **Aligned Sections (no borders between them, no Changelog on Home):**
     1. **Issues** (`!` amber glyph for health issues, white `◦` for drafts;
        omitted when clean).
     2. **Categories** (when a repo defines `>= 2` categories) **or
        Principles** directly (when a repo defines `0–1` categories), with
        `✓` checkmarks on verified counts (`✓ 1/1 verified`).
     3. **Retired** at the bottom (omitted when empty).
   - Column widths fit the rows on screen dynamically so every section locks
     onto identical vertical rails with zero dead void and proper
     singular/plural grammar (`1 principle · 1 rule`).
3. **Drill-Down Screens & Modals:**
   - **Category (`Page::Category`):** Category name, `@owner`, summary, and
     aligned `Principles` table.
   - **Principle (`Page::Principle`):** Principle statement, rationale (with
     clean vertical breathing room and hanging-indent wrapping), optional
     `Yields to`, and aligned `Rules` table (`✓ Verified`, `◆ Judged by host`,
     `✗ Failing`).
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
   - **Modals (`Issues To Fix`, `Pending Drafts`, `Picker`, `Prompt`, `Help`):**
     Auto-sized to fit content with inner horizontal/vertical padding, hanging
     indents on wrapped prose, explicit `Fix:` remediation (including `Enter
     Wire Hooks & CI` for `gates`/`ci` issues), and a hairline-separated footer
     pinned to the bottom of the modal.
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
