# Direction: rules as files

Decided by the owner on 2026-10-19. This file records the direction and the
fixed decisions. [README.md](../README.md) states the product and how to use
it, and the document map at the top of [AGENTS.md](../AGENTS.md) says where
everything else is. This file is not a backlog: tasks, order and acceptance
live in the project's tracker.

## Goal

Ensure your team and their agents make decisions as you would — without
you in the room. A team that delegates work to people and to coding agents
needs the owner's rules, and the reasons and trade-offs behind them, to
hold whoever or whatever writes the code. Prose in `AGENTS.md` is read but
never enforced; a linter is enforced but gives no reason and nothing an
agent can act on. Whetstone is the piece between them: enforced rules, each
with a rationale and a chain up to the principles and purpose it serves,
the judgement no tool can check handed to whoever changes the code, and an
agent protocol any host can consume. The solution has to be, in priority
order, simple, customisable, versatile, strong and scalable.

## The plan

1. **Write the rulebook once.** `wh init` drafts the purpose, the principles
   the owner picks from the catalogue (or writes) and the starter rules the
   repository can hold into `whetstone/rulebook.json`. The owner commits it
   with `wh change --accept`.
2. **Enforce every rule mechanically.** Each rule has one strength and one
   validation:
   - `must` blocks the gate; `tolerate` blocks only a rise above the count
     of breaks it holds; `should` reports, never blocks, and becomes a
     sweep finding;
   - hard validation is one enforcer: `ast` (a tree-sitter query), `lint`
     (a linter and the code it reports), `formatter`, `test` or `validator`
     (a command); soft validation is a rubric a host judges, which never
     passes and never blocks in Whetstone.
3. **Gate where every tool passes.** Every tool commits and pushes through
   Git, so the gates sit there:
   - pre-commit: `wh check --staged`, AST and script rules on the staged
     index;
   - pre-push: `wh check` for the commits being pushed;
   - CI: the required status `whetstone/policy`, `wh check --ci --base`,
     which reads only the committed rulebook.
4. **Give findings to whatever works them.** `wh check --sweep` runs the
   rules below must and prints `findings.json`. A host decides what to do
   with each finding, within what the rule's `agents_may` allows.

## Fixed decisions

### Public surface
Five commands: `wh init`, `wh dash`, `wh change`, `wh check`, `wh explain`.
The one hidden command is `wh act`, the runner the reusable GitHub Action
calls. New behaviour goes into these five, never into new top-level
commands. Bare `wh` is read-only: the rulebook map where there is one
(see CLI first), orientation elsewhere; `--json` is the agent interface.

