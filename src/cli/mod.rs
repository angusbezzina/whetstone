//! Five public workflows backed by one typed service boundary.

use std::fmt::Write as _;
use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};
use serde_json::json;

use crate::service::{
    ChangeDefinition, ChangeKind, ChangeRequest, CheckRequest, CommandService, DashRequest,
    GateMode, InitAction, InitRequest, ServiceRequest, ServiceResponse, ServiceState,
};
use crate::{output, tui};

mod hooks;
mod render;
mod rule_flags;

use hooks::*;

#[derive(Parser)]
#[command(
    name = "whetstone",
    version,
    about = "A repository's rulebook: enforced rules with a rationale, checked at pre-commit, pre-push and CI",
    disable_help_subcommand = true
)]
struct Cli {
    /// Emit the stable whetstone.command-response.v1 JSON envelope.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

// Parsed once per process, so the size of its largest variant does not matter.
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand)]
enum Command {
    /// Inspect the project, draft the mission, principles and rules, and
    /// wire the hooks and CI.
    Init {
        #[arg(long, default_value = ".")]
        project_dir: PathBuf,
        #[arg(long, value_enum, default_value_t = InitActionArg::Inspect)]
        action: InitActionArg,
        #[arg(long)]
        request_id: Option<String>,
        /// Where the work is headed, in one sentence (agree). --mission is
        /// its old name.
        #[arg(long = "purpose", visible_alias = "mission")]
        mission: Option<String>,
        /// A principle from a loaded pack as <id> or <pack>/<id>, or
        /// starting for the set the packs offer as a starting point (agree;
        /// repeatable).
        #[arg(long = "principle")]
        principles: Vec<String>,
        /// A principle in your own words (agree; repeatable).
        #[arg(long = "custom-principle")]
        custom_principles: Vec<String>,
        /// A starter rule to accept, or `all` (agree; repeatable).
        #[arg(long = "starter")]
        starters: Vec<String>,
        /// Show the exact rulebook entries or files that would be written, and write nothing.
        #[arg(long)]
        dry_run: bool,
        /// List the steps and the exact commands in the terminal instead of
        /// opening the dashboard's guided onboarding (inspect).
        #[arg(long)]
        no_open: bool,
        /// Install the Git pre-commit and pre-push gates (wire; setup always does).
        #[arg(long)]
        hooks: bool,
        /// Scaffold the GitHub workflow that runs the required whetstone/policy check (wire; setup always does).
        #[arg(long)]
        ci: bool,
    },

    /// Open the interactive terminal dashboard.
    Dash {
        #[arg(long, default_value = ".")]
        project_dir: PathBuf,
        #[arg(long)]
        request_id: Option<String>,
        /// With --json, keep only the changelog commits whose subject, body,
        /// author or hash contains this text.
        #[arg(long)]
        search: Option<String>,
        /// With --json, keep only the changelog commits made at or before
        /// this UTC instant (YYYY-MM-DDTHH:MM:SSZ).
        #[arg(long)]
        as_of: Option<String>,
        /// With --json, return at most this many changelog commits (1 to
        /// 200); data.changelog_truncated says when more matched.
        #[arg(long, default_value_t = 100, value_parser = parse_page_size)]
        page_size: usize,
        /// Open the terminal dashboard read-only (no draft edits).
        #[arg(long)]
        read_only: bool,
        /// Print the decision trail as show-me-your-work TSV (ts, phase,
        /// decision, why, evidence, result) instead of opening the dashboard.
        #[arg(long)]
        trail: bool,
        /// Write the accepted purpose, campaigns, principles, rules and
        /// changelog as one static HTML page (<dir>/index.html) that opens
        /// from disk or GitHub Pages without installing Whetstone.
        #[arg(long, conflicts_with = "trail")]
        export: Option<PathBuf>,
        /// Emit a deterministic, lossless non-interactive view of the rulebook
        /// (e.g. `markdown` for agent output, PR comments, and CI summaries).
        /// Always prints the requested format even when stdout is piped.
        #[arg(long, value_enum, conflicts_with_all = ["trail", "export"])]
        format: Option<DashFormatArg>,
        /// With `--format markdown`: expand hard-rule examples and every soft
        /// rubric criterion's pass/flag examples.
        #[arg(long, requires = "format")]
        detail: bool,
    },

