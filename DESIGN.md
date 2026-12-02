---
name: Whetstone
description: The rulebook drawn as a controlled engineering document, one framed sheet with the mission, the principles each with a tally of proven rules, and the numbered rules under them.
colors:
  desk: "#e9e6df"
  sheet: "#ffffff"
  ink: "#0a0a0a"
  ink-2: "#47443f"
  ink-3: "#6b675f"
  rule: "#d8d4cb"
  frame: "#0a0a0a"
  card: "#f6f4ef"
  muted: "#f1eee8"
  muted-foreground: "#5c5850"
  input: "#c9c4ba"
  primary: "#e66c3a"
  primary-hover: "#d95f2d"
  primary-foreground: "#0a0a0a"
  struck: "#c2410c"
  wash: "#fdf1eb"
  ring: "#e66c3a"
  stone-top: "#e66c3a"
  stone-left: "#c2410c"
  stone-right: "#d95f2d"
  dark-desk: "#050506"
  dark-sheet: "#0b0c0f"
  dark-ink: "#ece8df"
  dark-ink-2: "#bdb7ac"
  dark-ink-3: "#928c81"
  dark-rule: "#262830"
  dark-frame: "#8d877c"
  dark-card: "#121419"
  dark-muted: "#15171d"
  dark-muted-foreground: "#a8a297"
  dark-accent: "#1a1d24"
  dark-input: "#343741"
  dark-primary-hover: "#ef7d4e"
  dark-primary-foreground: "#0b0c0f"
  dark-struck: "#ef7d4e"
  dark-wash: "#1f1510"
typography:
  purpose:
    fontFamily: "Vollkorn, Georgia, serif"
    fontSize: "1.5rem"
    fontWeight: 500
    lineHeight: 1.25
  headline:
    fontFamily: "Oswald, 'Arial Narrow', sans-serif"
    fontSize: "1.375rem"
    fontWeight: 600
    lineHeight: 1
    letterSpacing: "0.04em"
  title:
    fontFamily: "Oswald, 'Arial Narrow', sans-serif"
    fontSize: "1.125rem"
    fontWeight: 500
    letterSpacing: "0.04em"
  wordmark:
    fontFamily: "Oswald, 'Arial Narrow', sans-serif"
    fontSize: "1.0625rem"
    fontWeight: 600
    lineHeight: 1
    letterSpacing: "0.22em"
  statement:
    fontFamily: "Vollkorn, Georgia, serif"
    fontSize: "1.0625rem"
    fontWeight: 500
    lineHeight: 1.375
  body:
    fontFamily: "Vollkorn, Georgia, serif"
    fontSize: "16px"
    fontWeight: 400
    lineHeight: 1.55
    fontFeature: "'lnum' 1, 'tnum' 1"
  body-small:
    fontFamily: "Vollkorn, Georgia, serif"
    fontSize: "0.9375rem"
    fontWeight: 400
    lineHeight: 1.55
  number:
    fontFamily: "Oswald, 'Arial Narrow', sans-serif"
    fontSize: "0.8125rem"
    fontWeight: 600
    letterSpacing: "0.04em"
  button:
    fontFamily: "Oswald, 'Arial Narrow', sans-serif"
    fontSize: "0.8125rem"
    fontWeight: 500
    letterSpacing: "0.08em"
  label:
    fontFamily: "Oswald, 'Arial Narrow', sans-serif"
    fontSize: "0.6875rem"
    fontWeight: 500
    lineHeight: 1.2
    letterSpacing: "0.1em"
  mono:
    fontFamily: "'JetBrains Mono', ui-monospace, 'SF Mono', Menlo, Consolas, monospace"
    fontSize: "0.8125rem"
rounded:
  none: "0px"
spacing:
  hairline: "1px"
  cell-x: "12px"
  cell-y: "8px"
  band-x: "16px"
  band-x-sm: "24px"
  detail: "16px"
  group: "40px"
  section: "48px"
  part: "64px"
  sheet-margin: "24px"
  desk-margin: "32px"
