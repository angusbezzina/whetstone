//! Rule fixtures: a rule's own examples run against its own enforcer, and
//! the rule's proof state from what they did.
//!
//! An AST rule's example is source text: it is parsed in memory and the
//! rule's query runs over it through the same path the gate uses, so nothing
//! is spawned and nothing is written. A command rule's example runs the
//! rule's command in a scratch copy of a fixture directory (or, for a script
//! that reads `WH_PATHS`, of the example's input at its path) under the
//! private state root; the report is kept there as evidence for the rule's
//! digest and the fixtures' digest, and a read never runs a command.
//!
//! Proof states are computed, never stored in the rulebook, and only
//! `proven` reads as good.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ast::{self, AstLang};
use crate::domain::{Enforcer, ExampleVerdict, RecordId, Rule, RuleExample};
use crate::gates::{self, FileSet, GateContext, GateState, RunMode, Source};
use crate::layout::ProjectLayout;

/// A command fixture runs a small project; it is bounded tighter than a gate.
pub const FIXTURE_TIMEOUT: Duration = Duration::from_secs(180);

/// What the enforcer said about one example.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Actual {
    Pass,
    Flag,
    /// The enforcer reached no verdict: the input did not parse, the tool is
    /// missing, the command timed out or said so (exit 69).
    Unknown,
}

impl Actual {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Flag => "flag",
            Self::Unknown => "unknown",
        }
    }
}

/// Whether a rule's examples prove it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProofState {
    /// At least one flag and one pass example ran, and every example held.
    Proven,
    /// An example's actual verdict differs from the one it expects.
    Failing,
    /// No runnable example, or examples of only one kind.
    NoEvidence,
    /// The enforcer could not reach a verdict on an example here.
    Unknown,
    /// Command fixtures exist, but no evidence for this version of the rule.
    NotRun,
    /// A rubric: a host judges it, so Whetstone never proves it.
    JudgedByHost,
}

impl ProofState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Proven => "proven",
            Self::Failing => "failing",
            Self::NoEvidence => "no_evidence",
            Self::Unknown => "unknown",
            Self::NotRun => "not_run",
            Self::JudgedByHost => "judged_by_host",
        }
    }

    pub fn is_proven(self) -> bool {
        self == Self::Proven
    }
}

/// One example, expected against actual.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExampleRun {
    /// The example's position in the rule's list.
    pub index: usize,
    pub expected: ExampleVerdict,
    pub actual: Actual,
    /// Whether the actual verdict is the expected one.
    pub holds: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixture: Option<String>,
    /// Where the enforcer flagged it (`path:line`), for a flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// What the enforcer flagged there, for a flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched: Option<String>,
    /// The example's own reason.
    pub reason: String,
    /// What happened, in one sentence.
    pub detail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofCounts {
    /// Examples the rule holds.
    pub examples: usize,
    /// Examples that could run.
    pub run: usize,
    pub held: usize,
    pub failing: usize,
    pub unknown: usize,
}

/// A rule's fixtures and its proof state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixtureReport {
    pub rule: String,
    pub state: ProofState,
    pub summary: String,
    pub counts: ProofCounts,
    pub examples: Vec<ExampleRun>,
    /// The command that runs this rule's fixtures.
    pub command: String,
    /// For a command rule: the evidence file this report was read from or
    /// written to, under the private state root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
}

/// The command that runs a rule's fixtures.
pub fn rerun_command(id: &str) -> String {
    format!("wh check --fixtures --rule {id}")
}

