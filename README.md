# Whetstone

Whetstone is a repository's rulebook. It sits between an `AGENTS.md` file
(prose an agent may read, and nothing enforces) and a linter (enforced, with
no reason given and nothing an agent can act on). A Whetstone rule is
enforced and carries its rationale, and it comes with an agent protocol:
every command answers in one JSON envelope, and a sweep writes findings any
host can work.

- **The rulebook is a file.** `whetstone/rulebook.json` in the repository
  holds the purpose, the campaigns under it, the chosen principles
  (tagged with a category and its owner) and the rules
  ([schema](references/rulebook.schema.json)). A file written before
  v0.20.0 says `mission`, which still reads as the purpose. A revision is a commit, the
  decision log is Git history, and a rule change is a pull request.
- **Every rule is enforced, most of them mechanically.** A rule has one
  strength and one enforcer. `must` blocks the gate; `should` reports and
  never blocks; `tolerate` holds a count of breaks over the whole tree and
  blocks only when the count rises (the count only falls, and at zero the
  rule becomes `must`). The enforcer is one of `ast` (a tree-sitter query),
  `lint` (a linter code), `formatter`, `test` or `validator` (a command):
  hard validation. A `rubric` (3 to 7 yes/no criteria, each with a pass and
  a flag example) is soft validation: a should rule a host judges, which
  never passes or blocks a check.
- **The gates are Git's and CI's.** Pre-commit checks the staged files,
  pre-push checks what is being pushed, and CI runs the required status
  `whetstone/policy`. Every tool that commits passes through them.
- **Hosts act on findings.** `wh check --sweep` runs the rules below must and
  prints `findings.json`. A host reads it and decides what to do. A host
  can be an agent session, the reusable GitHub Action in this repository,
  or a maintenance controller such as Messo in the Virgil project.
  Whetstone keeps no store and no host-specific code; hosts own memory, tasks
  and the agent.
- **Any agent can follow it.** Wiring writes a short contract into
  `AGENTS.md`: how to check, read the envelope, repair, explain a finding and
  propose a rule. An agent that can run a shell command and read a file needs
  nothing else.
- **Three clean layers over one file.**
  1. **`wh` CLI** — the engine, Git/CI gates, `PageView`, `--json` envelope, deterministic `--format markdown` projection, and `--export` static HTML.
  2. **Portable Whetstone Skill** (`skills/whetstone/SKILL.md`) — the primary conversational authoring, rubric judging, feedback-loop, and audit interface across agent hosts (Claude Code, Codex, Cursor, Antigravity, Gemini CLI).
  3. **`wh dash` (TUI) & `--export` (HTML)** — deterministic human viewers for inspecting the rulebook, reviewing pending diffs, accepting commits, and sharing static pages; interactive TUI form expansion is frozen in favor of CLI + Skill.

## Install

Install the latest release (it also links `wh`):

```bash
curl -fsSL https://raw.githubusercontent.com/angusbezzina/whetstone/main/install.sh | sh
wh --help   # lists init, dash, change, check and explain
```

Or build from source:

```bash
cargo build --release
mkdir -p ~/.local/bin
cp target/release/whetstone ~/.local/bin/whetstone
ln -sf ~/.local/bin/whetstone ~/.local/bin/wh
```

Whetstone needs `git` and nothing else. Releases before v0.13.0 are an
earlier product: if `wh --help` lists commands such as `extract`, `pack` or
`mcp`, an old copy is ahead on your `PATH` (check `which -a wh`).
Building from source overwrites `~/.local/bin/whetstone`, including a copy
the installer put there.

## Five commands

| Command | Purpose |
| --- | --- |
| `wh init` | Inspect the repository, draft the mission, principles and starter rules, and wire the Git hooks and the CI check. |
| `wh dash` | Open the local dashboard: the rulebook, the drafts, and the changelog from Git. |
| `wh change` | Draft an edit to the rulebook, retire a rule, then accept (commit) or withdraw the drafts. |
| `wh check` | Run the rules and return findings, at pre-commit, pre-push, CI or as a sweep; `--fixtures` runs the rules' own examples. |
| `wh explain` | Say why a rule, a finding, a principle, a campaign or the purpose exists: the rule, its enforcer and proof, what it covers, the chain up to the purpose and the commits that accepted it. `wh explain --for <paths>` is the brief for files in hand: every rule that applies to them. |