components:
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.primary-foreground}"
    typography: "{typography.button}"
    rounded: "{rounded.none}"
    height: "36px"
    padding: "8px 16px"
  button-primary-hover:
    backgroundColor: "{colors.primary-hover}"
  button-outline:
    backgroundColor: "{colors.sheet}"
    textColor: "{colors.ink}"
    typography: "{typography.button}"
    rounded: "{rounded.none}"
    height: "32px"
    padding: "0 12px"
  button-outline-hover:
    backgroundColor: "{colors.muted}"
  button-ghost:
    backgroundColor: "transparent"
    textColor: "{colors.ink}"
    typography: "{typography.button}"
    rounded: "{rounded.none}"
    height: "32px"
    padding: "0 12px"
  button-destructive:
    backgroundColor: "transparent"
    textColor: "{colors.struck}"
    typography: "{typography.button}"
    rounded: "{rounded.none}"
    height: "36px"
    padding: "8px 16px"
  button-destructive-hover:
    backgroundColor: "{colors.wash}"
  input:
    backgroundColor: "{colors.sheet}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.none}"
    height: "36px"
    padding: "4px 12px"
  header-cell:
    backgroundColor: "{colors.sheet}"
    textColor: "{colors.ink}"
    typography: "{typography.body-small}"
    rounded: "{rounded.none}"
    padding: "12px 16px"
  chip:
    backgroundColor: "transparent"
    textColor: "{colors.ink-2}"
    typography: "{typography.label}"
    rounded: "{rounded.none}"
    height: "20px"
    padding: "0 6px"
  chip-strong:
    backgroundColor: "transparent"
    textColor: "{colors.ink}"
    typography: "{typography.label}"
    rounded: "{rounded.none}"
    height: "20px"
    padding: "0 6px"
  pending-band:
    backgroundColor: "{colors.wash}"
    textColor: "{colors.ink}"
    rounded: "{rounded.none}"
    padding: "12px 24px"
  rule-detail:
    backgroundColor: "{colors.sheet}"
    textColor: "{colors.ink}"
    rounded: "{rounded.none}"
    padding: "0 0 0 16px"
  command:
    backgroundColor: "{colors.card}"
    textColor: "{colors.ink}"
    typography: "{typography.mono}"
    rounded: "{rounded.none}"
    padding: "4px 8px"
  tooltip:
    backgroundColor: "{colors.ink}"
    textColor: "{colors.sheet}"
    rounded: "{rounded.none}"
    padding: "6px 12px"
---

# Design System: Whetstone

## Overview

**Creative North Star: "The Standards Sheet"**

The dashboard draws the rulebook as a controlled engineering document. One sheet sits on a desk inside a 1px drawing frame with zone ticks in its margin: a header across the top, then what to fix, then the mission, then the principles, each one line with a tally of its proven rules that opens to the numbered requirements serving it, then Retired and the Changelog, the rulebook's Git history, each folded to one line. Every value on the sheet is edited where it stands. It is not an admin console: there is no sidebar, no stat card and no data grid. Sharing rules is the drawing office's transmittal: the same sheet, listing what is issued to another repository, with a transmittal block saying what goes.

The sheet is ink on paper in light mode and bone on near-black in dark. Every division is a hairline. Corners are square, nothing casts a shadow, and nothing is a rounded card. Orange is the drawing's revision colour: it marks what differs from the last commit, the one primary action, and focus. Density is a drawing's density: the whole rulebook is visible as one line per principle, and opening a line shows its rules, each one line again, opening onto its fields beside a `frame` rail.

Type does the work a drafting office would give it. Oswald caps set labels, requirement numbers, section heads and buttons. Vollkorn sets statements, rationale and running text. JetBrains Mono appears only for commands, paths, ids and short commit hashes.

**Key Characteristics:**
- A framed sheet (1px frame) on a darker desk, with zone ticks 1 to 6 and A to D from 1024px up.
- A header of three hairline-separated cells: the wordmark, where the rulebook lives and when it last changed, and the tab's mode with Share / Import.
- Requirements numbered H1, H2… and S1, S2… per group, with three fixed stage cells (commit, push, CI).
- The delta triangle (Δ) as the only revision mark, orange when something is uncommitted.
- Radius 0 everywhere, hairline rules, no shadows.
- Motion that plots: lines draw first, text follows, expo out, none under reduced motion.