/// The flags that give `rule` the kinds of example it has none of, in the
/// form its enforcer runs: source text for an AST query, text at a path for
/// a `whetstone/checks/` script, and a small project for any other command.
/// `append` keeps the examples a rule in the rulebook has; fixture flags
/// always replace them, so there both kinds are named.
pub fn example_flags(rule: &Rule, append: bool) -> String {
    let script = rule.enforcer.is_script();
    let text = script || matches!(rule.enforcer, Enforcer::Ast { .. });
    let missing = rule.missing_examples();
    let kinds = [ExampleVerdict::Flag, ExampleVerdict::Pass]
        .into_iter()
        .filter(|kind| {
            if text {
                missing.is_empty() || missing.contains(kind)
            } else {
                append
                    || !rule
                        .examples
                        .iter()
                        .any(|example| example.expected == *kind && example.fixture.is_some())
            }
        });
    let add = if append { "add-" } else { "" };
    kinds
        .map(|kind| {
            let kind = verdict_label(kind);
            if !text {
                return format!("--{kind}-fixture '<directory it must {kind}>'");
            }
            let path = if script {
                format!(" --{kind}-path '<file>'")
            } else {
                String::new()
            };
            format!("--{add}{kind}-example '<code it must {kind}>'{path}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The command that proves a rule in the rulebook: the kinds of example it
/// has none of.
pub fn prove_command(id: &str, rule: &Rule) -> String {
    format!(
        "wh change --kind rule --record-id {id} {}",
        example_flags(rule, true)
    )
}

/// Whether `example` can run against `rule`'s enforcer: every AST example
/// can; a command rule's example needs a fixture directory, or a path for a
/// script that reads `WH_PATHS`.
pub fn runnable(rule: &Rule, example: &RuleExample) -> bool {
    match rule.enforcer {
        Enforcer::Ast { .. } => true,
        _ => example.fixture.is_some() || (rule.enforcer.is_script() && example.path.is_some()),
    }
}

/// Whether the rule's fixtures run a command (so they run only on request,
/// and a read shows their last evidence).
pub fn runs_a_command(rule: &Rule) -> bool {
    !matches!(rule.enforcer, Enforcer::Ast { .. })
        && rule.examples.iter().any(|example| runnable(rule, example))
}

static SCRATCH_SEQ: AtomicU64 = AtomicU64::new(0);

/// Run every fixture of `rule`: AST examples in memory, command examples in
/// a scratch directory. A command rule's report is kept as evidence.
pub fn run(layout: &ProjectLayout, id: &RecordId, rule: &Rule, digest: &str) -> FixtureReport {
    run_with_jobs(layout, id, rule, digest, crate::execution::default_jobs())
}

/// Run every fixture of `rule` with at most `jobs` concurrent command examples.
pub fn run_with_jobs(
    layout: &ProjectLayout,
    id: &RecordId,
    rule: &Rule,
    digest: &str,
    jobs: usize,
) -> FixtureReport {
    run_many(layout, &[(id, rule, digest)], jobs)
        .into_iter()
        .next()
        .expect("one rule produces one report")
}

/// Run the fixtures of every rule in `rules` under a single `jobs` concurrency
/// budget, parallelizing both across rules and across independent command
/// examples while returning reports strictly in `rules` order (and examples in
/// each rule's example index order).
pub fn run_many(
    layout: &ProjectLayout,
    rules: &[(&RecordId, &Rule, &str)],
    jobs: usize,
) -> Vec<FixtureReport> {
    if rules.is_empty() {
        return Vec::new();
    }
    enum WorkUnit<'a> {
        Ast {
            rule_idx: usize,
            query: &'a str,
            language: Option<&'a str>,
        },
        CommandExample {
            rule_idx: usize,
            example_idx: usize,
            example: &'a RuleExample,
        },
    }
    enum WorkOutput {
        Report(usize, FixtureReport),
        Example(usize, ExampleRun),
    }

    let mut reports: Vec<Option<FixtureReport>> = vec![None; rules.len()];
    let mut command_examples: Vec<Vec<ExampleRun>> = vec![Vec::new(); rules.len()];
    let mut units = Vec::new();

    for (rule_idx, (id, rule, _)) in rules.iter().enumerate() {
        match &rule.enforcer {
            Enforcer::Rubric { .. } => {
                reports[rule_idx] = Some(judged(id.as_str(), rule));
            }
            Enforcer::Ast { query, language } => {
                units.push(WorkUnit::Ast {
                    rule_idx,
                    query,
                    language: language.as_deref(),
                });
            }
            _ => {
                for (example_idx, example) in rule.examples.iter().enumerate() {
                    if runnable(rule, example) {
                        units.push(WorkUnit::CommandExample {
                            rule_idx,
                            example_idx,
                            example,
                        });
                    }
                }
            }
        }
    }

    let outputs = crate::execution::run_in_parallel(&units, jobs, |unit| match unit {
        WorkUnit::Ast {
            rule_idx,
            query,
            language,
        } => {
            let (id, rule, _) = rules[*rule_idx];
            WorkOutput::Report(
                *rule_idx,
                run_ast_examples(id.as_str(), rule, query, *language),
            )
        }
        WorkUnit::CommandExample {
            rule_idx,
            example_idx,
            example,
        } => {
            let (id, rule, _) = rules[*rule_idx];
            WorkOutput::Example(
                *rule_idx,
                command_example(layout, id, rule, *example_idx, example),
            )
        }
    });

    for output in outputs {
        match output {
            WorkOutput::Report(rule_idx, report) => reports[rule_idx] = Some(report),
            WorkOutput::Example(rule_idx, example_run) => {
                command_examples[rule_idx].push(example_run);
            }
        }
    }

    for (rule_idx, (id, rule, digest)) in rules.iter().enumerate() {
        if reports[rule_idx].is_some() {
            continue;
        }
        let runs = std::mem::take(&mut command_examples[rule_idx]);
        let mut report = summarise(id.as_str(), rule, runs);
        if runs_a_command(rule) {
            let path = evidence_path(layout, rule, digest);
            report.evidence = Some(path.display().to_string());
            if let Ok(text) = serde_json::to_vec_pretty(&report) {
                let _ = write_atomic(&path, &text);
            }
        }
        reports[rule_idx] = Some(report);
    }

    reports
        .into_iter()
        .map(|report| report.expect("every rule produced a report"))
        .collect()
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let seq = SCRATCH_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("fixture");
    let tmp = path.with_file_name(format!(".{name}.{}.{seq}.tmp", std::process::id()));
    if let Err(error) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }
    if let Err(error) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }
    Ok(())
}

/// What a read shows, spawning nothing: AST fixtures run in memory; a
/// command rule's fixtures are read from the evidence for this version of
/// the rule and its fixtures, and are `not_run` without it.
pub fn read(layout: &ProjectLayout, id: &RecordId, rule: &Rule, digest: &str) -> FixtureReport {
    match &rule.enforcer {
        Enforcer::Rubric { .. } => judged(id.as_str(), rule),
        Enforcer::Ast { query, language } => {
            run_ast_examples(id.as_str(), rule, query, language.as_deref())
        }
        _ if !runs_a_command(rule) => summarise(id.as_str(), rule, Vec::new()),
        _ => {
            let path = evidence_path(layout, rule, digest);
            let stored = std::fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<FixtureReport>(&bytes).ok())
                .filter(|report| report.rule == id.as_str());
            match stored {
                Some(mut report) => {
                    report.evidence = Some(path.display().to_string());
                    report
                }
                None => {
                    let runnable_count = rule
                        .examples
                        .iter()
                        .filter(|example| runnable(rule, example))
                        .count();
                    FixtureReport {
                        rule: id.as_str().to_string(),
                        state: ProofState::NotRun,
                        summary: format!(
                            "{runnable_count} command fixture(s) have no evidence for this version of the rule; run {}.",
                            rerun_command(id.as_str())
                        ),
                        counts: ProofCounts {
                            examples: rule.examples.len(),
                            ..ProofCounts::default()
                        },
                        examples: Vec::new(),
                        command: rerun_command(id.as_str()),
                        evidence: None,
                    }
                }
            }
        }
    }
}

