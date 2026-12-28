# Whetstone CLI Command Reference

Exact flag patterns for `wh` (all operational calls accept `--json`).

## Enforcer Patterns (`wh change --kind rule --record-id <id> ...`)

- **Formatter:** `--formatter 'cargo fmt --all --check'`
- **Lint (exact code):** `--lint 'cargo clippy --all-targets --all-features -- -D warnings' --code dead_code`
- **AST (Rust / TypeScript / Python):**
  ```bash
  --ast '((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))' --language rust
  ```
- **Test:** `--test 'cargo nextest run'`
- **Script validator (`whetstone/checks/<name>.sh`):**
  `--validator 'sh whetstone/checks/no-raw-sql.sh'`
  (Script reads `$WH_PATHS`, exits `0` pass, `69` unknown/no-verdict, non-zero fail; prints `path:line message`. Prove it with `--flag-fixture <dir>` and `--pass-fixture <dir>`.)
- **Soft rubric (`--strength should` only, 3–7 criteria):**
  ```bash
  wh change --kind rule --record-id rule.api-names \
    --content "Public functions use clear domain verbs." \
    --rationale "Callers should read intent without guessing." \
    --strength should --serves principle.clarity \
    --path 'src/**' --rubric-scope "public function signatures in the diff" \
    --criterion "Does each name start with a verb?" \
    --criterion-pass '1=pub fn load_config()' --criterion-flag '1=pub fn config_data()' \
    --criterion-unsure '1=Trait impl method whose name is fixed upstream.' \
    --criterion "Is the name free of cryptic abbreviations?" \
    --criterion-pass '2=pub fn retry_count()' --criterion-flag '2=pub fn rty_cnt()' \
    --criterion "Does the name match its side effects?" \
    --criterion-pass '3=pub fn persist_state()' --criterion-flag '3=pub fn get_and_save()' \
    --preview --json
  ```

## Decision Brief

```bash
wh explain --for src/api/handler.rs src/api/routes.rs --format markdown   # files in hand
wh explain --base main --format markdown                                  # a branch or PR
wh explain --base main --json                                             # data.rules, data.rubrics, data.principles, data.campaigns, data.fallback
```

## Review Corrections

```bash
wh change --from-diff HEAD --json                                          # data.matching_rules and the commands that tighten each
wh change --from-diff HEAD --append-examples --kind rule --record-id rule.<id> --preview --json
wh change --from-diff HEAD --append-criterion 2 --kind rule --record-id rule.<rubric> --rationale "<why the before flags>" --preview --json
```

## Proof, Decisions & the Ratchet

```bash
wh change --kind rule --record-id rule.<id> --add-flag-example '<bad>' --add-pass-example '<good>'   # prove a rule; a command rule takes --flag-fixture and --pass-fixture
wh change --kind rule --record-id rule.<id> --unproven-until 2027-03-31 --unproven-reason '<why>'   # block before proof; none clears it
wh change --unproven-until 2027-03-31 --unproven-reason '<why>'   # the same for every must rule without proof
wh explain decisions --history 50 --format markdown   # what is owed, the facts, a command per outcome
wh change --kind rule --record-id rule.<id> --strength must   # promote
wh change --kind rule --record-id rule.<id> --review-by 2027-03-31 --review-reason '<why>'   # extend
wh change --kind defaults --review-days 60   # days a new should or tolerate rule has; default restores 30
wh change --kind rule --record-id rule.<id> --exclude 'src/gen/**' --exclude-reason '<why>' --exclude-until 2027-03-31   # replaces the rule's list
wh change --kind rule --record-id rule.<id> --renew-exclude 'src/gen/**' --exclude-until 2027-06-30   # keeps its reason and the other exclusions
wh change --ratchet --preview   # lower every tolerated count to what is found; --record-id names one; a command must exit 1 to be counted
```

## Rubrics: Graduate & Calibrate

```bash
wh explain rule.<rubric> --format markdown   # each criterion's anchors, what graduated, the calibration
wh change --kind rule --record-id rule.<hard> --graduate rule.<rubric>=2 --preview --json   # add the rule-shape flags to draft it here; only a person can when no anchor is carried
wh change --kind rule --record-id rule.<rubric> --calibration calibration.json   # on its own, whole counts; criteria_digest says what was judged
```

## Templates & Prose Compilation

```bash
wh change --template list --json
wh change --template import-boundary --param language=rust --param from='src/handlers/**' --param forbidden=storage --preview --json
wh change --from-file CONTRIBUTING.md --json
wh change --from-file AGENTS.md --from-file 'docs/**/*.md' --preview --json   # several files; data.files sums each
wh change --from-file AGENTS.md --from-file 'docs/**/*.md' --preview --start-at 65 --json   # data.continue: the next page
wh change --kind rule --record-id <id> --content '<text>' --rationale '<why>' --strength should --ast '<query>' --language rust --flag-example '<bad>' --pass-example '<good>' --source-prose AGENTS.md:12 --preview --json
wh change --accept --json   # data.superseded: the prose proven rules replace
wh change --template prose-budget --param 'paths={AGENTS.md,docs/**/*.md}' --param bytes=8192 --strength tolerate --tolerate <files over today> --preview --json
wh change --from-diff HEAD --json
```

A command the prose names is never run: its candidate comes back in `needs_enforcer` with `suggested_enforcer`. See [onboarding-existing-guidance.md](onboarding-existing-guidance.md) for the whole path.

## Hierarchy & Tolerance

```bash
wh change --kind purpose --content "<where we are headed>" --rationale "<why>"
wh change --kind campaign --record-id campaign.<name> --content "<target>" --rationale "<why>" --measure rule.<id>=0
wh change --kind category --record-id <name> --owner '@alice' --owner '@bob'   # repeatable, replaces list; any one may answer; --owner none clears
wh change --kind principle --record-id principle.<name> --content "<principle>" --category <name> --campaign campaign.<name> --yields-to principle.<other> --yields-reason "<why>"
wh change --kind rule --record-id rule.<id> --tolerate 12
wh change --kind rule --record-id rule.<id> --agents-may draft_pr --edit-budget same_file_mechanical   # person-only widening; invalid on rubrics
wh change --kind rule --record-id rule.<id> --priority default   # drop the rule's own value; it inherits the rulebook's default
wh change --kind defaults --agents-may confirm_first --edit-budget flagged_lines_only --priority 3   # what a rule inherits; person-only widening; default restores the built-in value
wh change --retire rule.<id> --rationale "<why retired>"
wh change --require-served true
```

## Rule Packs (Untrusted Until Previewed)

```bash
wh change --import-pack <file-or-url-or-builtin> --preview --json   # runs nothing, writes nothing
wh change --import-pack <file-or-url> --json                         # drafts principles + AST rules only
# Person-only for commands/files:
wh change --import-pack <file-or-url> --allow-commands
wh change --export-pack pack.json --preview --json   # data.left_out: the rules that need a script or fixture file
wh change --export-pack pack.json --with-scripts     # carries those rules and their files
```

Scripts are shared only when the exporter passes `--with-scripts`, and run on the other side only when a person there passes `--allow-commands`.