### CLI first
Decided by the owner on 2026-11-30. Every capability is a field of the
envelope or a `wh change`, `wh check`, `wh explain` or `wh init` request,
and is usable in a terminal alone. The dashboard renders the typed
projection directly and writes only through `wh change`; nothing is
reachable only from the dashboard.
In a repository with a rulebook, bare `wh` prints the rulebook map (the
purpose, the campaigns, the principles by category and the rules that serve them, each rule's proof,
health and pending drafts), still read-only. Share and import, the
catalogues, `wh act` and `wh dash --export` are frozen: maintained, with no
new features (one exception, decided 2026-12-28: a pack carries script
files only by opt-in; see The evidence loop).
- Decided by the owner on 2026-12-04, for the rulebook hierarchy: every new
  field (purpose, campaigns, a principle's category and what it yields to,
  the tolerate strength and its count, a rule's rubric) is written with a
  plain `wh change` flag, carried in the envelope's `data.current` and
  printed in the map. The brief an agent asks for before it changes files
  is `wh explain --for <paths>`, not a new command.
- Recorded 2026-12-07, within the decisions above: the decision brief is
  selective. `wh explain --for <paths>` (or `--base <ref>`, the paths
  changed since it) briefs the rules that cover the paths, the principles
  those rules serve with their rationale, every trade-off (`yields_to`)
  with at least one end among them, and the active campaigns they serve or
  that a covering rule measures; a path no rule reads gets the purpose and
  at most seven principle statements. Adding to the rulebook what nothing in
  scope leads to does not change a brief. `--format markdown` prints the
  same view as deterministic Markdown. A check that passes while a rubric
  covers the change ends with one `Judgement owed` line naming the brief
  command; the scaffolded CI writes the brief to a pull request's job
  summary only when a rubric or a trade-off applies. There is no pull
  request comment and no `::notice` annotation for it, and no `--detail`
  flag on the brief. `wh change --from-diff` names the rules that already
  read a correction's files, and `--append-criterion N` anchors a rubric's
  criterion with the changed lines and the reviewer's reason.
- Decided by the owner on 2026-12-04, for the dashboard surface:
  interactive `wh dash` (and `wh init` guided setup) is a Rust TUI
  (`ratatui`) reading `src/projection/page.rs` directly and writing only
  through `CommandService` (`wh change`), so schema parity is checked at
  compile time and `wh` needs no Node toolchain or local HTTP server. The
  React SPA, custom HTTP/CSRF server and `impeccable` web workflow are
  removed; `wh dash --export <dir>` stays as a pure-Rust, zero-JS static
  HTML page for readers without `wh` installed.

### The rulebook is the store
`whetstone/rulebook.json` (`whetstone.rulebook.v1`) holds the purpose, the
campaigns, the principles (with their categories) and the rules; retired
entries are listed with their reasons. Whetstone keeps no other store; a
tolerated count lives on its rule.
- Decided by the owner on 2026-12-04, as the default the amendment's
  review confirms: the schema id stays `whetstone.rulebook.v1`. Fields are
  added, and `mission` is read as another name for `purpose`; the writer
  writes `purpose`, so a rulebook that says `mission` is rewritten on its
  next accepted change. A binary older than v0.20.0 refuses a rulebook that
  uses a new field or says `purpose`.
- A revision is the commit that last touched the file.
- A rule's digest is the sha256 of its canonical JSON.
- The decision log is the file's Git history (`wh dash --trail`, the
  dashboard's Changelog).
- A draft is an uncommitted edit; accepting is `wh change --accept`, which
  commits the file and only it; withdrawing restores its last commit.
- Team sync is Git, and a rule change on a team is a pull request.

### The top of the rulebook
Decided by the owner on 2026-12-04. The shape is purpose, campaigns,
principles (in categories), rules, validation (hard or soft).
- The mission is renamed the purpose: a statement a person reads, saying
  where the work is headed, with its reason.
- Campaigns sit under the purpose: fixed, tangible targets, several at
  once, which need not end. Each has an id, a statement, a why, a status
  (active or retired) and, optionally, the rules it is measured by with a
  target count. A principle or a rule may name the campaign it serves. An
  active campaign nothing serves or measures is a gap `wh check`, `wh dash` and
  `wh explain` report, never a verdict. A measured campaign reads its
  rules' tolerated counts; Whetstone keeps no other number.

### Rules
- One strength: `must`, `should` or `tolerate` (decided by the owner on
  2026-12-04). A tolerate rule arrives on code that already breaks it and
  carries its tolerated count. Over the tree it fails when the count of
  breaks its enforcer finds is above the tolerated one, so a change that
  adds a break fails and one that holds or lowers the count passes.
  Lowering the count is an ordinary rulebook change; `wh change` refuses to
  raise it, and at zero the rule is written as must. A sweep files one
  finding for a tolerate rule, with the count and its sites. Pre-commit
  leaves it to pre-push and CI, which count the whole tree.
- One validation: hard (one mechanical enforcer: `ast`, `lint`,
  `formatter`, `test`, `validator`) or soft (a rubric, written in the
  enforcer's place as `kind: rubric`; see Soft validation).
- Optional `paths` scope the rule and `exclude` takes paths out of it in
  every mode; a rule without `exclude` leaves out `**/generated/**`.
- `mode`: `tree` (absent) checks every file in scope; `change` checks only
  a change against a base, and a sweep counts its flags without filing them.
- `batch` (`by-file`, `by-crate`) groups a sweep's flags into one finding
  per file or crate.
- What agents may do with a rule's flags, and how a sweep files them:
  `agents_may` (`discuss`, `confirm_first`, `draft_pr`, `merge`; absent is
  discuss), `edit_budget` (`flagged_lines_only`, `same_file_mechanical`,
  `delete_symbol`, `cross_file`; absent is `flagged_lines_only`),
  `sweep_priority` (0 most urgent to 4; default 2) and `sweep_unsure` (paths
  or a pattern, with a reason). Four classes, narrowest first: discuss (an
  agent posts the flag and asks, and never fixes it), confirm_first (it fixes
  it once a person approves the plan), draft_pr (it opens the fix as a draft
  pull request) and merge (decided by the owner on 2026-12-04: it opens the
  fix and hands it to the host's merge gate with no person, when the host's
  own guards pass). Decided by the owner on 2026-12-10: `edit_budget` says how
  far an agent's fix may edit, narrowest first, so automated upkeep hosts can
  enforce rule-scoped diff budgets without hardcoding rule ids. Decided by the
  owner on 2026-12-10: `sweep` is renamed `agents_may` and `sweep_scope` is
  renamed `edit_budget`, because the field says what an agent may do with a
  rule's flags; a file that says the old names still reads, and the writer
  writes the new names on the next change. Whetstone only carries
  `agents_may` and `edit_budget` on the rule and on each finding (`class`,
  `sweepScope`); guard enforcement, custom fixer commands, and
  consequence/risk-tier policy stay in the host. A rubric rule cannot take
  `merge` or an `edit_budget`, nor can a rule its examples do not prove take
  `merge`, and a sweep files a merge rule as draft_pr while its proof has
  lapsed. Only a person widens `agents_may` or `edit_budget`; an agent may
  keep or narrow either. A host reads a class it does not know as discuss.
- Unknown, stale, skipped or unavailable evidence is never a pass, and a
  check where no must rule ran is not green.

### Principles
No tool checks a principle, and a model never judges one. What is enforced
is the chain: every held principle is served by at least one rule (the
rule's source names it), and every rule serves a principle. When the chain
holds, the gates enforce the principles through the rules.
- `wh check`, `wh dash` and `wh explain <principle id>` report the gaps; a
  gap never changes a check's verdict and never enters `findings.json`.
- A principle that rules serve cannot be retired until they serve another.
- The optional `require_served` field (strict mode) makes
  `wh change --accept` refuse a rulebook with a gap.
- Principles carry no strength, priority or metric. Decided by the owner
  on 2026-12-04: a principle may carry a category (a tag, not a level of
  the tree; the rulebook lists each category with optional owners — ordered
  opaque handles a host resolves, any one of whom may answer) and the
  principles it yields to, each with a reason. A conflict between two
  principles is read there, not in the purpose; a yields-to cycle is refused,
  naming both ids. A finding carries its principle's category and that
  category's owners (with singular `owner` kept as the first for compatibility).
- Decided by the owner on 2026-11-30, after a trial that decomposed a
  fuzzy principle into narrow proven rules: what no checker covers stays in
  the principle's text and each rule's rationale, never in a field that
  could read as enforced; a principle no rule serves keeps its Health
  warning (there is no review-only status); and a rule may serve more than
  one principle (not built yet; today the rule's source names one).
  The soft-validation ruling below reverses the first part of this one for
  a rubric; the rest stands. Decided as a default on 2026-12-04, to be
  confirmed in review: a rule serving more than one principle stays out of
  the rulebook-hierarchy work.

### Soft validation
Decided by the owner on 2026-12-04, reversing the removal of judgment
enforcers and the 2026-11-30 ruling that what no checker covers never sits
in a field. A rule may carry a rubric in place of an enforcer: a scope
(what of a change it judges) and three to seven criteria (fewer once some
have graduated into hard rules; see The evidence loop), each one question
answered yes, no or unsure, with pass and flag examples in the example
shape and when to answer unsure. The guards:
- a rubric rule never passes and never blocks in Whetstone: `wh check`
  (including `--ci --base` and `--sweep --json`) lists it, in scope, as
  needing judgement and hands the rubric out in its JSON (`data.judgement`,
  with `rule_digest`, criteria, matched paths, and active `yields_to`
  trade-offs) while `wh explain --base <ref> --json` emits structured rubric
  definitions (`data.rubrics`, carrying `rule_digest`, criteria, matched paths,
  and `yields_to`) alongside briefed `data.principles` (`yields_to` /
  `yielded_by`) for host pre-land diff checks. Mechanical `findings.json` stays
  pure and the check's verdict and exit code are the same with or without
  rubrics;
- a rubric rule is `should`, never `must`, and never `tolerate`, because
  Whetstone keeps no verdict to count;
- its proof is never proven: its state is `judged_by_host`;
- Whetstone calls no model and keeps no verdict: the host judges and holds
  the record;
- a rubric is for what is left after a principle has been split into
  narrow proven rules, never a substitute for splitting it.

### The evidence loop
Decided by the owner on 2026-12-28. The gates hold a rule; these decisions
hold the rulebook, so a rule is proven, decided, tightened or retired on
evidence and the rulebook can shrink as well as grow. Nothing here adds a
command, a store or a model call, and nothing is promoted or retired
automatically: Whetstone names what is owed and a person decides.
- **A must rule needs proof.** A check never seen to fail proves nothing, so
  a must rule carries at least one flag example and one pass example that
  its enforcer can run; prose for a reader does not count. `wh change`
  refuses to write or accept a new one without them, and `wh check --ci`
  fails on one. A starter or built-in pack rule whose examples no enforcer
  can run is drafted with a dated allowance. An existing rulebook adopts
  this by a dated allowance (`proof_allowance`: a date and a reason) that
  one `wh change` request sets on every unproven must rule; a rule whose
  allowance has passed fails the check. Default, to confirm in review:
  adoption is by dated allowance, never by an immediate failure with no way
  through.
- **Every non-blocking rule has a decision date.** A should or tolerate
  rule is a trial. It carries `review_by`; a new one gets the rulebook's
  period (`defaults.review_days`) from the day it is written. Default, to
  confirm in review: 30 days. A check names the rules past their date
  (`Decision owed`), with the raw facts and one command for each outcome:
  promote, tighten, extend or retire. A must rule carries no date.
- **Outcomes are read from Git.** Whether a rule's flags were fixed
  (caught), excused (an exclusion, a narrowing edit or an inline
  suppression) or missed (an example a correction added, marked with the
  commit it came from) is read from commits and the rulebook. An exclusion
  may carry a reason and an expiry; an expired one is named and keeps
  excluding. There is still no store, and no blended score: the counts are
  printed side by side and never combined.
- **Tolerated counts only fall.** `wh change` refuses to raise one, as
  before. When a tolerate rule's enforcer finds fewer breaks than the count
  it holds, a check says so and one request lowers the count to what was
  measured, which a command that crashed never gives. A rule that reaches
  zero is written as must; when no example proves it yet, it takes a proof
  allowance of the rulebook's period.
- **A rubric criterion can graduate.** A rubric exists because nobody yet
  knows exactly what the rule requires. When a criterion's anchors share one
  pattern, one `wh change` request moves the criterion into a hard rule that
  those anchors prove, and removes it from the rubric, which records what
  graduated and may then hold fewer than three criteria. When the hard rule
  can take none of the anchors, nothing ties it to the criterion, so only a
  person can make that graduation. A rubric whose last criterion graduates
  is retired. A rubric may carry its last calibration as raw counts;
  Whetstone still calls no model, judges nothing and keeps no verdict.
- **A rule pack carries script files only by opt-in.** `wh change
  --export-pack` leaves out every file a rule's command names unless the
  exporter passes `--with-scripts`, and names the rules it left out.
  Import is unchanged: a pack's commands and files need a person's
  `--allow-commands`. This is the one change the frozen sharing surface
  takes; share and import otherwise stay frozen.
- **Fields are added.** Default, to confirm in review: every field above
  is an addition under `whetstone.rulebook.v1`, and a rulebook that uses
  none of them reads as before. A binary older than the release that adds
  them refuses a rulebook that uses one.

### Findings
The contract does not change shape: fields are added, never changed. One
finding per flag, or per batch for a batched rule (which adds `sites`):
`fingerprint` (sha256 of rule, repository origin and subject, numbered in
source order for repeats), `subjectDigest`, `class`, `priority`, `title`,
`responsibility`, `principle` (the id of the principle the rule serves,
when the rulebook names one) and, where `sweep_unsure` covers the flag,
`unsure` with its reason. Added 2026-12-04: `campaign` (the campaign the
rule or its principle serves), `category`, `owners` (its principle's
category and that category's owners, any one of whom may answer; `owner` is
the first and kept for compatibility) where the rulebook names them,
`count` and `tolerated` on a tolerate rule's one finding, and (added
2026-12-10) `sweepScope` when the rule declares `edit_budget` (omitted when
absent, where `flagged_lines_only` is the default).

### Hosts
A host is anything that acts on the rulebook: Virgil's Messo, a GitHub
Action, an agent session. It consumes the rulebook file, `findings.json` and
the `whetstone.command-response.v1` envelope. Whetstone contains no
host-specific code. Hosts own memory, tasks and the agent; a host that keeps
notes about a rule cites it by its path and commit.

### Team review
Team review uses the platform's own branch protection plus the required
`whetstone/policy` status. Protect `whetstone/rulebook.json` and the CI
workflow with CODEOWNERS. Whetstone keeps no second trust root, activation
state or authority file.

## Removed from direction

These are out of the product and must not come back:

- a record store of any kind, its adapters and its sync commands;
- model calls inside `wh` (questions to a model, reviews it runs) and
  stored judgement receipts or verdicts (a rubric a host judges is allowed;
  see Soft validation);
- the generated verification skill and its app automation;
- memory records and requests for help raised by agents;
- agent-host hook loops (the Git hooks are the loop every tool passes
  through);
- the rule-file scanner and its hidden developer commands;
- the eight-decision onboarding, values and metrics, exceptions, scopes,
  pull-request manifest activation and mandates;
- the React/Vite/Tailwind web dashboard (`web/`, `assets/dashboard/`) and
  local HTTP/CSRF dashboard server (`src/dashboard.rs`,
  `src/dashboard_service.rs`) — interactive `wh dash` is a Rust TUI, and
  `wh dash --export` writes standalone pure-Rust static HTML.

## Evidence that it works

| Measure | Target |
| --- | --- |
| Time to a first committed rulebook | Under five minutes on a clean repo |
| Seeded violations missed | Zero on must rules |
| False flags | Under one per ten commits per rule |
| Consistency across tools | Same verdict on one change whatever agent wrote it |
| Judgment carried (proposed 2026-12-07, awaiting the owner) | On recorded owner corrections made after the rulebook, an agent given the brief makes the owner's decision at least as often as one without it, and on at least four of five |

## Authoritative references

- [skill-cli-boundary.md](skill-cli-boundary.md): what Whetstone owns and
  what hosts own, the gates and the contracts between them.
- [../references/rulebook.schema.json](../references/rulebook.schema.json)
  and
  [../references/command-response-v1.schema.json](../references/command-response-v1.schema.json):
  the file and the envelope.
- [../PRODUCT.md](../PRODUCT.md) and [../DESIGN.md](../DESIGN.md): product
  truth and the dashboard's design.