/// A rubric rule's proof: its examples are the host's to judge, so it is
/// never proven here, whatever they say.
fn judged(id: &str, rule: &Rule) -> FixtureReport {
    let examples = match &rule.enforcer {
        Enforcer::Rubric { criteria, .. } => criteria
            .iter()
            .map(|criterion| criterion.examples.len())
            .sum(),
        _ => 0,
    };
    FixtureReport {
        rule: id.to_string(),
        state: ProofState::JudgedByHost,
        summary: format!(
            "A rubric is judged by the host; its {examples} example(s) guide the judge, and Whetstone never reports it proven."
        ),
        counts: ProofCounts {
            examples,
            ..ProofCounts::default()
        },
        examples: Vec::new(),
        command: rerun_command(id),
        evidence: None,
    }
}

/// Run an AST rule's examples in memory: no process, no file.
pub fn run_ast(id: &str, rule: &Rule) -> FixtureReport {
    match &rule.enforcer {
        Enforcer::Rubric { .. } => judged(id, rule),
        Enforcer::Ast { query, language } => run_ast_examples(id, rule, query, language.as_deref()),
        _ => summarise(id, rule, Vec::new()),
    }
}

fn run_ast_examples(id: &str, rule: &Rule, query: &str, language: Option<&str>) -> FixtureReport {
    let runs = rule
        .examples
        .iter()
        .enumerate()
        .map(|(index, example)| ast_example(rule, query, language, index, example))
        .collect();
    summarise(id, rule, runs)
}

fn extension_language(path: &str) -> Option<AstLang> {
    path.rsplit_once('.')
        .and_then(|(_, extension)| AstLang::from_extension(extension))
}

fn extension(lang: AstLang) -> &'static str {
    match lang {
        AstLang::Rust => "rs",
        AstLang::TypeScript => "tsx",
        AstLang::Python => "py",
    }
}