    /// Draft a change to whetstone/rulebook.json, retire a rule, or accept
    /// (commit) or withdraw the drafted edits.
    Change {
        #[arg(long, default_value = ".")]
        project_dir: PathBuf,
        #[arg(long)]
        request_id: Option<String>,
        #[arg(long, value_enum)]
        kind: Option<ChangeKindArg>,
        #[arg(long)]
        record_id: Option<String>,
        #[arg(long)]
        content: Option<String>,
        /// Typed rule or principle details as a JSON object.
        #[arg(long, value_parser = parse_change_definition)]
        definition: Option<Box<ChangeDefinition>>,
        /// The purpose's, rule's or principle's rationale, a campaign's why,
        /// why a record is retired, or the body of the commit that accepts
        /// the drafted edits.
        #[arg(long)]
        rationale: Option<String>,
        /// Show the exact effect without writing or committing anything.
        #[arg(long, visible_alias = "dry-run", help_heading = "Drafts")]
        preview: bool,
        /// With `--preview`: replay a candidate AST or `whetstone/checks/` script
        /// rule across the last `N` commits on HEAD (1 to 200) without touching
        /// the working tree.
        #[arg(long, value_name = "N", value_parser = parse_history_limit, requires = "preview", help_heading = "Drafts")]
        history: Option<usize>,
        /// Accept the drafted edits: commit whetstone/rulebook.json, and only it.
        #[arg(long, conflicts_with_all = ["withdraw", "retire", "kind", "content", "definition"], help_heading = "Drafts")]
        accept: bool,
        /// Withdraw the drafted edits: restore whetstone/rulebook.json to its last commit.
        #[arg(long, conflicts_with_all = ["accept", "retire", "kind", "content", "definition"], help_heading = "Drafts")]
        withdraw: bool,
        /// Retire a rule or principle: take it out of the rulebook and record
        /// why in its retired list; needs --rationale.
        #[arg(long, conflicts_with_all = ["accept", "withdraw", "kind", "content", "definition"], help_heading = "Drafts")]
        retire: Option<String>,
        /// Every rule a change adds or re-aims is probed on this repository
        /// first (the enforcer runs once; nothing is written when it cannot
        /// be checked here). Write it anyway; --rationale says why.
        #[arg(long, help_heading = "Drafts")]
        allow_unvalidated: bool,
        /// The principle this rule serves: a principle id held in the
        /// rulebook (principle.prove-it-works, or prove-it-works). It is
        /// written as the rule's source, and wh explain and every scan
        /// finding name it.
        #[arg(long)]
        serves: Option<String>,
        /// Compile rules from prose: list items and sentences that say must,
        /// never, should, avoid or prefer. What names its enforcer (a
        /// formatter, a lint code, a command, a script, a known construct) is
        /// probed and written as a draft; the rest is returned as needing an
        /// enforcer. Nothing takes force until a person accepts it.
        #[arg(long, conflicts_with_all = ["from_file", "from_finding", "accept", "withdraw", "retire"])]
        from_text: Option<String>,
        /// Compile rules from a file (CONTRIBUTING.md, a style guide, notes).
        /// Repeatable, and a quoted glob ('docs/**/*.md') matches tracked
        /// files: one request compiles them in the order named, each
        /// candidate with its file and lines, and data.files sums each one.
        /// A file over 256 KiB is reported by name, never read in part.
        #[arg(long, value_name = "PATH|GLOB", conflicts_with_all = ["from_text", "from_finding", "accept", "withdraw", "retire"])]
        from_file: Vec<String>,
        /// With --from-text or --from-file: begin at this candidate
        /// (1-based). A compile takes 64 candidates per request; when more
        /// remain, data.continue gives the command that goes on from the next.
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
        start_at: Option<u32>,
        /// The guidance this rule replaces, as path:line or path:line-end:
        /// its sentence is read from the file and written as the rule's
        /// prose source, the same source --from-file writes, so wh change
        /// --accept can name the lines a proven rule makes redundant.
        #[arg(long, value_name = "PATH:LINE", conflicts_with_all = ["from_text", "from_file", "from_finding", "accept", "withdraw", "retire"])]
        source_prose: Option<String>,
        /// Draft a must rule from a finding that keeps coming back: its
        /// fingerprint, or <rule id>@<path[:line]>.
        #[arg(long, conflicts_with_all = ["from_text", "from_file", "accept", "withdraw", "retire"])]
        from_finding: Option<String>,
        /// With --from-finding: the scan's findings file.
        #[arg(long, requires = "from_finding")]
        findings: Option<PathBuf>,
        /// Write the committed rulebook's mission-independent rules and
        /// its principles as a rule pack to this file, for another repository
        /// to import as drafts. A rule that needs script or fixture files is
        /// left out by name unless --with-scripts is given. The rulebook is
        /// not changed.
        #[arg(long, conflicts_with_all = ["import_pack", "kind", "accept", "withdraw", "retire", "from_text", "from_file", "from_finding"], help_heading = "Packs")]
        export_pack: Option<String>,
        /// With --export-pack: keep each rule's repository paths.
        #[arg(long, requires = "export_pack", help_heading = "Packs")]
        include_paths: bool,
        /// With --export-pack: write the rulebook's own principles as a
        /// principle pack (whetstone.principle-pack.v1), the shape pstack
        /// ships in, instead of a rule pack. Another repository installs it
        /// with --import-pack and picks from it in wh init.
        #[arg(
            long,
            requires = "export_pack",
            conflicts_with = "include_paths",
            help_heading = "Packs"
        )]
        principles: bool,
        /// Import a rule pack's rules and principles as drafts (nothing is
        /// accepted), or install a principle pack under whetstone/principles:
        /// a file, an https URL, or a built-in pack (rust, typescript,
        /// python). With --preview it runs nothing and writes nothing. A
        /// file or URL pack's commands and files need --allow-commands.
        #[arg(long, conflicts_with_all = ["export_pack", "kind", "accept", "withdraw", "retire", "from_text", "from_file", "from_finding"], help_heading = "Packs")]
        import_pack: Option<String>,
        /// With --export-pack or --import-pack: only this rule or principle
        /// id (repeatable). A chosen rule brings the principle it serves.
        #[arg(
            long = "only",
            value_name = "ID",
            conflicts_with = "principles",
            help_heading = "Packs"
        )]
        only: Vec<String>,
        /// With --export-pack: this rule keeps its repository paths
        /// (repeatable); --include-paths keeps them for every rule.
        #[arg(
            long = "keep-paths",
            value_name = "RULE ID",
            requires = "export_pack",
            conflicts_with = "principles",
            help_heading = "Packs"
        )]
        keep_paths: Vec<String>,
        /// With --export-pack: carry the script and fixture files the rules
        /// need, and so the rules that need them.
        #[arg(
            long,
            requires = "export_pack",
            conflicts_with = "principles",
            help_heading = "Packs"
        )]
        with_scripts: bool,
        /// With --export-pack: carry this committed file too (repeatable):
        /// a support file a carried script reads.
        #[arg(
            long = "with-file",
            value_name = "PATH",
            requires = "export_pack",
            conflicts_with = "principles",
            help_heading = "Packs"
        )]
        with_files: Vec<String>,
        /// With --export-pack: the pack's name.
        #[arg(
            long,
            requires = "export_pack",
            conflicts_with = "principles",
            help_heading = "Packs"
        )]
        pack_name: Option<String>,
        /// With --export-pack: the pack's version; the rulebook's commit by default.
        #[arg(
            long,
            requires = "export_pack",
            conflicts_with = "principles",
            help_heading = "Packs"
        )]
        pack_version: Option<String>,
        /// With --import-pack: rewrite a path prefix in the pack's rules
        /// before they are probed (repeatable): --map-path apps/web/src=src.
        #[arg(
            long = "map-path",
            value_name = "FROM=TO",
            requires = "import_pack",
            help_heading = "Packs"
        )]
        map_paths: Vec<String>,
        /// With --import-pack: a person's consent for the pack's commands to
        /// run and its files to be written, having read them with --preview.
        #[arg(long, requires = "import_pack", help_heading = "Packs")]
        allow_commands: bool,
        /// Draft strict mode on or off: when true, --accept refuses a
        /// rulebook in which a principle has no rule or a rule serves no
        /// principle.
        #[arg(long, value_name = "true|false", conflicts_with_all = ["kind", "accept", "withdraw", "retire", "from_text", "from_file", "from_finding", "export_pack", "import_pack"], help_heading = "Drafts")]
        require_served: Option<bool>,
        /// Lower each tolerate rule's count (or that of the rule --record-id
        /// names) to the breaks its enforcer finds over the whole tree. It
        /// never raises a count. A rule at zero is written as must, with an
        /// allowance to block unproven when no example proves it yet.
        #[arg(long, conflicts_with_all = ["kind", "content", "definition", "rationale", "history", "accept", "withdraw", "retire", "allow_unvalidated", "serves", "from_text", "from_file", "start_at", "source_prose", "from_finding", "export_pack", "import_pack", "only", "require_served", "RuleFlags", "HierarchyFlags"], help_heading = "Drafts")]
        ratchet: bool,
        #[command(flatten)]
        rule_flags: rule_flags::RuleFlags,
        #[command(flatten)]
        hierarchy_flags: rule_flags::HierarchyFlags,
    },

    /// Run the rules and return actionable findings.
    Check {
        #[arg(long, default_value = ".")]
        project_dir: PathBuf,
        #[arg(long)]
        request_id: Option<String>,
        /// Run only this rule (repeatable).
        #[arg(long = "rule")]
        rules: Vec<String>,
        /// Skip this rule (repeatable).
        #[arg(long = "exclude-rule", value_name = "RULE")]
        exclude_rules: Vec<String>,
        /// Run the rules that apply to what changed.
        #[arg(long, conflicts_with_all = ["scan", "staged"])]
        changed: bool,
        /// Include paths changed since this revision (e.g. origin/main), so a
        /// committed change is checked too; implies --changed.
        #[arg(long, conflicts_with = "staged")]
        base: Option<String>,
        /// Pre-commit: the fast mechanical content checks on the staged index only.
        #[arg(long, conflicts_with_all = ["scan", "changed"])]
        staged: bool,
        /// Scan: run only the rules below must and print one finding per
        /// flag {fingerprint, subjectDigest, class, agentsMay, priority,
        /// title, responsibility, principle?, unsure?, fix?}, a JSON array
        /// one per line, for whatever works the findings (findings.json).
        #[arg(long, alias = "sweep")]
        scan: bool,
        /// With --scan: `findings` (the default) or `json` for the envelope.
        /// `annotations` prints each flag as a GitHub workflow command
        /// (::error for must, ::warning for should), only on lines the change
        /// touched when --base is given; must flags outside them get one
        /// ::error per rule that names where they are. With --ci the last
        /// lines are `whetstone/policy failed: <rule id>`, one per blocking
        /// rule that flagged.
        #[arg(long, value_enum)]
        format: Option<CheckFormatArg>,
        /// Per-rule time bound in seconds (default 900).
        #[arg(long)]
        timeout: Option<u64>,
        /// How many rules run at once (default: one per core, at most 8).
        /// `--jobs 1` runs them one after another.
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..=256))]
        jobs: Option<u16>,
        /// Show which rules and exact commands would run; execute nothing.
        #[arg(long)]
        dry_run: bool,
        /// The required CI check (whetstone/policy): the committed rulebook
        /// only, never an uncommitted edit to it. Use with --base.
        #[arg(long, conflicts_with_all = ["scan", "staged"])]
        ci: bool,
        /// Run as a Git gate: `pre-commit` or `pre-push`.
        #[arg(long, value_enum)]
        hook: Option<CheckHookArg>,
        /// The commit being pushed (passed by the pre-push hook).
        #[arg(long, hide = true)]
        pushed: Option<String>,
        /// Run the rules' fixtures (each example against the rule's own
        /// enforcer) instead of the tree, and report each rule's proof:
        /// proven, failing, no_evidence or unknown. With --rule, only those.
        #[arg(long, conflicts_with_all = ["scan", "staged", "changed", "base", "ci", "hook"])]
        fixtures: bool,
        /// Replay fast, content-pure rules (AST and `whetstone/checks/` scripts)
        /// across the last `N` commits on HEAD (1 to 200) without touching the
        /// working tree to measure scope activity, historical flag rate, and
        /// match survival vs. fix-churn.
        #[arg(long, value_name = "N", value_parser = parse_history_limit, conflicts_with_all = ["scan", "staged", "changed", "base", "ci", "hook", "fixtures"])]
        history: Option<usize>,
    },

    /// Explain a finding, a rule, a principle, a campaign or the purpose:
    /// the rule, its exact enforcer, what it covers, its proof, the chain up
    /// to the purpose and the commits that accepted it; for a principle,
    /// the rules that serve it; for a campaign, what serves it and its
    /// counts; for the purpose, the campaigns and principles. With --for
    /// or --base, the decision brief for the change in hand.
    Explain {
        /// A finding's fingerprint (from findings.json or a pull request), a
        /// rule id, a principle id (the rules that serve it, or that none
        /// does yet), a campaign id, `purpose` (`mission` is its old name),
        /// or `decisions`: the rules past their review date, each with the
        /// facts to decide on and a command per outcome.
        #[arg(required_unless_present_any = ["for_paths", "base", "format"])]
        target: Option<String>,
        /// The brief for files in hand: every rule whose scope covers these
        /// paths (the rules wh check runs on them), each with its strength,
        /// count, proof, how it is checked and its chain, then the
        /// principles those rules serve (with their reasons and the
        /// trade-offs in play) and the campaigns they serve; paths no rule
        /// reads get the purpose and the principles' statements. Ask before
        /// starting and before pushing.
        #[arg(long = "for", value_name = "PATH", num_args = 1.., conflicts_with = "target")]
        for_paths: Vec<String>,
        /// The brief for every path changed since this branch or commit (the
        /// working tree included, as wh check --base reads it), alone or
        /// with --for.
        #[arg(long, value_name = "REF", conflicts_with = "target")]
        base: Option<String>,
        /// `markdown`: the brief (with --for or --base), `decisions` or one
        /// rubric rule as Markdown, printed as such even when stdout is
        /// piped; `text` is the default.
        #[arg(long, value_enum)]
        format: Option<ExplainFormatArg>,
        #[arg(long, default_value = ".")]
        project_dir: PathBuf,
        #[arg(long)]
        request_id: Option<String>,
        /// The scan's findings file to resolve the fingerprint from
        /// (default: findings.json at the repository root, when present).
        #[arg(long)]
        findings: Option<PathBuf>,
        /// With `decisions`: replay each rule owed a decision across the
        /// last N commits (1 to 200): how many flagged, were fixed later
        /// and still flag.
        #[arg(long, value_name = "N", value_parser = parse_history_limit, requires = "target")]
        history: Option<usize>,
    },

    /// The reusable GitHub Action's runner: work a scan's findings.json by
    /// class with gh (a draft pull request, an issue to approve, an issue
    /// to discuss), idempotent by fingerprint.
    #[command(hide = true)]
    Act {
        #[arg(long, default_value = ".")]
        project_dir: PathBuf,
        #[arg(long, default_value = "findings.json")]
        findings: PathBuf,
        /// The branch draft pull requests target.
        #[arg(long, default_value = "main")]
        base: String,
        #[arg(long, default_value = "origin")]
        remote: String,
        /// Report what would be opened or updated, and change nothing.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum InitActionArg {
    Inspect,
    Agree,
    Cancel,
    Wire,
    Setup,
}

