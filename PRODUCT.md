# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

A Rust binary (`wh`) serves the dashboard from files embedded at build
time. The page is built from `web/` (Vite, React, TypeScript, Tailwind and
shadcn components, Oswald and Vollkorn self-hosted, Anime.js) into
`assets/dashboard/`, and that build is committed so no gate and no
`cargo install` needs Node. The server sends nothing else, and the CSP
allows only its own origin: no third-party request, font or script.

## What Whetstone is

The top of [README.md](README.md) states the product, and
[planning/direction.md](planning/direction.md) holds the fixed decisions.
The dashboard has to carry four facts from them:

- The rulebook is one committed file, `whetstone/rulebook.json`. It holds
  the purpose, the campaigns under it, the principles (each may name a
  category, its owner and what it yields to) and the rules.
- Each rule has one strength (must blocks, tolerate blocks only a rise
  above its count, should reports), one validation (a mechanical enforcer,
  or a rubric a host judges, which never passes and never blocks) and its
  sweep fields. It may also name the principle and the campaign it serves.
  (Owner, 2026-12-04: purpose, campaigns, categories, tolerate and soft
  validation; see [direction](planning/direction.md).)
- A revision is a commit, and the changelog is the file's Git history.
- Agents and hosts read the same file. Next to it they read `findings.json`
  (fingerprint, subjectDigest, class, priority, title, responsibility,
  principle, unsure, fix, and since 2026-12-04 campaign, category, owner,
  count and tolerated) and the JSON envelope. The dashboard is the
  person's view of the same file.

What makes it different:
- Only a mechanical pass passes a must rule.
- Unknown, stale, skipped or unavailable evidence is never reported as
  success.
- Every rule carries its rationale, and every flag names the rule
  responsible and how to recheck it.
- A rule changes only by an edit a person commits.

## Users and job

Primary user: a software engineer or small engineering team lead who lives in
the terminal and an editor, and opens `wh dash` in a browser tab beside them.
They are also the accountable project owner. In under a minute they want to
know:
- what the rules are and why each exists;
- which drafts are waiting to be accepted;
- what changed in the rulebook, when and by whom.