/// The language an example is parsed as: its path's, else the rule's, else
/// the one its paths name, else the only one the query compiles for.
fn example_language(
    rule: &Rule,
    query: &str,
    language: Option<&str>,
    example: &RuleExample,
) -> Result<AstLang, String> {
    if let Some(lang) = example.path.as_deref().and_then(extension_language) {
        return Ok(lang);
    }
    if let Some(name) = language {
        return AstLang::from_str(name)
            .ok_or_else(|| format!("{name} is not a language the AST enforcer parses"));
    }
    if let Some(lang) = rule
        .paths
        .iter()
        .find_map(|path| extension_language(path.trim_end_matches(['*', '/'])))
    {
        return Ok(lang);
    }
    let compiles = [AstLang::Rust, AstLang::TypeScript, AstLang::Python]
        .into_iter()
        .filter(|lang| ast::compile_query(*lang, query).is_ok())
        .collect::<Vec<_>>();
    match compiles.as_slice() {
        [only] => Ok(*only),
        [] => Err("the query compiles for no language the AST enforcer parses".into()),
        _ => Err(
            "the example names no path and the rule no language, so its language is unknown; give the example a path such as src/example.rs"
                .into(),
        ),
    }
}

fn ast_example(
    rule: &Rule,
    query: &str,
    language: Option<&str>,
    index: usize,
    example: &RuleExample,
) -> ExampleRun {
    let mut run = ExampleRun {
        index,
        expected: example.expected,
        actual: Actual::Unknown,
        holds: false,
        path: example.path.clone(),
        fixture: None,
        location: None,
        matched: None,
        reason: example.reason.clone(),
        detail: String::new(),
    };
    let lang = match example_language(rule, query, language, example) {
        Ok(lang) => lang,
        Err(reason) => {
            run.detail = reason;
            return run;
        }
    };
    let path = example
        .path
        .clone()
        .unwrap_or_else(|| format!("example.{}", extension(lang)));
    let files = FileSet::from_contents(
        Source::WorkingTree,
        BTreeMap::from([(path.clone(), example.input.clone().into_bytes())]),
    );
    // Without a path the example says nothing about scope, so it is read
    // whatever the rule's paths say; with one, scope is part of the proof.
    let scoped = example.path.is_some();
    // The gate's own query path, with the example's language when the rule
    // names none, so a query is never compiled for a language it skips.
    let named = language.unwrap_or(lang.as_str());
    match gates::ast::run_query(&files, query, Some(named), |candidate| {
        !scoped || rule.applies_to(candidate)
    }) {
        Err(error) => run.detail = format!("The query is not usable: {error}"),
        Ok(found) if found.files_checked == 0 && scoped && !rule.applies_to(&path) => {
            run.actual = Actual::Pass;
            run.detail = format!("{path} is outside the rule's paths, so the rule never reads it.");
        }
        Ok(found) if found.files_checked == 0 => {
            run.actual = Actual::Pass;
            run.detail = format!(
                "The rule reads no {} file, so it never reads {path}.",
                named
            );
        }
        Ok(found) => {
            let broken =
                ast::parse(lang, &example.input).map_or(true, |tree| tree.root_node().has_error());
            match found.failures.first() {
                Some(first) => {
                    run.actual = Actual::Flag;
                    run.location = Some(first.location.clone());
                    run.matched = Some(first.message.clone());
                    run.detail = format!(
                        "The query matched {} time(s), first at {}.",
                        found.failures.len(),
                        first.location
                    );
                }
                None if broken => {
                    run.detail = format!(
                        "The input does not parse as {}, so finding no match proves nothing; make it a complete snippet.",
                        lang.as_str()
                    );
                }
                None => {
                    run.actual = Actual::Pass;
                    run.detail = "The query matched nothing.".into();
                }
            }
        }
    }
    run.holds = holds(run.expected, run.actual);
    run
}

fn holds(expected: ExampleVerdict, actual: Actual) -> bool {
    matches!(
        (expected, actual),
        (ExampleVerdict::Pass, Actual::Pass) | (ExampleVerdict::Flag, Actual::Flag)
    )
}

/// Run one command example in a scratch directory under the state root,
/// removed afterwards.
fn command_example(
    layout: &ProjectLayout,
    id: &RecordId,
    rule: &Rule,
    index: usize,
    example: &RuleExample,
) -> ExampleRun {
    let mut run = ExampleRun {
        index,
        expected: example.expected,
        actual: Actual::Unknown,
        holds: false,
        path: example.path.clone(),
        fixture: example.fixture.clone(),
        location: None,
        matched: None,
        reason: example.reason.clone(),
        detail: String::new(),
    };
    let root = layout.project_root();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let seq = SCRATCH_SEQ.fetch_add(1, Ordering::Relaxed);
    let run_id = format!(
        "fixture-{}",
        &hex(format!(
            "{}\0{index}\0{}\0{nanos}\0{seq}",
            id.as_str(),
            std::process::id()
        )
        .as_bytes())[..12]
    );
    let scratch = layout.state_root().join("fixtures").join(&run_id);
    let tree = scratch.join("tree");
    let evidence = scratch.join("evidence");
    let prepared = prepare(root, rule, example, &tree);
    run.detail = match prepared {
        Err(reason) => reason,
        Ok(paths) => {
            let files = FileSet::working(&tree, &paths);
            let context = GateContext {
                project_root: &tree,
                run_dir: &evidence,
                run_id: &run_id,
                timeout: FIXTURE_TIMEOUT,
                files: &files,
                changed: &[],
                mode: RunMode::All,
                base: None,
            };
            let outcome = gates::run_gate(&context, id, rule);
            run.actual = match outcome.state {
                GateState::Pass => Actual::Pass,
                GateState::Fail => Actual::Flag,
                GateState::Unknown => Actual::Unknown,
            };
            if let Some(first) = outcome.failures.first() {
                run.location = Some(first.location.clone());
                run.matched = Some(first.message.chars().take(160).collect());
            }
            outcome.summary
        }
    };
    let _ = std::fs::remove_dir_all(&scratch);
    run.holds = holds(run.expected, run.actual);
    run
}