## Colors

Ink on a sheet on a desk, with one orange that means "this differs from the last commit" or "this is the action".

### Primary
- **Whetstone Orange** (`primary`): the primary button fill, the delta mark on drafted rows and the mission, the pending band's Δ, the active tab underline, the checked switch, the text caret, selection and the focus ring (`ring`). The same value in light and dark.
- **Pressed Orange** (`primary-hover`, `dark-primary-hover`): the primary button on hover; lighter in dark so it still lifts off the sheet.
- **Struck Orange** (`struck`, `dark-struck`): the deeper orange used for text-weight marks: the STONE half of the wordmark, struck-through old values (`.del`), the destructive outline button, action labels in diffs ("Added", "Changed"), "Must flag" in examples, a Failing proof. In dark it is the lighter `#ef7d4e` so it holds contrast.
- **Revision Wash** (`wash`, `dark-wash`): the pending band's background and the 1.2s flash behind a notice that just changed. It is the only tinted surface.

### Neutral
- **Desk** (`desk`, `dark-desk`): the page behind the sheet and the scrollbar track.
- **Sheet** (`sheet`, `dark-sheet`): the drawing surface: header cells, opened rules, inputs, the Add rule panel.
- **Ink** (`ink`, `dark-ink`): text and the filled stage cell. In dark it is a warm bone, not white.
- **Ink 2** (`ink-2`, `dark-ink-2`): secondary prose: hints, summaries, rationale captions.
- **Ink 3** (`ink-3`, `dark-ink-3`): labels, unfilled stage cells, requirement numbers at rest, dates and hashes.
- **Rule** (`rule`, `dark-rule`): every hairline inside the sheet: row dividers, header gaps, chip and code borders. Also the shadcn `border` token.
- **Frame** (`frame`, `dark-frame`): the drawing frame, section rules, the opened rule's rail, strong chips and selected options. In dark it is a mid grey so the frame reads as a drawn line rather than a glare.
- **Card** (`card`, `dark-card`): the inset ground of commands, code examples and the commit-message preview, and the row hover (at 70%).
- **Muted** (`muted`, `dark-muted`, `dark-accent`): button and toggle hover grounds. `accent` and `secondary` equal `muted` in light.
- **Input** (`input`, `dark-input`): field borders and the unchecked switch.

### Named Rules
**The Orange Budget Rule.** Orange is spent only on the revision delta and pending marks, the one primary action per context, focus and selection (the stage cells a rule runs at, the open principle's number), what to fix (the To fix head, its 2px left rule and each problem's icon), a failing count, and struck-through or destructive text. Everything else is ink.

**The One Fill Rule.** The primary button is the only solid orange fill on the sheet. A second solid orange shape in the same view is a mistake.

## Typography

**Display Font:** Oswald variable (200 to 700), with "Arial Narrow", sans-serif
**Body Font:** Vollkorn variable (400 to 900, roman and italic), with Georgia, serif
**Code Font:** JetBrains Mono variable (100 to 800, roman), with ui-monospace, "SF Mono", Menlo, Consolas, monospace. Weight 420 on the light sheet and 470 on the dark one; ligatures and contextual alternates off, slashed zero on, so `->` and `--` stay as typed.

**Character:** a condensed engineering capital beside a warm book serif. Oswald is always uppercase and tracked; Vollkorn is never uppercase. Numerals are lining and tabular throughout (`font-variant-numeric: lining-nums tabular-nums` on `body`). Fonts ship latin only, self-hosted, `font-display: swap`.