Bare `wh` is read-only. In a repository with a rulebook it prints the map:
the purpose, the campaigns, each principle with its category and owner and
the rules that serve it and their proof,
the rules that serve none, health with the command that fixes each
problem, and any drafts with the principle links they change; elsewhere it
names the commands. Every command takes `--json` and then
answers with `whetstone.command-response.v1`
([schema](references/command-response-v1.schema.json)): a `state`
(`success`, `violated`, `unknown`, `unavailable`, `needs_input`,
`needs_decision`, `stale` or `conflict`), a summary, evidence, blocking
questions and the permitted next actions. A request with `--json` never
prompts. When standard output is not a terminal (a pipe, a file, an agent's
shell), commands print the envelope even without `--json`. The exit code
follows the state: 0 success, 1 violated, 2 a bad argument, 3 unknown,
4 unavailable, 5 needs a decision (a preview), 6 needs input, 7 stale,
8 conflict.

**For agents and the portable Skill.** An agent needs a shell and nothing else.
For passive compliance in any repository, `wh init --action wire` writes a short
`<= 25`-line contract block into `AGENTS.md`. For full conversational onboarding,
rule/rubric authoring, verbatim hierarchy viewing (`wh dash --format markdown`),
and false-positive/miss feedback loops across Claude Code, Codex, Cursor,
Antigravity, or Gemini CLI, install or copy the portable Skill at
[skills/whetstone/SKILL.md](skills/whetstone/SKILL.md) into your host's skills
directory (for example `~/.agents/skills/whetstone/` or `.claude/skills/whetstone/`).
Agents draft changes with `wh change` and leave accepting to a person (`wh change
--accept` or `wh dash` → `P` → `A`); on a team, that commit goes through a pull request.

## A first rulebook

```bash
wh init                     # guided onboarding in the dashboard
wh init --no-open           # or the same steps and exact commands in the terminal
wh init --json              # the steps, starters and catalogue as JSON
wh init --action agree --mission "What this project exists to do." \
  --principle starting --starter all
wh change --accept --rationale "Adopt the first rulebook."
wh init --action setup      # install the pre-commit and pre-push hooks and the CI workflow
```

`--action agree` drafts the mission, the principles you pick and the
starter rules into `whetstone/rulebook.json`. Principles come from a
principle pack. Two are compiled into `wh`: pstack, Lauren Tan's principles,
and `mattpocock`, the lessons of Matt Pocock's skills in Whetstone's words.
A repository adds its own packs as `whetstone/principles/<name>.json`
([schema](references/principle-pack-v1.schema.json)). Name one with
`--principle <id>` or `--principle <pack>/<id>`, take the ten the packs
offer as a starting point with `--principle starting` (the dashboard ticks
them for you), or write your own with `--custom-principle`; its id is the
statement's first words (`principle.leave-the-campsite-cleaner`), so it is
easy to name with `--serves`. Every picked
principle is a record you can edit or retire like a rule.

Drafts are edits in the working tree; `wh change --accept` commits the
file, and only it. `--action setup` is `--action wire --hooks --ci`; the
hooks run the `wh` on your `PATH` and chain any hook that was there before.
Wiring also writes the agent contract into `AGENTS.md` (between the
`whetstone:agent-contract` start and end markers; text outside them is
yours) and scaffolds `whetstone/checks/` once. Commit what wiring wrote
(`.github/workflows/whetstone.yml`, `AGENTS.md`, `whetstone/checks/`) like
any other change. Every action takes `--dry-run`.

## Changing a rule

Each line below is a separate action, not a sequence to paste:

```bash
wh change --kind rule --record-id rule.no-dbg \
  --content "Source has no dbg! macro." \
  --rationale "Debug output is unfinished work." \
  --strength must --path 'src/**' \
  --ast '((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))' --language rust \
  --flag-example 'fn f() { dbg!(1); }' --flag-path src/lib.rs \
  --pass-example 'fn f() {}' --pass-path src/lib.rs
wh change --kind rule --record-id rule.no-dbg --strength should   # an edit changes only what it names
wh change --retire rule.no-dbg --rationale "Clippy's dbg_macro lint covers it."
wh change --kind purpose --content "What this project exists to do." \
  --rationale "Why it exists."   # the reason is kept beside the purpose
wh change --kind campaign --record-id campaign.no-debug \
  --content "No debug output in the tree." --rationale "It is noise." \
  --measure rule.no-dbg=0     # --status retired ends it
wh change --kind category --record-id security --owner @security-team
wh change --kind principle --record-id principle.safe --category security \
  --campaign campaign.no-debug \
  --yields-to principle.ship --yields-reason "A release outranks polish."
wh change --kind rule --record-id rule.no-dbg --tolerate 12   # tolerate the 12 breaks there are today
wh change --kind rule --record-id rule.names --content "Names say what things do." \
  --rationale "Readers." --strength should --rubric-scope "the diff" \
  --criterion "Is each function name a verb phrase?" --criterion-pass 1='fn load()' --criterion-flag 1='fn data()' \
  --criterion "Is each name free of abbreviations?" --criterion-pass 2=count --criterion-flag 2=cnt \
  --criterion "Does each name match its use?" --criterion-pass 3=total --criterion-flag 3=x
wh change --accept --rationale "Why these edits."   # commit whetstone/rulebook.json
wh change --withdraw        # restore the file's last commit
```

A rule's whole shape has flags, grouped in `wh change --help`: `--strength`;
one enforcer (`--ast` with `--language`, `--lint` with `--code`,
`--formatter`, `--test` or `--validator`); `--path` and `--exclude`
(repeatable; `--exclude none` excludes nothing); `--mode`; `--batch`; the
sweep fields `--sweep-class`, `--sweep-priority` and `--unsure-path` or
`--unsure-matching` with `--unsure-reason`; and the examples,
`--flag-example` and `--pass-example` (text, or `@file`; repeatable), each
with `--flag-path`/`--pass-path` and `--flag-reason`/`--pass-reason`, or
`--flag-fixture`/`--pass-fixture` for a command rule. Given examples
replace the rule's; to append real-world regressions without wiping prior
examples, use `--add-flag-example`, `--add-pass-example`, `--from-diff <ref>
--append-examples`, or `--add-criterion-pass`/`--add-criterion-flag` (for soft
rubrics). `--definition` takes the same as one JSON object, the
compact form an agent may prefer; a flag that says something else is
refused.

Add `--serves <principle id>` to a rule change to name the principle the
rule serves (one the rulebook holds). It becomes the rule's source;
`wh explain` prints it, the dashboard shows it under Serves, and every
sweep finding carries it, so a host can quote the why with the flag.