/// Lay out the example's tree: the fixture directory, the example's input
/// at its path when it has no fixture, and the files the command needs from
/// the repository (a script under `whetstone/checks/`). Returns the files
/// in it, repository-relative.
fn prepare(
    root: &Path,
    rule: &Rule,
    example: &RuleExample,
    tree: &Path,
) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(tree).map_err(|error| format!("no scratch directory: {error}"))?;
    if let Some(fixture) = &example.fixture {
        let source = root.join(fixture.trim_end_matches('/'));
        if !source.is_dir() {
            return Err(format!(
                "The fixture directory {fixture} does not exist in the repository."
            ));
        }
        copy_tree(&source, tree)?;
    } else if let Some(path) = &example.path {
        let target = tree.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(&target, &example.input).map_err(|error| error.to_string())?;
    }
    let mut needed = Vec::new();
    if let Some(command) = rule.enforcer.command() {
        if let Ok(sequences) = gates::parse_command(command) {
            needed = crate::probe::required_files(&sequences);
        }
    }
    for path in needed {
        let target = tree.join(&path);
        let source = root.join(&path);
        if target.exists() || !source.is_file() {
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::copy(&source, &target).map_err(|error| error.to_string())?;
    }
    Ok(files_under(tree))
}

fn copy_tree(source: &Path, target: &Path) -> Result<(), String> {
    for entry in walkdir::WalkDir::new(source).follow_links(false) {
        let entry = entry.map_err(|error| error.to_string())?;
        let Ok(relative) = entry.path().strip_prefix(source) else {
            continue;
        };
        let destination = target.join(relative);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&destination).map_err(|error| error.to_string())?;
        } else if entry.file_type().is_file() {
            std::fs::copy(entry.path(), &destination).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn files_under(tree: &Path) -> Vec<String> {
    let mut files = walkdir::WalkDir::new(tree)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| {
            entry
                .path()
                .strip_prefix(tree)
                .ok()
                .map(|path| path.to_string_lossy().replace('\\', "/"))
        })
        .collect::<Vec<_>>();
    files.sort();
    files
}

fn hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// A digest of everything a command rule's fixtures read: each runnable
/// example, its fixture directory's files and the repository files the
/// command needs.
pub fn fixture_digest(root: &Path, rule: &Rule) -> String {
    let mut hasher = Sha256::new();
    for (index, example) in rule.examples.iter().enumerate() {
        if !runnable(rule, example) {
            continue;
        }
        hasher.update(format!(
            "{index}\0{:?}\0{:?}\0",
            example.path, example.fixture
        ));
        hasher.update(example.input.as_bytes());
        if let Some(fixture) = &example.fixture {
            let directory = root.join(fixture.trim_end_matches('/'));
            for path in files_under(&directory) {
                hasher.update(path.as_bytes());
                hasher.update(std::fs::read(directory.join(&path)).unwrap_or_default());
            }
        }
    }
    if let Some(Ok(sequences)) = rule.enforcer.command().map(gates::parse_command) {
        for path in crate::probe::required_files(&sequences) {
            hasher.update(path.as_bytes());
            hasher.update(std::fs::read(root.join(&path)).unwrap_or_default());
        }
    }
    format!("{:x}", hasher.finalize())
}

/// Where a command rule's fixture evidence is kept: keyed by the rule's
/// digest and its fixtures' digest, so a change to either is `not_run`.
fn evidence_path(layout: &ProjectLayout, rule: &Rule, digest: &str) -> PathBuf {
    let rule_key = digest.trim_start_matches("sha256:");
    let fixtures = fixture_digest(layout.project_root(), rule);
    layout.state_root().join("fixtures").join(format!(
        "{}-{}.json",
        &rule_key[..rule_key.len().min(24)],
        &fixtures[..24]
    ))
}

