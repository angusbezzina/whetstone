# Design System: Whetstone (Terminal TUI)

## North Star: Minimalist, Scannable Engineering Rulebook

`wh dash` renders a single calm terminal sheet across the terminal's full
width (lists, tables and rules span it; a paragraph of prose is set no wider
than `104` cols; clean down to `80×24`) with no broken side frames or synthetic page numbers, using
plain text labels and strictly aligned columns across every section.

**Scope boundary (3-layer split):** Conversational rule authoring, AST/rubric
iteration, and audit workflows live in the `wh` CLI and the portable Whetstone
Skill (`skills/whetstone/SKILL.md`), backed by `wh dash --format markdown` for
lossless agent display. `wh dash` and `wh dash --export` remain deterministic
human viewers for inspection, diff review, acceptance, and sharing — TUI form
expansion is frozen.

## Screen Hierarchy

1. **Header (Home vs. Sub-pages):**
   - **Home & Setup:** 5-row brand header with the animated 5-row × 7-column
     isometric diamond logo (`src/tui/anim.rs`, paired true-color half-blocks
     `▀`/`▄`/`█` faithful to the 3-tone orange diamond gently levitating above
     a stationary ink V-chevron floor, with a calm specular honing glint),
     beside `Whetstone vX.Y.Z`, canonical `<repo> · <branch> · <~/path>`, and
     plain-text status + shorthand date (`2 issues · 1 draft · Updated Dec 5`,
     or `✓ All clean · Updated Dec 5`). Drafts stay crisp white/ink, never
     orange.
   - **Off Home (all sub-pages):** Collapses to a single 1-line breadcrumb bar
     (`◆ Whetstone › Category › Principle › rule.id` on the left, quiet status +
     shorthand date on the right) above a thin divider — never repeating the
     5-row logo.
2. **Home (`Page::Contents`):**
   - **Editorial Project Title & Mission** right at the top: capitalized,
     wide-tracked project name with an accent underline (`W H E T S T O N E` /
     `─────────────────`) above a word-wrapped mission paragraph that preserves
     exact left-gutter whitespace on every line (`E Edit Mission` lives in the
     footer).
   - **Revolving Campaigns Ticker** (`CAMPAIGNS ▸`) inside a narrow top and
     bottom border, looping active campaigns and measures continuously (`M`
     opens the full Campaigns screen). Omitted when a repo has no campaigns.
   - **Aligned Sections (no borders between them, no Changelog on Home):**
     1. **Issues** (`!` amber glyph for health issues, white `◦` for drafts;
        omitted when clean).
     2. **Decisions** (rules past their review date or with an expired
        exclusion; omitted when none).
     3. **Categories** (when a repo defines `>= 2` categories) **or
        Principles** directly (when a repo defines `0–1` categories), with
        `✓` checkmarks on verified counts (`✓ 1/1 verified`).
     4. **Retired** at the bottom (omitted when empty).
   - Column widths fit the rows on screen dynamically so every section locks
     onto identical vertical rails with zero dead void and proper
     singular/plural grammar (`1 principle · 1 rule`).
   - **Inline Editor Block (`E` / `N`):** Editing the Mission on Home,
     a Principle, a Rule, a Category, or a Campaign—and drafting new entries
     via `N`—opens a structured inline bordered block directly inside the
     Whetstone page sheet so the Whetstone header/breadcrumbs above and the
     Whetstone footer below stay visible at all times. Vivid Whetstone orange
     title, labeled wrapped fields with an active `›` cursor and `▌` caret
     (`←→` / `Home` / `End` / `Ctrl+U` / `Ctrl+W`), `Tab` / `↑↓` field
     switching, auto-scrolling on short terminals, and explicit `Enter Save
     Draft` and `Esc Back to Dash` controls pinned inside both the block and
     the footer (`Ctrl+O` opens raw JSON in `$EDITOR` only when explicitly
     requested).