No tool checks a principle, so Whetstone enforces the chain instead: every
principle should have a rule that serves it, and every rule should serve a
principle. `wh check` and the dashboard name the principles no rule serves
and the rules that serve none. `wh explain <principle id>` lists the rules
that serve a principle. A principle that rules still serve cannot be
retired until they serve another one or are retired themselves. A team that
wants the chain whole before anything is committed sets strict mode with
`wh change --require-served true` (the rulebook's `require_served` field).
`wh change --accept` then refuses a rulebook with a gap and lists it.

Every rule a change adds or re-aims (a new enforcer, paths or exclusions) is probed
before it is written: its enforcer runs once over the repository, and the
envelope's `data.probes` says whether it ran, how many files are in scope,
how many places it matched and where. A rule whose paths cover no file,
whose query does not parse, whose lint code the tool does not know, whose
script is missing or whose command cannot start is not written; pass
`--allow-unvalidated` to write it anyway. A probe runs the command, so a
`test` rule runs the test suite.

Beside its statement, rationale, strength, enforcer, examples and source,
a rule's definition takes the fields that say where it applies and how a
sweep works its flags:

| Field | Values | Absent means |
| --- | --- | --- |
| `paths` | globs or prefixes the rule applies to | the whole repository |
| `exclude` | globs or prefixes the rule never applies to, whatever `paths` says, in every mode (staged, base, sweep, tree); a lint's or formatter's flags there are dropped | `["**/generated/**"]`: write `"exclude": []` for a rule that wants generated code |
| `mode` | `tree` or `change`: a change-mode rule runs only against a base (pre-push, `wh check --ci --base`), and a sweep counts its flags without filing a finding | `tree` |
| `batch` | `by-file` or `by-crate`: a sweep files one finding per file, or per crate or package (the nearest directory above the file with a `Cargo.toml` or `package.json`), listing its `sites` | one finding per flag |
| `sweep` | `discuss`, `confirm_first`, `draft_pr` or `merge`: how far a host may go with a finding (`merge`: the host may hand the fix to its own merge gate with no person, when its own guards pass; only a proven, mechanically enforced rule takes it) | `discuss` |
| `sweep_priority` | 0 (most urgent) to 4 | 2 |
| `sweep_unsure` | entries of `paths`, `exclude` and a `matching` pattern, with a `reason`, where the rule cannot decide | every flag is sure |

A rubric rule cannot take `merge`, and `wh change` refuses `merge` for a
rule its examples do not prove; a sweep files a `merge` rule's findings as
`draft_pr` while its proof has lapsed. A host that does not know a class
reads it as `discuss`. Only a person widens a rule's sweep class: a `wh change` from an
agent (no terminal, or an agent host's environment) may keep or narrow it,
and a person sets it in a terminal or the dashboard. A retired rule leaves `rules` and is listed under `retired` with its
reason. Add `--preview` to any change to see its exact effect without
writing anything, the probe included. On a team, the accepted commit goes
through a pull request like any other change, and the reviewers are whoever
reviews that file.

Rules can also start from a template, from prose or from elsewhere:

```bash
wh change --template list               # the templates and their parameters
wh change --template import-boundary --param language=rust \
  --param from='src/handlers/**' --param forbidden=storage --preview
wh change --from-file CONTRIBUTING.md   # probed drafts where the text names its check
wh change --from-diff HEAD              # a reviewer's fix as a flag (before) and a pass (after) example
wh change --from-finding <fingerprint>  # a must rule from a finding that keeps coming back
wh change --export-pack rules.pack.json # the committed rules, principles and scripts, for another repository
wh change --export-pack team.json --principles  # your own principles as a principle pack, like pstack
wh change --import-pack rust            # a pack (a file, an https URL, rust, typescript or python) as drafts
```

To share or import packs from another repository, use `wh change --export-pack`
and `wh change --import-pack` (preview first with `--preview`).

A template is data (`assets/templates/templates.json`): `import-boundary`
(files under a glob do not import a module, optionally allowing one path),
`forbidden-api` (no call or macro of a name), `naming` (function or type
names match a pattern) and `script` (writes `whetstone/checks/<name>.sh`,
which flags lines matching a pattern, and a validator rule that runs it).
Each fills in the rule and a flag and a pass example from its parameters,
so the draft is proven or refused by its fixtures like any other. A
template rule starts as `should`; a person makes it `must` once it has
been trialled.

`--from-diff` takes a commit, a range (`a..b`) or a patch file and reads
Git only. Each changed hunk's before text becomes a flag example and its
after text a pass example, with the file's path (only files under
`--path`, when given; at most eight hunks, and it says how many it left
out). Without an enforcer it returns the candidate; with the rule flags or
a template it drafts the rule and proves it against that pair.

`--from-text` and `--from-file` never guess with a model: a rule is drafted
only where the text names its enforcer (a formatter, a lint code, a command,
a script under `whetstone/checks/`, or a construct with a known AST query),
and the rest come back as needing one.

A rule pack (`whetstone.rule-pack.v2`, which still reads v1) holds the rules
you choose, the principles they serve and the files their commands run, read
from the commit. On export, `--only <id>` picks rules or principles (a rule
brings the principle it serves), `--keep-paths <rule id>` or `--include-paths`
keeps a rule's paths (otherwise it covers every file there), `--with-file
<path>` adds a support file a script reads, and `--pack-name` and
`--pack-version` name it. Without them it holds everything that can leave.

A pack's digest proves it is intact, not that it is safe, so an import
treats a file or URL pack as untrusted:

```bash
wh change --import-pack rules.pack.json --preview         # reads it: runs nothing, writes nothing
wh change --import-pack rules.pack.json                   # drafts its principles and AST rules
wh change --import-pack rules.pack.json --allow-commands  # a person lets its commands run and files arrive
```

Only a person can pass `--allow-commands`, because a draft's command runs on
the next local check. `--allow-unvalidated` is not consent, and the built-in
packs need none. `--only <id>` imports part of a pack and `--map-path
<from>=<to>` rewrites a path prefix before a rule is probed. A pack never
overwrites a file that differs: the rule that needs it is reported and left
out. It never writes under `.git`, `.githooks`, `.github` or
`whetstone/principles`, or over the rulebook. `wh change --accept` still
commits the rulebook and only it, so it refuses until the files a drafted rule
runs are committed, and it prints the `git` command. Withdrawing leaves those
files in place and lists them. A principle pack imported the same way is
installed under `whetstone/principles/`.

`--export-pack <file> --principles` writes the accepted rulebook's
principles in your own words as such a pack
(`whetstone.principle-pack.v1`, the shape pstack and `mattpocock` ship in),
named after the repository and versioned by the rulebook's commit; set its
license, groups and enforcer hints in the file. Principles picked from a
pack are left out, because they already have one.

## Proving a rule

A rule's examples are its fixtures. Each says what the rule must do with an
input: `flag` it or `pass` it. `wh check --fixtures` (with `--rule <id>` for
one) runs each example against the rule's own enforcer and reports the
rule's proof:

| Proof | Means |
| --- | --- |
| `proven` | at least one flag and one pass example ran, and every example did what it expects |
| `failing` | an example's actual verdict differs from the one it expects |
| `no_evidence` | no example can run, or the examples are of one kind only |
| `unknown` | the enforcer reached no verdict on an example (it does not parse, a tool is missing, exit 69, a timeout) |
| `not_run` | command fixtures exist, but have not run for this version of the rule |

Only `proven` reads as good. An AST rule's example is source text, parsed in
memory with the language its `path` names (else the rule's); an example
whose `path` the rule's `paths` do not cover must pass, so the examples
prove scope too. A command rule's example names a `fixture`, a directory in
the repository holding a small project (by convention
`whetstone/fixtures/<rule>/<name>/`): the command runs in a scratch copy of
it under `.git/whetstone/`, and its report is kept there as evidence. A
script under `whetstone/checks/` may instead take the example's input at
its `path`. Proof is computed and never stored in the rulebook.

`wh check --ci --base` also runs the fixtures of every rule the change
touched (a rule whose digest differs from the base's rulebook, or whose
fixture or script changed): a must rule's failing fixture fails the check,
one that reaches no verdict is not green, and a must rule with no runnable
example is reported as unproven without changing the verdict. A should
rule's fixtures are reported and never block. The pre-commit and pre-push
hooks do not run fixtures.

## Script enforcers

When no lint code or AST query can express a rule, write a script under
`whetstone/checks/` and point a `validator` rule at it. The script runs from
the repository root without a shell and is given `WH_MODE` (`staged`,
`base`, `changed`, `sweep` or `all`), `WH_RULE`, `WH_PATHS` (a file listing
the files in scope, one per line, the rule's exclusions left out) and
`WH_BASE`. A script that should judge only a change needs no guard on
`WH_MODE`: give its rule `"mode": "change"`. It exits 0 to pass, and 69 when
it could not reach a verdict, which is unknown; any other exit fails. A line
`path:line message` is a finding at that line and `path: message` one about
the whole file. Scripts run at pre-commit on the staged files. The full
contract is `whetstone/checks/README.md`, which wiring writes with a working
example. Wiring again brings either file up to date while no one has edited
it, and only reports one a person changed.

## Checking

```bash
wh check                    # every rule over the working tree
wh check --staged           # what pre-commit runs: AST and script rules on the staged index
wh check --base origin/main # what pre-push runs: the change since the base
wh check --ci --base "$BASE"  # the required CI check, against the committed rulebook only
wh check --rule rule.no-dbg # one rule
wh check --dry-run          # which rules and exact commands would run
wh check --fixtures         # run every rule's examples against its enforcer: its proof
wh check --sweep > findings.json
wh check --ci --base "$BASE" --format annotations  # flags as GitHub annotations
wh explain rule.no-dbg      # or a finding's fingerprint, a principle or campaign id, or purpose
wh explain --for src/main.rs src/lib.rs   # every rule that applies to these files
```

A tolerate rule counts the whole tree at pre-push and in CI (pre-commit
leaves it to them): the check fails when the count rises above the one the
rule holds, passes when it holds, and names the lower count to write when it
falls. `wh change --accept` refuses a raised count. A sweep files one finding
for a tolerate rule with breaks, carrying the count and every site. Rubric
rules whose paths a check covers are listed in `data.judgement` with their
criteria, for the host to judge; they never change the check's state, and
their proof is `judged_by_host`. Findings carry the campaign, the category
and its owner when the rulebook names them.

Locally, `wh check` uses the rulebook in the working tree, drafts included,
so a draft rule can be tried before it is accepted. `--ci` uses only the
committed rulebook and refuses a rulebook with uncommitted edits.

`--staged` checks each staged file whole, so a commit that touches a file
with an older must violation is blocked until that file is clean.

A plain check and pre-push also report the chain from principle to rule
(`data.coverage`: the principles no rule serves and the rules that serve
none). That line never changes the verdict and never appears in
`findings.json`.

A must finding fails the check and reads FAIL in the summary; a should
finding reads WARN, is reported and never blocks. Unknown or unavailable evidence (a query that compiles for no
language, a missing tool, a timeout) is never a pass. Each failure names its
repair route and the command that rechecks it.

`--sweep` runs only the rules below must and prints a JSON array with one
finding per flag, one per line: `fingerprint` (sha256 of the rule, the
repository's origin and the subject, stable across runs), `subjectDigest`,
`class`, `priority`, `title`, `responsibility` (the rule), `principle` (the
principle the rule serves, when the rulebook names one) and, where
`sweep_unsure` covers the flag, `unsure` with its reason. A formatter or lint
rule whose tool can rewrite files also carries `fix`, the tool's own diff,
which applies with `git apply` (the check never applies it). A batched rule
files one finding per batch instead: its subject is the batch
(`by-file:<path>` or `by-crate:<directory>`), `sites` lists every flag as
`{path, line, text}`, and `subjectDigest` covers every site's content, so it
moves when a site is fixed or added. A change-mode rule files nothing; with
`--format json` the envelope's `data.counts` lists
`{rule, state, count}` for each one. The shape is in
[references](references/findings-v1.schema.json). The CI workflow uploads it
as the `scan-findings` artifact on every push to main.

`--format annotations` prints each flag as a GitHub workflow command
(`::error` for a must rule, `::warning` for a should rule); with `--base`
only lines the change touched are annotated, and a must rule that flags
only outside them gets one annotation that names where, since it still
fails the check. The CI workflow runs the
required check this way, so a reviewer sees the rule beside the code.

## The GitHub Action

`action.yml` in this repository is a reusable Action that works a sweep's
`findings.json` by class, as Messo does inside Virgil: a draft pull request
per `draft_pr` or `merge` finding (applying its `fix` when it has one; the
merge itself is the repository's own gate's), an issue asking
a person to approve each `confirm_first` finding, and an issue for
discussion per `discuss` finding. A marker with the fingerprint and subject
digest makes it idempotent: an open item is updated only when the flagged
code changed, a closed one stays quiet until it does, and an `unsure`
finding is parked. It needs `wh` on the `PATH` and a token that can push
branches and open issues and pull requests. The CI workflow's
`whetstone/work` job runs it after the sweep once the repository variable
`WHETSTONE_WORK` is `on`.

## The dashboard and the decision log

`wh dash` opens an interactive notebook-style terminal dashboard (`ratatui`)
right in your terminal, working identically locally or over SSH and tmux.
It renders the exact same `PageView` projection bare `wh` prints and writes
only through `wh change`.

Flip page by page with `1`–`9`, `Enter`/`→`, `←`/`Backspace`, and `[`/`]`:

- **Page 1 — Cover & Table of Contents:** an animated isometric Whetstone
  logo, the **purpose / mission** and rationale up top, active
  **campaigns** with live `count -> target` measures, and a dotted-leader
  **Table of Contents** of **categories** (`@owner`, principle/rule counts)
  plus **Changelog & Retired**;
- **Category page:** the **principles** in that category with quiet proof
  and rubric tallies;
- **Principle page:** the **principle** and its rationale (plus optional
  `yields to`) at the top, and the **rules** serving it underneath;
- **Rule page:** the **rule**, its rationale, Gate/Validation/Proof stamps,
  and either the **hard check** (exact command/query, animated
  `commit · push · CI` stage sweep, and `MUST FLAG`/`MUST PASS` examples)
  or the **soft rubric** (`scope` and numbered yes/no criteria with
  `PASS`/`FLAG`/`unsure`). Press `d` to toggle folded **Margin notes**
  (paths, exclusions, sweep settings, history and `wh` commands);
- **Overlays & actions:** `p` for pending diffs (`a` Accept / `w` Withdraw),
  `!` for To fix diagnostics (`Enter` turns straight to the record), `f` to
  run `wh check --fixtures` live, `s` to change strength, `v` to link a
  principle, `r` to retire, `e` for inline editing (`Ctrl+O` for `$EDITOR`),
  `n` to draft a new entry (including a 3-criterion rubric starter), `m` for
  Campaigns, `c` for Changelog, `/` to filter, and `?` for the keymap. Before
  a purpose and a rule are committed, `wh init` opens a short guided terminal
  setup ending in one commit. `--read-only` opens the TUI without edit actions.
  Interactive TUI form expansion is frozen in favor of the CLI and portable
  Skill (`skills/whetstone/SKILL.md`), keeping `wh dash` calm and focused on
  human inspection and acceptance.

`wh dash --format markdown` (add `--detail` for full examples and rubric
anchors) prints a deterministic, lossless Markdown projection of `PageView`
directly to stdout — even when piped — for agents, PR comments, and CI step
summaries. `wh dash --trail` prints the decision log as a TSV trail (ts, phase,
decision, why, evidence, result). `wh dash --json` returns the rulebook's state, its
revision and the changelog for agents. Three flags narrow that changelog:
`--search <text>` (subject, body, author or hash), `--as-of
<YYYY-MM-DDTHH:MM:SSZ>` and `--page-size <1-200>`, default 100. When more
commits matched than were returned, `data.changelog_truncated` is true.
`wh dash --export <dir>` writes the accepted rulebook (purpose, campaigns,
categories/owners, principles, hard and soft rubric rules, retired entries
and changelog) as one standalone static HTML page with no script, for
anyone without `wh` installed or for GitHub Pages when `WHETSTONE_PAGES` is
`on`.

## Contributing

Read [AGENTS.md](AGENTS.md) before changing the project. It opens with the
document map, which says which file answers which question.
[planning/direction.md](planning/direction.md) records the decisions that
fix where Whetstone is going. The three gates in AGENTS.md run in the
pre-push hook and in CI and must pass before every push.