The terminal is the primary surface ([CLI first](planning/direction.md#cli-first)):
every fact on the page is a field of the envelope `wh` prints, and every
action on it is a `wh change` request. Coding agents read the same file
through `--json`; the dashboard is the person's view of the same envelope.
The dashboard is not a task tracker, a fleet console or a CI replacement.

## Surfaces

The dashboard is one page, `wh dash`, built around one job: a person
reviewing or editing the rulebook understands what they are looking at
within five seconds. The same sheet has one more view, Share and import, reached
from the header, with two equal sides: Share at `#share` and Import at
`#import`. It stays reachable during Setup, opening on Import, because a new
repository is where rules arrive.

1. **Header** (one line): project, branch, the rulebook's revision, the
   last change and its author, a mode badge (Editing or Read-only, with how
   to get edit access), and Share / Import.
2. **Pending changes** (only when the working tree's rulebook differs from
   its last commit): the count, a field-level before and after per entry,
   the principle links the drafts add, remove or re-aim and the gaps they
   open, the commit message accepting would use, Accept (commits the file
   and only it) and Withdraw (restores it), each beside its `wh` command.
3. **To fix** (one line per problem): gates not installed, the file
   unreadable, rules that read nothing, source files no rule reads,
   principles no rule serves and rules that serve none, and must rules their
   examples do not prove; each with the exact command that fixes it and
   links to the records it names. One healthy line when nothing is wrong,
   and nothing at all before there is a rulebook.
4. **The rulebook**: the purpose as a sentence, its campaigns as lines under
   it (each with what serves it and, when measured, its rules' counts
   against their targets), then the principles, each
   one line with how many of the rules serving it `wh` last reported
   proven (1/1 proven), and how many fail, with its category and owner on
   the same line (2026-12-04: categories are lines in this list, not new
   sections). No principle's score is blended
   from anything else. While the rulebook holds none, one button adopts the
   starting set the packs offer. Opening a principle shows the rules that
   serve it, numbered H1, S1 and so on; in an editing tab it can be reworded
   or retired there. Rules that serve no principle are one more line at the
   end. Strict mode is a switch under the principles. A principle no rule
   serves says what kind of rule could serve it, and has a button that
   opens Add rule with Serves and the enforcer set from its pack's hint. A
   rule's line says the rule, its proof, how it is checked, where it runs
   and its strength (a tolerate rule with its count; a rubric rule as
   judged by the host, never proven). Opened, it shows the rationale, the exact command, the
   paths and exclusions, the mode and batching, the examples with what each
   expects and what the enforcer said, and, folded under one line, the
   source, the rule's own history and its terminal commands. In an editing
   tab it also shows Serves, a picker of the rulebook's principles. Every
   value is edited where it stands, and each edit writes a draft. Retired
   rules and the Changelog each fold to one line at the end.
5. **Add rule**, with four tabs:
   - Suggested: the starters detected for the repository, and principles
     from the loaded packs (suggestions only: principles are not enforced,
     and a rule can serve one);
   - Write one: a blank rule form with the same Serves picker, a flag and a
     pass example, and Run the examples, which shows each example's outcome
     and the command that writes the rule;
   - From a template: a template's parameters, its rule previewed and
     proven, then drafted as a soft rule;
   - From your guidelines: pasted guidance compiled into probed drafts.
6. **Changelog**: every commit that touched the rulebook, newest first,
   with a summary computed by diffing successive versions and the
   field-level diff on demand; TSV export of the decision trail.
7. **Setup**: only before a mission and a rule are committed, a short
   guided page (mission, rules, gates) that ends in one commit.
8. **Share and import** (`#share`, `#import`), with two equal sides. The header stays, the pending
   and health bands step aside (an import links back to accept), the body swaps, and the theme
   inverts while the view is open.
   - Share: the accepted rules grouped as on the rulebook, each with a
     checkbox and a line on what it needs (a principle, files, tools,
     paths), from `GET /api/pack/plan`. A filter by strength and by enforcer,
     and Select shown. A chosen rule with paths offers Keep its paths; one
     whose scripts mention other files offers those files. Beside the list
     a running summary says what the pack holds, with the name and version,
     and Download pack. A rule that cannot leave (one derived from the
     mission, or one running a file that cannot travel) is shown disabled
     with the reason. This tab works read-only, because nothing is written.
   - Import: an upload, then the review, then consent, then the result.
     The review lists every principle, every rule with its exact command,
     every file with its text to read, and a status for each: Ready, Needs
     consent, Needs a path mapping, Already held, File differs, Won't work
     here. Rows are chosen with checkboxes, and a suggested mapping is one
     click. Nothing has run at this point. Consent is one unticked checkbox
     that says how many commands will run and how many files will be
     written. Without it the import still drafts the principles and queries.
     The result lists what was drafted, what fails today and what was left
     out, then the pending band takes over for Accept and Withdraw. When
     imported files must be committed first, the page shows the exact
     commands to copy: this is the one terminal step, because accepting
     commits the rulebook and only it. A read-only tab says how to open an
     editing one.

## Durable constraints

- Honest states: missing, unknown, stale and not-run are explicit and never
  green. Read-only inspection is not success.
- No blended health score, no gamification, no tracker or fleet-console
  behaviour.
- A pack is untrusted text. Everything from it renders as text, nothing from
  it runs before consent, and the browser never sends a path or a URL for a
  pack: export is a download and import an upload.
- Keyboard navigation, focus management, live-region feedback, safe rendering
  of user content, and widths of 320, 390, 768 and 1024 px.
- The page's HTML, CSS and JavaScript stay under 600 KiB and its fonts
  under 200 KiB, all served by `wh` itself.
- CLI and dashboard read the same typed projections; the UI invents no state.
- The dashboard never computes state, holds logic of its own, or offers an
  action without a `wh` command behind it; it shows that command, as the
  envelope gives it, beside the action.
- Proof is `wh`'s: only `proven` reads as good, and `failing`,
  `no_evidence`, `unknown` and `not_run` each read differently and never
  as a pass.
- The five public commands (`wh init`, `dash`, `change`, `check`, `explain`) support the
  UI and may be progressively disclosed; they are not the human information
  architecture.

## Terminology

Purpose (formerly mission), campaign, category, principle (a catalogue
principle or the owner's own), rule (one strength must/should/tolerate and
one validation: a mechanical enforcer or a rubric), rulebook, draft (an
uncommitted edit to the rulebook), accepted (committed), retired, check,
finding, sweep, owner. A rule pack is the file; sharing rules is the act.

## Brand commitments

Owner-pinned 2026-09-14 and extended 2026-10-19: the Whetstone logo (a flat
isometric orange stone on a black base; the wordmark set wide and tracked
in caps, WHET in ink and STONE in orange). Core colours are black and orange
#e66c3a; light mode is white and orange. Oswald sets titles, labels, buttons
and numbers; Vollkorn sets body text; JetBrains Mono sets code, and any
command or path in a sentence is wrapped as code. Components are shadcn's, restyled to
the visual world; motion is Anime.js. The visual world chosen on 2026-10-19
is The Standards Sheet, recorded in DESIGN.md.