impl From<InitActionArg> for InitAction {
    fn from(value: InitActionArg) -> Self {
        match value {
            InitActionArg::Inspect => Self::Inspect,
            InitActionArg::Agree => Self::Agree,
            InitActionArg::Cancel => Self::Cancel,
            InitActionArg::Wire => Self::Wire,
            InitActionArg::Setup => Self::Setup,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum DashFormatArg {
    Markdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ExplainFormatArg {
    Text,
    Markdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum CheckHookArg {
    PreCommit,
    PrePush,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum CheckFormatArg {
    Findings,
    Json,
    Annotations,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ChangeKindArg {
    /// Where the work is headed (`mission` is its old name).
    #[value(alias = "mission")]
    Purpose,
    /// A fixed, tangible target under the purpose.
    Campaign,
    /// A tag principles share, with an owner.
    Category,
    Principle,
    Rule,
    /// What a rule inherits when it names no --agents-may, --edit-budget or
    /// --priority of its own (`default` clears one).
    Defaults,
}

fn parse_change_definition(value: &str) -> Result<Box<ChangeDefinition>, String> {
    serde_json::from_str(value)
        .map(Box::new)
        .map_err(|error| format!("invalid change definition: {error}"))
}

fn parse_page_size(value: &str) -> Result<usize, String> {
    let parsed = value
        .parse::<usize>()
        .map_err(|_| "page size must be an integer from 1 through 200".to_string())?;
    if (1..=200).contains(&parsed) {
        Ok(parsed)
    } else {
        Err("page size must be an integer from 1 through 200".into())
    }
}

fn parse_history_limit(value: &str) -> Result<usize, String> {
    let parsed = value
        .parse::<usize>()
        .map_err(|_| "history commit count must be an integer from 1 through 200".to_string())?;
    if (1..=200).contains(&parsed) {
        Ok(parsed)
    } else {
        Err("history commit count must be an integer from 1 through 200".into())
    }
}

impl From<ChangeKindArg> for ChangeKind {
    fn from(value: ChangeKindArg) -> Self {
        match value {
            ChangeKindArg::Purpose => Self::Purpose,
            ChangeKindArg::Campaign => Self::Campaign,
            ChangeKindArg::Category => Self::Category,
            ChangeKindArg::Principle => Self::Principle,
            ChangeKindArg::Rule => Self::Rule,
            ChangeKindArg::Defaults => Self::Defaults,
        }
    }
}

pub fn run() -> i32 {
    let cli = Cli::parse();
    let explicit_json = cli.json;
    let machine = cli.json || output::is_piped();
    let service = CommandService;
    let response = match cli.command {
        None => service.execute(ServiceRequest::Orientation(PathBuf::from("."))),
        Some(Command::Init {
            project_dir,
            action,
            request_id,
            mission,
            principles,
            custom_principles,
            starters,
            dry_run,
            no_open,
            hooks,
            ci,
        }) => {
            // A person inspecting a project with no rulebook is walked through
            // it in the dashboard. Machine callers always get the envelope.
            let guided =
                !machine && !no_open && !dry_run && matches!(action, InitActionArg::Inspect);
            let dashboard_dir = project_dir.clone();
            let response = service.execute(ServiceRequest::Init(InitRequest {
                project_dir,
                request_id,
                action: action.into(),
                mission,
                principles,
                custom_principles,
                starters,
                dry_run,
                hooks,
                ci,
            }));
            if guided && needs_onboarding(&response) {
                return tui::run(&dashboard_dir, false, crate::service::detect_actor());
            }
            response
        }
        Some(Command::Dash {
            project_dir,
            request_id,
            search,
            as_of,
            page_size,
            read_only,
            trail,
            export,
            format,
            detail,
        }) => {
            if let Some(dir) = export {
                let response = crate::service::export::export(&project_dir, request_id, &dir);
                emit_response(&response, machine);
                return response.state.exit_code();
            }
            let markdown = format == Some(DashFormatArg::Markdown);
            if machine || trail || markdown {
                let response = service.execute(ServiceRequest::Dash(DashRequest {
                    project_dir,
                    request_id,
                    search,
                    as_of,
                    page_size,
                    trail,
                    markdown,
                    detail,
                }));
                if markdown && !explicit_json {
                    match response
                        .data
                        .get("markdown")
                        .and_then(serde_json::Value::as_str)
                    {
                        Some(md) => print!("{md}"),
                        None => eprintln!("{}", response.summary),
                    }
                    return response.state.exit_code();
                }
                if trail && !explicit_json {
                    match response
                        .data
                        .get("trail")
                        .and_then(serde_json::Value::as_str)
                    {
                        Some(tsv) => print!("{tsv}"),
                        None => eprintln!("{}", response.summary),
                    }
                    return response.state.exit_code();
                }
                response
            } else {
                return tui::run(&project_dir, read_only, crate::service::detect_actor());
            }
        }
        Some(Command::Change {
            project_dir,
            request_id,
            kind,
            record_id,
            content,
            definition,
            rationale,
            preview,
            history,
            accept,
            withdraw,
            retire,
            allow_unvalidated,
            serves,
            from_text,
            from_file,
            start_at,
            source_prose,
            from_finding,
            findings,
            export_pack,
            include_paths,
            principles,
            import_pack,
            only,
            keep_paths,
            with_scripts,
            with_files,
            pack_name,
            pack_version,
            map_paths,
            allow_commands,
            require_served,
            ratchet,
            mut rule_flags,
            hierarchy_flags,
        }) => {
            let taken = rule_flags.take_template();
            service.execute(ServiceRequest::Change(ChangeRequest {
                template: taken.template,
                params: taken.params,
                from_diff: taken.from_diff,
                append_examples: taken.append_examples,
                append_criterion: taken.append_criterion,
                graduate: taken.graduate,
                calibration: taken.calibration,
                project_dir,
                request_id,
                kind: kind.map(Into::into),
                record_id,
                content,
                definition,
                rule: match rule_flags.into_fields() {
                    Ok(fields) => fields.map(Box::new),
                    Err(error) => {
                        eprintln!("error: {error}");
                        return 2;
                    }
                },
                hierarchy: match hierarchy_flags.into_fields() {
                    Ok(fields) => fields.map(Box::new),
                    Err(error) => {
                        eprintln!("error: {error}");
                        return 2;
                    }
                },
                rationale,
                preview,
                accept,
                withdraw,
                retire,
                actor: crate::service::detect_actor(),
                agent_reason: crate::service::agent_reason(),
                allow_unvalidated,
                serves,
                from_text,
                from_file,
                start_at: start_at.map(|start| start as usize),
                source_prose,
                from_finding,
                findings,
                export_pack,
                include_paths,
                principles,
                import_pack,
                import_text: None,
                only,
                keep_paths,
                with_scripts,
                with_files,
                pack_name,
                pack_version,
                map_paths,
                allow_commands,
                require_served,
                history,
                ratchet,
            }))
        }
        Some(Command::Check {
            project_dir,
            request_id,
            rules,
            exclude_rules,
            changed,
            base,
            staged,
            scan,
            format,
            timeout,
            jobs,
            dry_run,
            ci,
            hook,
            pushed,
            fixtures,
            history,
        }) => {
            match format {
                Some(CheckFormatArg::Findings | CheckFormatArg::Json) if !scan => {
                    eprintln!(
                        "error: --format findings and --format json report a scan; add --scan"
                    );
                    return 2;
                }
                Some(CheckFormatArg::Annotations) if scan => {
                    eprintln!("error: --format annotations shows a change's flags; drop --scan");
                    return 2;
                }
                _ => {}
            }
            let annotation_base = base.clone();
            let request = CheckRequest {
                project_dir,
                request_id,
                rules,
                exclude_rules,
                gate_mode: if staged || hook == Some(CheckHookArg::PreCommit) {
                    GateMode::Staged
                } else if scan {
                    GateMode::Scan
                } else if changed || base.is_some() {
                    GateMode::Changed
                } else {
                    GateMode::All
                },
                timeout_seconds: timeout,
                jobs: jobs.map(usize::from),
                dry_run,
                ci,
                base,
                pushed,
                fixtures,
                history,
            };
            let findings = scan && format != Some(CheckFormatArg::Json);
            match hook {
                Some(CheckHookArg::PreCommit | CheckHookArg::PrePush) => {
                    return run_git_hook(&service, request, hook == Some(CheckHookArg::PreCommit))
                }
                None if findings => {
                    // A scan prints only its findings (one JSON object per
                    // line), unless the envelope was asked for.
                    let response = service.execute(ServiceRequest::Check(request));
                    if explicit_json {
                        response
                    } else {
                        match response.data["findings_json"].as_str() {
                            Some(lines) => {
                                print!("{lines}");
                                return 0;
                            }
                            None => {
                                eprintln!("{}", response.summary);
                                return response.state.exit_code();
                            }
                        }
                    }
                }
                None if format == Some(CheckFormatArg::Annotations) => {
                    let root = request
                        .project_dir
                        .canonicalize()
                        .unwrap_or_else(|_| request.project_dir.clone());
                    let response = service.execute(ServiceRequest::Check(request));
                    if explicit_json {
                        emit_response(&response, true);
                    } else {
                        print!(
                            "{}",
                            crate::annotations::render(
                                &root,
                                &response.data,
                                annotation_base.as_deref(),
                                ci
                            )
                        );
                        println!("{}", response.summary);
                        // One stable line per rule, for the workflow to keep.
                        for id in response.data["failed_must"]
                            .as_array()
                            .into_iter()
                            .flatten()
                        {
                            println!(
                                "whetstone/policy failed: {}",
                                id.as_str().unwrap_or_default()
                            );
                        }
                    }
                    return response.state.exit_code();
                }
                None if scan => {
                    // `--format json`: the envelope, wherever it is printed.
                    let response = service.execute(ServiceRequest::Check(request));
                    emit_response(&response, true);
                    return response.state.exit_code();
                }
                None => service.execute(ServiceRequest::Check(request)),
            }
        }
        Some(Command::Explain {
            target,
            for_paths,
            base,
            format,
            project_dir,
            request_id,
            findings,
            history,
        }) => {
            let request = crate::service::ExplainRequest {
                history,
                project_dir,
                request_id,
                target: target.unwrap_or_default(),
                findings,
                paths: for_paths,
                base,
            };
            if format == Some(ExplainFormatArg::Markdown) && !explicit_json {
                return match crate::service::explain_markdown(request) {
                    Ok(markdown) => {
                        print!("{markdown}");
                        0
                    }
                    Err(response) => {
                        eprint!("{}", render::render(&response));
                        response.state.exit_code()
                    }
                };
            }
            service.execute(ServiceRequest::Explain(request))
        }
        Some(Command::Act {
            project_dir,
            findings,
            base,
            remote,
            dry_run,
        }) => {
            let root = project_dir.canonicalize().unwrap_or(project_dir);
            let findings = std::env::current_dir()
                .map(|cwd| cwd.join(&findings))
                .unwrap_or(findings);
            crate::act::respond(
                &crate::act::Gh { root: root.clone() },
                &crate::act::ActRequest {
                    project_dir: root,
                    findings,
                    base,
                    remote,
                    dry_run,
                },
            )
        }
    };
    emit_response(&response, machine);
    response.state.exit_code()
}

/// The clap definition of `wh`, unparsed.
pub(crate) fn command() -> clap::Command {
    <Cli as clap::CommandFactory>::command()
}

/// A person ran `wh init` and there is no rulebook yet.
fn needs_onboarding(response: &ServiceResponse) -> bool {
    response.workflow == "init"
        && response.data.get("read_only") == Some(&serde_json::Value::Bool(true))
        && response
            .data
            .pointer("/progress/missing_decisions")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|missing| !missing.is_empty())
}

fn missing_steps(response: &ServiceResponse) -> Vec<&str> {
    response
        .data
        .pointer("/progress/missing_decisions")
        .and_then(serde_json::Value::as_array)
        .map(|missing| {
            missing
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect()
        })
        .unwrap_or_default()
}

fn emit_response(response: &ServiceResponse, machine: bool) {
    if machine {
        let value = serde_json::to_value(response).unwrap_or_else(|error| {
            json!({
                "schema": "whetstone.command-response.v1",
                "schema_version": 1,
                "request_id": response.request_id,
                "workflow": response.workflow,
                "state": "unknown",
                "summary": format!("Response serialization failed: {error}"),
                "evidence": [],
                "blocking_questions": [],
                "permitted_actions": ["report this Whetstone defect"],
                "data": {},
            })
        });
        output::print_json(&value);
        return;
    }
    print!("{}", render::render(response));
}

/// One line of plain guidance per missing step, matching the dashboard's
/// onboarding.
fn step_hint(step: &str) -> &'static str {
    match step {
        "mission" => "the purpose, one line: what this project exists to do",
        "rules" => {
            "at least one rule in force; starters pick the cheapest enforcer this repository supports"
        }
        _ => "",
    }
}

/// `wh init` read by a person: what is missing, what each step means, and the
/// two ways to record it. The JSON envelope is unchanged.
fn format_init_walkthrough(response: &ServiceResponse) -> Option<String> {
    let missing = missing_steps(response);
    if missing.is_empty() {
        return None;
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Whetstone · init · no rulebook here yet\n\nNothing is shared, published or committed: recording the rulebook drafts\nwhetstone/rulebook.json in the working tree, and accepting it is one commit.\n\nStill needed:"
    );
    for (index, step) in missing.iter().enumerate() {
        let hint = step_hint(step);
        if hint.is_empty() {
            let _ = writeln!(out, "  {}. {step}", index + 1);
        } else {
            let _ = writeln!(out, "  {}. {step} — {hint}", index + 1);
        }
    }
    let starters = response
        .data
        .pointer("/onboarding/starters")
        .and_then(serde_json::Value::as_array)
        .map(|starters| {
            starters
                .iter()
                .filter_map(|starter| {
                    let id = starter.get("id")?.as_str()?;
                    let title = starter.get("title").and_then(serde_json::Value::as_str);
                    Some(match title {
                        Some(title) => format!("    {id} — {title}"),
                        None => format!("    {id}"),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if !starters.is_empty() {
        let _ = writeln!(
            out,
            "\nStarter rules for this repository:\n{}",
            starters.join("\n")
        );
    }
    if let Some(guidance) = response
        .data
        .pointer("/onboarding/guidance")
        .filter(|guidance| guidance["total_files"].as_u64().unwrap_or(0) > 0)
    {
        let _ = writeln!(
            out,
            "\nGuidance this repository already has ({} files, {} bytes, {} candidate rules):",
            guidance["total_files"].as_u64().unwrap_or(0),
            guidance["total_bytes"].as_u64().unwrap_or(0),
            guidance["total_candidates"].as_u64().unwrap_or(0)
        );
        for file in guidance["files"].as_array().into_iter().flatten().take(12) {
            let _ = writeln!(
                out,
                "    {} — {} bytes, {}",
                file["path"].as_str().unwrap_or_default(),
                file["bytes"].as_u64().unwrap_or(0),
                file["candidates"].as_u64().map_or_else(
                    || "too large to compile whole".to_string(),
                    |count| format!("{count} candidate rules")
                )
            );
        }
        if let Some(command) = guidance["command"].as_str() {
            let _ = writeln!(out, "  Compile it: {command}");
        }
    }
    let _ = writeln!(
        out,
        "\nRecord it either way:\n\n  wh init        opens the dashboard (so does wh dash), walks you through it,\n                 shows the exact entries before saving, then drafts them.\n\n  wh init --action agree \\\n    --purpose \"…\" [--principle <catalogue id>]... [--custom-principle \"…\"]... \\\n    --starter all\n                 drafts the same thing without the dashboard. Add --dry-run to\n                 see the exact entries first.\n\nThen wh change --accept commits whetstone/rulebook.json."
    );
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argument_enums_map_to_service_types() {
        assert_eq!(InitAction::from(InitActionArg::Agree), InitAction::Agree);
        assert_eq!(ChangeKind::from(ChangeKindArg::Rule), ChangeKind::Rule);
        assert_eq!(InitAction::from(InitActionArg::Setup), InitAction::Setup);
    }

    #[test]
    fn human_init_output_walks_the_owner_through_the_missing_steps() {
        let response = ServiceResponse {
            schema: crate::service::RESPONSE_SCHEMA.into(),
            schema_version: 1,
            request_id: "init-walkthrough".into(),
            workflow: "init".into(),
            state: ServiceState::NeedsInput,
            summary: "Inspection is complete and read-only.".into(),
            required_snapshot: None,
            evidence: Vec::new(),
            blocking_questions: vec!["Provide mission.".into()],
            permitted_actions: vec!["wh init --action agree".into()],
            data: json!({
                "read_only": true,
                "progress": {"missing_decisions": ["mission", "rules"]},
                "onboarding": {"starters": [{"id": "rule.prove-it-works", "title": "Prove it works"}]},
            }),
        };
        let rendered = render::render(&response);
        assert!(rendered.contains("no rulebook here yet"), "{rendered}");
        assert!(
            rendered.contains("1. mission — the purpose, one line: what this project exists to do"),
            "each step is explained: {rendered}"
        );
        assert!(
            rendered.contains("2. rules — at least one rule"),
            "{rendered}"
        );
        assert!(
            rendered.contains("rule.prove-it-works — Prove it works"),
            "the starters are offered: {rendered}"
        );
        assert!(
            !rendered.contains("--desired-outcome") && !rendered.contains("--owner"),
            "the removed decisions are gone: {rendered}"
        );
        assert!(
            rendered.contains("wh dash") && rendered.contains("--action agree"),
            "both routes are offered: {rendered}"
        );
        assert!(
            rendered.contains("Nothing is shared, published or"),
            "the footprint is stated: {rendered}"
        );
        assert!(rendered.contains("wh change --accept"), "{rendered}");
        assert!(!rendered.contains("Needs: Provide mission."), "{rendered}");
    }

    fn envelope(
        workflow: &str,
        state: ServiceState,
        summary: &str,
        data: serde_json::Value,
    ) -> ServiceResponse {
        ServiceResponse {
            schema: crate::service::RESPONSE_SCHEMA.into(),
            schema_version: 1,
            request_id: "progress".into(),
            workflow: workflow.into(),
            state,
            summary: summary.into(),
            required_snapshot: None,
            evidence: Vec::new(),
            blocking_questions: Vec::new(),
            permitted_actions: vec!["wh check".into()],
            data,
        }
    }

    #[test]
    fn a_person_without_an_agreement_is_taken_to_the_guided_onboarding() {
        let fresh = envelope(
            "init",
            ServiceState::NeedsInput,
            "Inspection is complete and read-only.",
            json!({"read_only": true, "progress": {"missing_decisions": ["mission"]}}),
        );
        assert!(needs_onboarding(&fresh));

        let established = envelope(
            "init",
            ServiceState::NeedsInput,
            "The agreement is installed locally.",
            json!({"read_only": true, "progress": {"missing_decisions": []}}),
        );
        assert!(!needs_onboarding(&established));
        let mut other = fresh.clone();
        other.workflow = "dash".into();
        assert!(!needs_onboarding(&other));
    }

    #[test]
    fn human_check_output_keeps_each_finding_actionable() {
        let response = ServiceResponse {
            schema: crate::service::RESPONSE_SCHEMA.into(),
            schema_version: 1,
            request_id: "human-parity".into(),
            workflow: "check".into(),
            state: ServiceState::Violated,
            summary: "One rule failed.".into(),
            required_snapshot: None,
            evidence: Vec::new(),
            blocking_questions: Vec::new(),
            permitted_actions: vec!["repair, then wh check --rule team.lowercase-functions".into()],
            data: json!({"report": {"results": [{"findings": [{
                "file": "src/app.py",
                "line": 7,
                "rule_id": "team.lowercase-functions",
                "observed": "ReadConfig",
                "expected": "Use a lowercase function name.",
                "rationale": "The accepted convention requires it.",
                "repair_direction": "Rename the function.",
                "recheck_command": "wh check --json"
            }]}]}}),
        };

        let rendered = render::render(&response);
        for expected in [
            "Next: repair, then wh check --rule team.lowercase-functions",
            "Finding: src/app.py:7 [team.lowercase-functions]",
            "Expected: Use a lowercase function name.",
            "Repair: Rename the function.",
            "Recheck: wh check --json",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected}:\n{rendered}"
            );
        }
    }
}