3. **Drill-Down Screens & Modals:**
   - **Category (`Page::Category`):** Category name, `@owner`, summary, and
     aligned `Principles` table.
   - **Principle (`Page::Principle`):** Principle statement, rationale (with
     clean vertical breathing room and hanging-indent wrapping), optional
     `Yields to`, and stacked 2-line `Rules` rows so the full rule statement
     sits on line 1 (with `✓ Verified` / `◆ Judged by host` right-aligned) and
     enforcement + check metadata (`Blocks Push & CI · Automatic (formatter)`)
     sits dimmed underneath on line 2.
   - **Rule (`Page::Rule`):** Statement + right-aligned proof/status badge on
     line 1, rationale below, then a compact aligned specification grid with
     a 14-column label rail (`Last flagged` fits it) and a 2-column gutter
     that carries the selection cursor (`›`):
     - **Hard check:** `Enforces` (with inline `□ Commit · ■ Push · ■ CI`
       stage indicators), `Check` (the kind, then the command dim and in
       brackets, `Script (whetstone/checks/x.sh)`, wrapping under the kind
       when narrow; an AST query keeps its `│` block), `Scope` (`Whole repo`,
       one path on the row, or one `• path` per line; the matched-file count
       dim after ` · ` or on its own line, and `0 files: these paths match
       nothing (scope rot)` in the warn style), `Except` (the same, dim),
       `From`, `When flagged` (the class in words with its name dim, then the
       edit budget in words with its name, `· Priority P2` and any batching
       dim; each inherited value dim and followed by `· default`, and one
       line, `<class in words> · default`, when all three are inherited;
       absent on a must rule), `Unsure`, `Last flagged` (date first,
       `Checking the last 50 commits…` while the history is read), then
       `Test Cases` (`2/2 passed`, `✗ Flag` / `✓ Pass` · `✓ Passed`). When
       editable, `↑↓` select the Enforces, Check, Scope, Except and When
       flagged rows (`›` in the gutter, the label in the selected style) and
       `Enter` edits the selected row.
     - **Soft rubric:** `Judges` scope and an interactive numbered `Checklist`
       where `↑↓` selects criteria, `Enter` edits a criterion's question,
       Pass/Flag examples, unsure note, or scope in-TUI, `A` adds (up to 7),
       and `X` removes (down to 3).
     - Small screens (`< 84` cols) automatically stack table rows and wrap
       header/modal text cleanly; vertical scroll auto-tracks the selected item
       and clamps strictly to content height, with `< >` / `Shift+←→`
       horizontal panning whenever any line exceeds viewport width. Low-level
       metadata (`Mode`, `When flagged` for a must rule, `Digest`, recent
       `History`, and `CLI` commands) toggles quietly via **`D Metadata`** in
       the footer with no inline heading when collapsed.
   - **Script (`Page::Script`, `O` on a script rule):** a full page in the
     stack, breadcrumb `… › rule.id › Script`: the repository-relative path
     and line count dim, a blank line, then the file behind a right-aligned
     dim line-number gutter in the code style, never wrapped (`< >` pans,
     tabs are four spaces). Capped at 2,000 lines / 256 KiB with a dim
     `… N more lines not shown`; a missing, unreadable or non-UTF-8 file is
     one warn line. Footer: `← Back`, `↑↓ Scroll`, `E Edit Script`, `H Home`,
     `? Help`.
   - **Modals (`Issues To Fix`, `Pending Drafts`, `Picker`, `Prompt`, `Help`):**
     Vivid Whetstone orange modal titles (explicitly stripping `DIM` from the
     hairline border), bold headlines for every issue in `Issues To Fix`,
     auto-sized height with inner padding, hanging indents on wrapped prose,
     explicit `Fix:` remediation (including `Enter Wire Hooks & CI` for
     `gates`/`ci` issues), and a hairline-separated footer pinned to the bottom
     of the modal.
   - **Campaigns (`M`), Changelog (`C`), Defaults (`T`), and Retired:**
     Dedicated views reachable by keyboard shortcut or selection, with `H`
     returning Home. Defaults uses the rule grid's 14-column label rail
     (Agents may, Edit budget, Priority): a value the rulebook sets in ink,
     Whetstone's built-in one dim with `· built-in`.
4. **Capitalized Footer:** Clear, properly capitalized key hints (`↑↓ Select`,
   `Enter Open`, `M Campaigns`, `C Changelog`, `T Defaults`, `E Edit Mission`, `N New`,
   `? Help`, `Q Quit`).

## Color & Motion Discipline

- **Theme-adaptive ink (`Color::Reset`):** Never paints opaque backgrounds,
  adapting cleanly to light and dark terminals. The chevron base of the
  diamond logo uses `Color::Reset` so it stays light on dark backgrounds and
  dark on light backgrounds automatically.
- **White drafts:** Uncommitted draft counts and labels render in white/ink
  (`Color::Reset`), never orange.
- **Orange budget (`#e66c3a`):** Spent only on the diamond logo, modal titles,
  active selection cursor (`›`), `CAMPAIGNS ▸`, blocking (`MUST`) emphasis, and
  hard failures.
- **`NO_COLOR`:** Collapses color to bold/dim styling; every state remains
  distinguishable by plain text and glyph.
- **Motion (`src/tui/anim.rs`):** Gentle vertical levitation and specular
  honing glint on the diamond logo above its stationary V-chevron floor,
  continuous circular ticker on `CAMPAIGNS ▸`, `outExpo` divider plotting, and
  460ms `Commit -> Push -> CI` stage sweep. `Animator::settled()` keeps
  `TestBackend` snapshots 100% deterministic.

## Static HTML Export (`wh dash --export <dir>`)

A standalone zero-JS HTML file generated directly in Rust
(`src/service/export.rs`) with WCAG AA contrast in light and dark modes,
zero third-party requests, and responsive layout down to 320px.