fn summarise(id: &str, rule: &Rule, examples: Vec<ExampleRun>) -> FixtureReport {
    let counts = ProofCounts {
        examples: rule.examples.len(),
        run: examples.len(),
        held: examples.iter().filter(|run| run.holds).count(),
        failing: examples
            .iter()
            .filter(|run| !run.holds && run.actual != Actual::Unknown)
            .count(),
        unknown: examples
            .iter()
            .filter(|run| run.actual == Actual::Unknown)
            .count(),
    };
    let held = |verdict: ExampleVerdict| {
        examples
            .iter()
            .any(|run| run.holds && run.expected == verdict)
    };
    let (state, summary) = if examples.is_empty() {
        let why = if rule.examples.is_empty() {
            "The rule has no examples".to_string()
        } else {
            format!(
                "None of the rule's {} example(s) can run against a {} enforcer (a command rule's example needs a fixture directory, or a path for a script)",
                rule.examples.len(),
                rule.enforcer.kind()
            )
        };
        (
            ProofState::NoEvidence,
            format!("{why}, so nothing proves it catches what it should."),
        )
    } else if counts.failing > 0 {
        let first = examples
            .iter()
            .find(|run| !run.holds && run.actual != Actual::Unknown)
            .expect("counted");
        (
            ProofState::Failing,
            format!(
                "{} of {} example(s) did not do what they expect: example {} expects {} and the enforcer said {}.",
                counts.failing,
                counts.run,
                first.index + 1,
                verdict_label(first.expected),
                first.actual.label()
            ),
        )
    } else if counts.unknown > 0 {
        let first = examples
            .iter()
            .find(|run| run.actual == Actual::Unknown)
            .expect("counted");
        (
            ProofState::Unknown,
            format!(
                "The enforcer reached no verdict on {} example(s); example {}: {}",
                counts.unknown,
                first.index + 1,
                first.detail
            ),
        )
    } else if !held(ExampleVerdict::Flag) || !held(ExampleVerdict::Pass) {
        let missing = if held(ExampleVerdict::Flag) {
            "pass"
        } else {
            "flag"
        };
        (
            ProofState::NoEvidence,
            format!(
                "Every example held, but a proof needs a flag and a pass example; add a {missing} example."
            ),
        )
    } else {
        (
            ProofState::Proven,
            format!(
                "All {} example(s) did what they expect: the rule flags what it should and passes what it should.",
                counts.run
            ),
        )
    };
    FixtureReport {
        rule: id.to_string(),
        state,
        summary,
        counts,
        examples,
        command: rerun_command(id),
        evidence: None,
    }
}