### Hierarchy
- **Purpose** (Vollkorn 500, 1.625rem, 2rem from 640px, 2.375rem from 1024px, line-height 1.22, max 62rem, `text-wrap: pretty`): the mission sentence under a Mission label. The largest text on the sheet.
- **Principle** (Vollkorn 500, 1.1875rem, 1.3125rem from 640px, line-height snug): a principle's statement in its line. Its reason is not shown on the sheet; it stays in the rulebook.
- **Headline** (Oswald 600 caps, 1.25rem, line-height 1, tracking 0.04em): section heads ("Principles", "Retired", "Changelog"); a folded head has its one-line summary beside it in 0.875rem `ink-3`.
- **Tally** (Oswald 500, 1.375rem, tabular): proven over total for a principle's rules, the total in `ink-3`, followed by a Proven label.
- **Title** (Oswald 500 caps, 1.125rem): panel heads such as "Add a rule" and setup steps. The setup step index is Oswald 600 at 2rem in `ink-3`.
- **Wordmark** (Oswald 600 caps, 1.0625rem, tracking 0.22em): WHET in ink, STONE in `struck`.
- **Statement** (Vollkorn 400, 1rem, line-height snug): a rule's statement in its line; under it, in 0.875rem `ink-3`, the proof mark and how and where it is checked.
- **Body** (Vollkorn 400, 16px, line-height 1.55): running text. Secondary text is 0.9375rem; captions 0.875rem; the colophon 0.8125rem. Summaries and empty states are italic.
- **Number** (Oswald 600 caps, 0.8125rem): requirement numbers, `ink-3` at rest and ink when the row is open.
- **Button** (Oswald 500 caps, 0.8125rem, tracking 0.08em): every button.
- **Label** (Oswald 500 caps, 0.6875rem, tracking 0.1em, line-height 1.2, `ink-3`): the strength (must, should), column headers, field labels, zone ticks, stage cells (tracking 0.08em) and chips.
- **Code** (JetBrains Mono, 0.8125rem; 0.75rem for ids, digests and examples): commands, paths, branch, revision hashes. Inside running text it is 0.875em on a chip: `card` ground, 1px `rule` border, square, 0.05em by 0.32em padding, no wrap. Code that already sits in a frame (the copy command, path chips, the header's branch, hashes) is `bare`. Server text marks code with backticks and the page sets it as a chip.

### Named Rules
**The Caps Are Oswald Rule.** Anything set in capitals is Oswald and tracked. Vollkorn is never set in caps, and Oswald never sets a sentence.

**The Mono Is Literal Rule.** Mono is only for text a terminal or Git would accept: commands, paths, ids, hashes, the rulebook file name. Any such text in a sentence is wrapped in `<code>`.

## Layout

The page is a desk with one sheet on it. The sheet is centred at a maximum of 84rem. From 1024px the desk has a 32px margin and the sheet a 24px margin, which holds the zone ticks: six columns numbered 1 to 6 along the top and bottom and four rows lettered A to D down the sides, each tick a label cell separated by a `rule` hairline. The inner frame is a 1px `frame` border. Below 1024px the ticks and inner border go and the sheet fills the viewport, still bounded by the outer frame edges.

Inside the sheet, from the top: the header, the pending band, the To fix list (or one healthy line), then the body, then the foot. Every band and the body share one gutter: 16px, 24px from 640px, and 40px from 1024px, so the wordmark, the To fix rule, the mission and the principles start on one edge.

The body is one column: the mission, the principles, then Retired and the Changelog, 48px apart. A principle line is a grid from 640px: number (2.5rem), statement (fluid), tally (11rem, right-aligned), chevron (1rem), 16px apart, on one baseline; below 640px the tally drops under the statement and the chevron stays on the first line. While folded it lists its rules' numbers under the statement (Rules H1 · H3). Opened, its rules sit indented to the statement's edge. Rules that serve no principle are one more line at the end, numbered with a dash. Retired and the Changelog fold to one `frame`-ruled line, the head with a one-line summary and a chevron. The mission never folds.

The header is a grid of three cells with 1px `rule` gaps from 640px (wordmark, location, mode and Share), stacked below it.

A requirement line is number (2.5rem), statement (fluid), strength (4rem, right-aligned, from 640px) and chevron (1rem), 12px apart; below 640px the strength joins the line under the statement. A change line is date (6.5rem), subject, author and short hash, chevron from 640px; below that, subject and chevron with the rest in the opened line.

Breakpoints are Tailwind's: 640px (`sm`) and 1024px (`lg`). The page is checked at 320, 390, 768 and 1024px.

The page's HTML, CSS and JavaScript stay under 600 KiB and its fonts under 200 KiB, all served by `wh` itself.

## Elevation & Depth

There is no elevation. The system uses no `box-shadow` and no blur. Depth is the desk, the sheet and the frame: the desk is darker than the sheet, the frame is a drawn 1px line, and inset content (commands, code, the commit preview) sits on `card`. Something that opens, such as a requirement's detail, hangs off a 1px `frame` rail on its left, never lifted.

### Named Rules
**The Drawn Not Lifted Rule.** A surface that needs separating gets a hairline or the frame, never a shadow. A shadow on the sheet is a defect.

## Shapes

Every corner is square: `--radius` and Tailwind's `radius-sm` to `radius-xl` are all 0, and the shadcn primitives carry `rounded-none`. Borders are 1px: `rule` inside the sheet, `frame` for the frame, the detail rail, strong chips and the selected option. The only 2px strokes are the focus outline, the active tab underline, the insertion underline and the To fix rule. The recurring geometries are the square stage cell (0.55rem, 1px border, filled `primary` when the rule runs there) and the delta triangle (a 16 by 14 outline with miter joins, 1.4px stroke).

The Whetstone stone is the only illustrated mark: an isometric stone in three oranges (`stone-top`, `stone-left`, `stone-right`) on an ink base, at 28px in the header.

## Components

Restyled shadcn primitives with Radix behaviour: square, hairline, Oswald on anything that is a control.

### Buttons
- **Shape:** square (0px), Oswald 500 caps at 0.8125rem, tracking 0.08em; 36px default, 32px small.
- **Primary:** `primary` fill with ink text (`primary-foreground`); one per context: Accept, Add rule, Commit to the rulebook, Save draft.
- **Hover / Focus:** colour transitions only, 150ms; primary darkens to `primary-hover`. Focus is a 2px `ring` outline offset 2px.
- **Outline:** 1px `frame` border on the sheet, hover `muted`. Used for Withdraw, Make it a soft rule, Make it a hard rule, Show all.
- **Ghost:** no border, hover `muted`; Review, Cancel, Close, Edit mission, the TSV download.
- **Destructive:** a 1px `struck` outline with `struck` text and a `wash` hover, never a filled red: Retire this rule, Discard these changes.

### Chips
- **Style:** Oswald caps at 0.6875rem, 20px tall, 6px padding, transparent ground. Strong chips (the check kind, "Fails gate") have a `frame` border and ink text; quiet chips (the sweep class: Discuss, Ask first, Fix PR) have a `rule` border and `ink-2` text.
- **Badge:** the mode badge (Editing or Read-only) is a 24px Oswald label in a 1px `frame` box with a tooltip saying how to get an editing tab; Share / Import beside it is the same height in a `rule` box.

### Inputs / Fields
- **Style:** 1px `input` border, square, sheet ground (`input` at 30% in dark), Vollkorn; mono at 0.8125rem for commands, queries and globs.
- **Focus:** the border turns `ring` and a 2px `ring` outline sits flush (offset 0).
- **Options:** strength options are bordered boxes (`rule`, `frame` when checked); the check kind is a segmented toggle group of Oswald caps whose selected item inverts to ink fill with sheet text.
- **Disabled:** 50% opacity.

### Navigation
There is no navigation chrome beyond the Share / Import link. The header's last cell holds the mode badge with Share / Import beside it. The foot holds the Ids switch (a square 32 by 18px track, `primary` when on) and a three-way theme toggle (system, light, dark) of 28px square icon items. A skip link goes to the rulebook.

### Header
Three cells on a `rule` ground with 1px gaps: the wordmark; the project in Oswald 500, the branch and revision in mono, and Changed <date> by <author> in `ink-3`; the mode badge and Share / Import.

### To Fix
What stops the rules being enforced, as a list behind a 2px `primary` left rule: a To fix head with the count in Oswald `primary`, then one line per problem, its `primary` icon, the sentence, any rule numbers it names as links, and How to fix at the line's right end, which opens the exact command and the places it means. With nothing to fix it is one healthy line.

### Principle Line
Folded: number, Δ if drafted, statement, the tally and a chevron. The tally counts proofs as `wh` reported them and blends nothing: only Proven counts, and failing rules are named beside it in `primary`. Opened, the number turns `primary` and the rules that serve it follow; in an editing tab, Reword and Retire sit under them. A principle no rule serves shows what could serve it and Write a rule for it.

### Requirement Row
Collapsed, one line: number, Δ if drafted, statement with its proof and how and where it is checked under it, the strength and a chevron; hover is `card` at 70%. Opened, the fields hang off a `frame` rail aligned to the statement: Why, Checked by (with a copyable command), Applies to, Runs at, When broken, Examples, each as an Oswald label in an 8.5rem column beside its value; Source, History, the id and digest and the terminal commands fold under one line. Serves appears only in an editing tab, as the picker that moves the rule.

### Inline Editing
Every value on the sheet is edited where it stands, in its own type: the mission, a principle, a rule's statement, Why, command, paths and language are `contenteditable` (plaintext only) on the element that shows them. A dotted `ink-3` underline appears on hover. Focused, nothing frames it: it is writing on the page, with the orange caret and the same faint dotted underline under the text so focus stays visible. Enter (or leaving the field) writes a draft, Shift+Enter breaks a line where a value allows it, Escape restores. Choices (check type, sweep class, priority, strength) are toggle groups in place, and each change writes a draft. A check that cannot run here is refused in an inline alert with "Save it anyway, unvalidated". New things (a rule from Add rule, the first mission, a retirement reason) still use fields, because there is no value to edit yet.

### Redline
A drafted change is redlined: a 2px `primary` underline 5px under each line of the changed text (`text-decoration`, so it follows the words, not the box). It comes up over 420ms (colour from transparent, offset from 9px to 5px, expo out) when the draft lands, and leaves when the change is accepted or withdrawn. Fields come from the pending diff, so only what changed is marked.

### Stage Cells
Three fixed cells, always in the order commit, push, CI, each a 0.55rem square before an Oswald caps label. Filled `primary` with an ink label where the rule runs; an empty outline with an `ink-3` label where it does not. Cells never move or disappear, so columns of rows read like a timetable.

### Delta Mark and Numbering
The Δ is the revision mark. Orange, it marks a drafted rule, principle or mission and leads the pending band.

Requirement numbers are per-strength ordinals for the revision on screen: H1 to Hn for hard rules, S1 to Sn for soft rules. They are not ids and shift when rules are added or retired; the rule id is the identity and appears with the Ids switch.

### Pending Band
Shown only when the rulebook file differs from its last commit: a `wash` band under a `frame` rule with a Δ, the count in Oswald caps beside the mono file name, an italic summary, and Review, Withdraw and Accept. Review opens the field diff beside the commit message accepting would write.

### Diff
Before and after per field in a table: old values struck through in `struck` on `ink-3` text, new values underlined 2px in `primary` with a 3px offset. The action label (Added, Changed, Retired) is a `struck` label.

### Share and Import
The `#share` view keeps the header, drops the pending band and the To fix list (accepting belongs to the rulebook; an import's result links back with Review and accept), and swaps the body. It also inverts the theme (dark becomes light and light becomes dark) for as long as it is open, so leaving the rulebook is unmistakable; the stored theme choice is unchanged. On the view the Share / Import link reads Rulebook, the page it returns to. The view's head "Share and import rules" uses the section heading style. The view is one band: the head with an italic line, then the two sides as a framed pair of equal cells (one column below 640px), each an Oswald title over one line saying what it does; the active cell carries a 4px `primary` top rule. Share lives at `#share` and Import at `#import`, and choosing a side updates the address.

**Share** is two columns from 1024px: the list, and a sticky 20rem transmittal block; below 1024px the block follows the list. A list row is a checkbox (square, 1rem, `frame` border, ink fill when checked), the statement in Statement type, the check-kind chip, and under them one `ink-2` line in 0.875rem naming what the rule needs, with paths and file names as code. The portability label is a quiet chip: Portable, Scoped, Needs tools, Brings files, Stays here. A chosen rule opens a hairline-indented block under it with Keep its paths and the suggested files as checkboxes. A rule that stays has a disabled checkbox, `ink-3` statement and its reason in place of the needs line. The filter is two toggle groups above the list. The transmittal block has a 1px `frame` border, hairline-separated rows of a label over a value (rules, principles, files), the name and version fields, and Export pack, the view's one primary button.

**Import** starts as a dashed-free upload field: a 1px `frame` box with an Oswald Choose a pack file button and one line saying nothing runs yet. The review opens with a title-block strip for the pack (name, version, source, digest), then rows as in Share with a status chip in place of the portability label. A status chip is quiet, except Needs consent and File differs, which are strong, because they ask for a decision. Command text sits in a `card` inset, wrapped. Each file is a row with its path and size that discloses its text in a `card` inset. Consent is a framed block under the list: one unticked checkbox sentence, then the primary button. The primary's label says what it will do: Import 12 drafts, or Import 4 drafts without commands. The result is the same rows as sentences in a framed block, and any git commands are Command components.

**Pack text is literal.** Statements, commands and file text from a pack render as plain text. Nothing is interpreted, and `Prose` is not used on them.

### Command
A copyable command: mono text on `card` inside a 1px `rule` border, with a copy button behind a `rule` divider that swaps to a check for 1.4s. Every action on the sheet has one beside it, with the text the envelope gives; the page never builds a command.

### Proof Mark
A rule's proof as `wh` computed it, a chip in Oswald caps beside the rule: **Proven** is a strong chip (`frame` border, ink text) with a check; **Failing** is `struck` text and border; **No evidence** and **Not run** are quiet chips with a dashed `rule` border; **Unknown** is a quiet chip with a solid `rule` border. Nothing on the sheet is green, and only Proven carries the strong border. An opened row lists each example with Must flag or Must pass, then held or did not hold with what the enforcer said and where, the example's text inset on `card`.

### Motion
Anime.js, one grammar: lines draw, then text follows, ease `outExpo`. The frame plots edge by edge (scale 0 to 1, 520ms, the bottom and right edges 180ms later), and the zone ticks drift now and then. The gate pass is the focal moment: opening a rule runs a 1px `primary` line under its stage cells, commit to push to CI (520ms, quad in-out), filling each gate the rule runs at as the line reaches it, then fades the line (360ms). It says where the rule bites. A changed notice flashes `wash` to transparent over 1.2s. Every element is visible before its animation runs, and under `prefers-reduced-motion` no animation runs, CSS animations and transitions drop to 0.01ms, and the stage cells and redline simply appear.

## Do's and Don'ts

### Do:
- **Do** keep every radius at 0 and every rule at 1px; reserve 2px for focus, the active tab and the insertion underline.
- **Do** put new controls and labels in Oswald caps at the label or button size, and prose in Vollkorn.
- **Do** spend orange only within the Orange Budget Rule, and keep one solid orange fill per view.
- **Do** mark anything uncommitted with the Δ, redline the changed text, and number requirements per group (H1, S1) from the rules on screen.
- **Do** edit values where they stand; never swap a value for a form to change it.
- **Do** show where a rule runs with the three fixed stage cells, filled or empty, never by hiding a cell.
- **Do** separate surfaces with `rule` hairlines and the `frame`, and inset literal text on `card`.
- **Do** animate by drawing a line first and letting text follow, 240 to 520ms, `outExpo`, and skip it under reduced motion.

### Don't:
- **Don't** add a sidebar, stat cards, a health score or a data grid; the page is one sheet.
- **Don't** use `box-shadow`, blur or rounded cards.
- **Don't** fill a destructive button; it is a `struck` outline.
- **Don't** set Vollkorn in caps, or use mono for anything a terminal would not accept.
- **Don't** treat requirement numbers as identities; link and refer to rules by id.
- **Don't** delete a retired rule from view; it stays collapsed at the end of the rulebook with its reason, its id struck through.