pub fn verdict_label(verdict: ExampleVerdict) -> &'static str {
    match verdict {
        ExampleVerdict::Pass => "pass",
        ExampleVerdict::Flag => "flag",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ast_rule(query: &str, language: Option<&str>, examples: serde_json::Value) -> Rule {
        let mut enforcer = json!({"kind": "ast", "query": query});
        if let Some(language) = language {
            enforcer["language"] = json!(language);
        }
        serde_json::from_value(json!({
            "schema": "whetstone.rule.v2",
            "statement": "A rule.",
            "rationale": "Because.",
            "strength": "must",
            "enforcer": enforcer,
            "examples": examples,
            "source": {"kind": "owner"},
        }))
        .expect("rule")
    }

    const RUST_DBG: &str =
        r#"((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))"#;
    const TS_ANY: &str = r#"((predefined_type) @match (#eq? @match "any"))"#;
    const PY_PRINT: &str = r#"((call function: (identifier) @name) @match (#eq? @name "print"))"#;

    #[test]
    fn a_rule_whose_examples_hold_is_proven_in_each_language() {
        for (query, language, flag, pass, path) in [
            (
                RUST_DBG,
                Some("rust"),
                "fn f() { dbg!(1); }\n",
                "fn f() { println!(\"1\"); }\n",
                "src/lib.rs",
            ),
            (
                TS_ANY,
                Some("typescript"),
                "let x: any = 1;\n",
                "let x: number = 1;\n",
                "src/a.ts",
            ),
            (
                PY_PRINT,
                Some("python"),
                "print(1)\n",
                "log(1)\n",
                "app/main.py",
            ),
        ] {
            let rule = ast_rule(
                query,
                language,
                json!([
                    {"input": flag, "expected": "flag", "reason": "It flags.", "path": path},
                    {"input": pass, "expected": "pass", "reason": "It passes."},
                ]),
            );
            let report = run_ast("rule.case", &rule);
            assert_eq!(report.state, ProofState::Proven, "{report:#?}");
            assert_eq!(report.counts.held, 2);
            assert_eq!(report.examples[0].actual, Actual::Flag);
            assert_eq!(
                report.examples[0].location.as_deref(),
                Some(format!("{path}:1").as_str())
            );
            assert_eq!(report.command, "wh check --fixtures --rule rule.case");
        }
    }

    #[test]
    fn an_example_the_query_gets_wrong_is_failing() {
        for (query, language, wrong) in [
            (RUST_DBG, "rust", "fn f() { todo!(); }\n"),
            (TS_ANY, "typescript", "let x: string = 'a';\n"),
            (PY_PRINT, "python", "log(1)\n"),
        ] {
            let rule = ast_rule(
                query,
                Some(language),
                json!([{"input": wrong, "expected": "flag", "reason": "Should flag."}]),
            );
            let report = run_ast("rule.case", &rule);
            assert_eq!(report.state, ProofState::Failing, "{report:#?}");
            assert_eq!(report.examples[0].actual, Actual::Pass);
            assert!(!report.examples[0].holds);
        }
    }

    #[test]
    fn no_examples_or_one_kind_only_is_no_evidence() {
        let none = ast_rule(RUST_DBG, Some("rust"), json!([]));
        assert_eq!(run_ast("rule.case", &none).state, ProofState::NoEvidence);
        let flag_only = ast_rule(
            RUST_DBG,
            Some("rust"),
            json!([{"input": "fn f() { dbg!(1); }", "expected": "flag", "reason": "Flags."}]),
        );
        let report = run_ast("rule.case", &flag_only);
        assert_eq!(report.state, ProofState::NoEvidence);
        assert!(
            report.summary.contains("add a pass example"),
            "{}",
            report.summary
        );
    }

    #[test]
    fn an_unusable_query_or_unparsable_input_is_unknown_never_a_pass() {
        let unusable = ast_rule(
            "(no_such_node) @match",
            Some("python"),
            json!([{"input": "x = 1\n", "expected": "pass", "reason": "Fine."}]),
        );
        let report = run_ast("rule.case", &unusable);
        assert_eq!(report.state, ProofState::Unknown, "{report:#?}");
        let broken = ast_rule(
            TS_ANY,
            Some("typescript"),
            json!([
                {"input": "let x: any = 1;", "expected": "flag", "reason": "Flags."},
                {"input": "let = = ;; {", "expected": "pass", "reason": "Broken."}
            ]),
        );
        let report = run_ast("rule.case", &broken);
        assert_eq!(report.state, ProofState::Unknown, "{report:#?}");
        assert_eq!(report.examples[1].actual, Actual::Unknown);
        assert!(report.examples[1].detail.contains("does not parse"));
    }

    #[test]
    fn an_example_outside_the_rules_paths_passes_so_scope_is_proven_too() {
        let mut rule = ast_rule(
            RUST_DBG,
            Some("rust"),
            json!([
                {"input": "fn f() { dbg!(1); }\n", "expected": "flag", "reason": "In scope.", "path": "src/lib.rs"},
                {"input": "fn f() { dbg!(1); }\n", "expected": "pass", "reason": "Tests may.", "path": "tests/a.rs"}
            ]),
        );
        rule.paths = vec!["src/**".into()];
        let report = run_ast("rule.case", &rule);
        assert_eq!(report.state, ProofState::Proven, "{report:#?}");
        assert!(report.examples[1]
            .detail
            .contains("outside the rule's paths"));
    }

    #[test]
    fn the_language_comes_from_the_path_then_the_rule_then_the_query() {
        // No language and no path: the query names a node only Python has.
        let rule = ast_rule(
            "((list_comprehension) @match)",
            None,
            json!([
                {"input": "x = [a for a in b]\n", "expected": "flag", "reason": "A comprehension."},
                {"input": "def f():\n    pass\n", "expected": "pass", "reason": "Plain."}
            ]),
        );
        assert_eq!(run_ast("rule.case", &rule).state, ProofState::Proven);
    }

    #[cfg(unix)]
    fn init_git_repo() -> (tempfile::TempDir, ProjectLayout) {
        let temp = tempfile::tempdir().expect("tempdir");
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(temp.path())
            .args(["init", "--quiet"])
            .status()
            .expect("git init");
        assert!(status.success(), "git init failed");
        let layout = ProjectLayout::resolve(temp.path()).expect("layout");
        (temp, layout)
    }

    #[cfg(unix)]
    fn command_rule(command: &str, examples: serde_json::Value) -> Rule {
        serde_json::from_value(json!({
            "schema": "whetstone.rule.v2",
            "statement": "A command rule.",
            "rationale": "Because.",
            "strength": "must",
            "enforcer": {"kind": "validator", "command": command},
            "examples": examples,
            "source": {"kind": "owner"},
        }))
        .expect("rule")
    }

    #[cfg(unix)]
    #[test]
    fn parallel_fixture_runs_match_serial_ordering_and_respect_jobs_bound() {
        let (temp, layout) = init_git_repo();
        let root = temp.path();
        let tracker = root.join(".tracker");
        let active_dir = tracker.join("active");
        let counts_log = tracker.join("counts.log");
        std::fs::create_dir_all(&active_dir).expect("active dir");
        std::fs::create_dir_all(root.join("whetstone/checks")).expect("checks dir");

        // Script records concurrent execution count, sleeps per input delay, and
        // fails iff the file contains "BAD".
        let script = format!(
            r#"#!/bin/sh
set -eu
target=$(head -n 1 "$WH_PATHS")
delay=$(head -n 1 "$target")
marker="{active}/$$"
: > "$marker"
count=$(ls -1 "{active}" | wc -l | tr -d ' ')
printf '%s\n' "$count" >> "{log}"
sleep "$delay"
rm -f "$marker"
if grep -q "BAD" "$target"; then
    printf '%s:1: bad token\n' "$target"
    exit 1
fi
exit 0
"#,
            active = active_dir.display(),
            log = counts_log.display(),
        );
        std::fs::write(root.join("whetstone/checks/check.sh"), script).expect("write script");

        let mut owned_rules = Vec::new();
        for idx in 0..4usize {
            let id = RecordId::new(format!("rule.cmd-{idx}")).expect("id");
            // Earlier rules sleep longer so later ones finish first under parallelism.
            let delay = format!("0.0{}", 9 - idx * 2);
            let rule = command_rule(
                "sh whetstone/checks/check.sh",
                json!([
                    {"input": format!("{delay}\nBAD\n"), "expected": "flag", "reason": "Flags.", "path": format!("src/f{idx}_bad.txt")},
                    {"input": format!("{delay}\nOK\n"), "expected": "pass", "reason": "Passes.", "path": format!("src/f{idx}_ok.txt")},
                ]),
            );
            let digest = format!("sha256:{idx:064x}");
            owned_rules.push((id, rule, digest));
        }

        let specs = owned_rules
            .iter()
            .map(|(id, rule, digest)| (id, rule, digest.as_str()))
            .collect::<Vec<_>>();

        let serial = run_many(&layout, &specs, 1);
        let _ = std::fs::remove_file(&counts_log);

        let parallel = run_many(&layout, &specs, 3);

        // Strip elapsed seconds from pass summaries before comparing exact output shape.
        let normalize = |reports: &[FixtureReport]| {
            reports
                .iter()
                .map(|r| {
                    let examples = r
                        .examples
                        .iter()
                        .map(|e| {
                            (
                                e.index,
                                e.expected,
                                e.actual,
                                e.holds,
                                e.path.clone(),
                                e.location.clone(),
                                e.matched.clone(),
                            )
                        })
                        .collect::<Vec<_>>();
                    (
                        r.rule.clone(),
                        r.state,
                        r.summary.clone(),
                        r.counts.clone(),
                        examples,
                        r.evidence.clone(),
                    )
                })
                .collect::<Vec<_>>()
        };

        assert_eq!(normalize(&parallel), normalize(&serial));
        for report in &parallel {
            assert_eq!(report.state, ProofState::Proven);
            assert_eq!(report.examples.len(), 2);
            assert_eq!(report.examples[0].index, 0);
            assert_eq!(report.examples[1].index, 1);
            let evidence = report.evidence.as_deref().expect("evidence path");
            let parsed: FixtureReport =
                serde_json::from_slice(&std::fs::read(evidence).expect("read evidence"))
                    .expect("valid json evidence");
            assert_eq!(parsed.rule, report.rule);
        }

        // Verify no stray .tmp files were left in the fixtures evidence dir.
        let fixtures_dir = layout.state_root().join("fixtures");
        for entry in std::fs::read_dir(&fixtures_dir)
            .expect("fixtures dir")
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(!name.ends_with(".tmp"), "stray temp file: {name}");
        }

        // Verify concurrency reached >= 2 and never exceeded jobs (3).
        let recorded = std::fs::read_to_string(&counts_log)
            .expect("counts log")
            .lines()
            .filter_map(|line| line.trim().parse::<usize>().ok())
            .collect::<Vec<_>>();
        let peak = recorded.iter().copied().max().unwrap_or(0);
        assert!(peak >= 2, "expected concurrent fixture runs, peak={peak}");
        assert!(
            peak <= 3,
            "concurrency exceeded jobs bound (3), peak={peak}"
        );
    }
}
