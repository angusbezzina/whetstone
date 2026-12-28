//! Zero-DB Git history backtesting for fast, content-pure rules (`ast` and
//! `whetstone/checks/` scripts — the `Enforcer::runs_staged()` set).
//!
//! Walks up to `MAX_HISTORY_COMMITS` commits on `HEAD` strictly read-only via
//! `git log` and `git cat-file --batch` (never touching or checking out the
//! working tree) to measure scope activity, historical flag rate, and match
//! survival vs. fix-churn.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;

use crate::domain::{Enforcer, RecordId, Rule};
use crate::gates::{ArtifactFailure, FileSet, Source};

/// Safe upper bound on commits walked in a single replay.
pub const MAX_HISTORY_COMMITS: usize = 200;
const SCRIPT_PER_COMMIT_TIMEOUT: Duration = Duration::from_secs(5);
const SCRIPT_TOTAL_BUDGET: Duration = Duration::from_secs(30);

/// Sample of a commit that flagged during history replay.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FlaggedCommitSample {
    pub commit: String,
    pub at: String,
    pub subject: String,
    pub findings: usize,
    pub outcome: &'static str,
}

/// Why a rule cannot be replayed over history.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NotReplayable {
    /// A linter, a formatter, a rubric, or a test or validator that is not a
    /// `whetstone/checks/` script.
    EnforcerKind,
    /// The script gave no verdict on any commit it was run over: it needs
    /// more than the files a commit touched (tags, a base, other files).
    CommandNotSelfContained,
    /// The program the rule's command starts is not here.
    ToolMissing,
}

/// Empirical backtest report for one rule across recent Git history.
#[derive(Debug, Clone, Serialize)]
pub struct HistoryReport {
    pub rule: String,
    pub enforcer: &'static str,
    pub replayable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub commits_requested: usize,
    pub commits_inspected: usize,
    pub commits_in_scope: usize,
    pub commits_flagged: usize,
    /// The flagged share of the commits in scope that gave a verdict, or
    /// `None` when none did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub historical_flag_rate: Option<f64>,
    /// Commits introducing a match that was later removed (not present on HEAD).
    pub commits_fixed_later: usize,
    /// Commits introducing a match that still survives untouched on HEAD.
    pub commits_survived_to_head: usize,
    pub truncated: bool,
    pub duration_ms: u64,
    pub samples: Vec<FlaggedCommitSample>,
    /// The newest commit in the window at which the rule flagged, whether or
    /// not `samples` (capped, oldest first) still holds it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_flagged: Option<LastFlagged>,
    /// Why the rule is not `replayable`, as a stable word.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_replayable: Option<NotReplayable>,
    /// Commits in scope at which the rule reached no verdict, which is
    /// neither a flag nor a pass.
    pub commits_no_verdict: usize,
    /// The newest commit `commits_fixed_later` counts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_fixed_later: Option<LastFlagged>,
    /// Whether the rule gave a verdict at `HEAD` and at some commit in
    /// scope, without which a count of fixed flags says nothing.
    #[serde(skip)]
    pub fixes_told: bool,
}

/// One commit a replay names: the newest in its window at which the rule
/// flagged, or whose flag a later commit fixed.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LastFlagged {
    pub commit: String,
    pub at: String,
    pub subject: String,
}

impl LastFlagged {
    fn at(commit: &CommitEntry) -> Self {
        Self {
            commit: commit.sha[..commit.sha.len().min(12)].to_string(),
            at: commit.date.clone(),
            subject: commit.subject.clone(),
        }
    }
}

impl HistoryReport {
    /// A report that counts nothing yet, or nothing at all for the `reason`
    /// given.
    fn empty(id: &RecordId, rule: &Rule, requested: usize) -> Self {
        Self {
            rule: id.as_str().to_string(),
            enforcer: rule.enforcer.kind(),
            replayable: true,
            reason: None,
            commits_requested: requested,
            commits_inspected: 0,
            commits_in_scope: 0,
            commits_flagged: 0,
            historical_flag_rate: None,
            commits_fixed_later: 0,
            commits_survived_to_head: 0,
            truncated: false,
            duration_ms: 0,
            samples: Vec::new(),
            last_flagged: None,
            not_replayable: None,
            commits_no_verdict: 0,
            last_fixed_later: None,
            fixes_told: false,
        }
    }

    /// The report, saying why the rule cannot be replayed.
    fn refused(self, why: NotReplayable, reason: String) -> Self {
        Self {
            replayable: false,
            reason: Some(reason),
            not_replayable: Some(why),
            ..self
        }
    }

    pub fn summary_line(&self) -> String {
        if !self.replayable {
            return format!(
                "{} ({}): {}",
                self.rule,
                self.enforcer,
                self.reason
                    .as_deref()
                    .unwrap_or("history replay is unavailable for this enforcer")
            );
        }
        let rate = self
            .historical_flag_rate
            .map(|r| format!("{:.1}%", r * 100.0))
            .unwrap_or_else(|| "n/a".into());
        let last = self
            .last_flagged
            .as_ref()
            .map(|last| format!(", last at {} ({})", short_sha(&last.commit), day(&last.at)))
            .unwrap_or_default();
        let no_verdict = match self.commits_no_verdict {
            0 => String::new(),
            count => format!(", {count} gave no verdict"),
        };
        format!(
            "{}: {}/{} commits in scope, {}/{} flagged ({}){last}, {} fixed later, {} survived to HEAD{no_verdict} ({} ms)",
            self.rule,
            self.commits_in_scope,
            self.commits_inspected,
            self.commits_flagged,
            self.commits_in_scope,
            rate,
            self.commits_fixed_later,
            self.commits_survived_to_head,
            self.duration_ms
        )
    }
}

#[derive(Debug, Clone)]
struct CommitEntry {
    sha: String,
    date: String,
    subject: String,
    touched: Vec<String>,
}

/// Replay `rule` across the last `limit` commits on `HEAD` without touching the working tree.
pub fn replay_rule(
    project_root: &Path,
    id: &RecordId,
    rule: &Rule,
    limit: usize,
) -> Result<HistoryReport, String> {
    replay_rule_within(project_root, id, rule, limit, SCRIPT_TOTAL_BUDGET)
}

/// [`replay_rule`], stopping a script rule's walk once `script_budget` is
/// spent and marking the report `truncated`.
fn replay_rule_within(
    project_root: &Path,
    id: &RecordId,
    rule: &Rule,
    limit: usize,
    script_budget: Duration,
) -> Result<HistoryReport, String> {
    let started = Instant::now();
    let requested = limit.clamp(1, MAX_HISTORY_COMMITS);
    let empty = HistoryReport::empty(id, rule, requested);

    if !rule.enforcer.runs_staged() {
        let reason = if rule.enforcer.is_rubric() {
            format!(
                "Git history replay applies only to content-pure AST and whetstone/checks/ script rules, not `rubric` enforcers (which are judged by a host; calibrate `{}` on held-out diffs using references/rubric-judgement-v1.schema.json).",
                id.as_str()
            )
        } else {
            format!(
                "Git history replay applies only to content-pure AST and whetstone/checks/ script rules, not `{}` enforcers (which depend on toolchain/build state). Run `wh check --rule {}` on the current tree or use `--base` on CI.",
                empty.enforcer,
                id.as_str()
            )
        };
        return Ok(empty.refused(NotReplayable::EnforcerKind, reason));
    }

    if let Err(error) = replayed_program(project_root, rule) {
        return Ok(empty.refused(
            NotReplayable::ToolMissing,
            format!("Git history cannot be replayed: {error}"),
        ));
    }

    let commits = recent_commits(project_root, requested)?;
    if commits.is_empty() {
        return Ok(HistoryReport {
            reason: Some("Repository has no commits on HEAD yet.".into()),
            ..empty
        });
    }

    // Collect every in-scope (commit, path) pair plus HEAD:<path> for survival checking.
    let mut commit_scoped: Vec<(&CommitEntry, Vec<String>)> = Vec::with_capacity(commits.len());
    let mut specs: Vec<String> = Vec::new();
    let mut head_paths: BTreeSet<String> = BTreeSet::new();

    for commit in &commits {
        let scoped: Vec<String> = commit
            .touched
            .iter()
            .filter(|path| {
                !crate::wire::is_generated(path) && crate::coverage::in_scope(rule, path)
            })
            .cloned()
            .collect();
        for path in &scoped {
            specs.push(format!("{}:{path}", commit.sha));
            head_paths.insert(path.clone());
        }
        commit_scoped.push((commit, scoped));
    }

    let head_list: Vec<String> = head_paths.into_iter().collect();
    let head_offset = specs.len();
    for path in &head_list {
        specs.push(format!("HEAD:{path}"));
    }

    let blobs = if specs.is_empty() {
        Vec::new()
    } else {
        batch_read_blobs(project_root, &specs)?
    };

    // Map HEAD blobs and evaluate HEAD matches once for survival vs. fix-churn classification.
    let mut head_map: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (idx, path) in head_list.iter().enumerate() {
        if let Some(Some(bytes)) = blobs.get(head_offset + idx) {
            head_map.insert(path.clone(), bytes.clone());
        }
    }
    // `None` when the rule reaches no verdict there, so what became of a
    // flag cannot be told.
    let head_signatures: Option<BTreeSet<(String, String)>> = if head_map.is_empty() {
        Some(BTreeSet::new())
    } else {
        eval_blobs(project_root, id, rule, head_map)?
            .map(|failures| failures.into_iter().map(failure_signature).collect())
    };

    // Reconstruct per-commit blob maps in newest-first order, then evaluate oldest -> newest
    // so we know which commits newly introduced a match.
    let mut cursor = 0usize;
    let mut per_commit_blobs: Vec<(&CommitEntry, BTreeMap<String, Vec<u8>>)> =
        Vec::with_capacity(commit_scoped.len());
    for (commit, scoped) in &commit_scoped {
        let mut map = BTreeMap::new();
        for path in scoped {
            if let Some(Some(bytes)) = blobs.get(cursor) {
                map.insert(path.clone(), bytes.clone());
            }
            cursor += 1;
        }
        per_commit_blobs.push((commit, map));
    }

    let mut commits_in_scope = 0usize;
    let mut commits_flagged = 0usize;
    let mut commits_fixed_later = 0usize;
    let mut commits_survived_to_head = 0usize;
    let mut truncated = false;
    let mut seen_signatures: BTreeSet<(String, String)> = BTreeSet::new();
    let mut samples: Vec<FlaggedCommitSample> = Vec::new();
    let mut last_flagged: Option<LastFlagged> = None;
    let mut commits_no_verdict = 0usize;
    let mut last_fixed_later: Option<LastFlagged> = None;

    // Walk oldest -> newest.
    for (commit, map) in per_commit_blobs.into_iter().rev() {
        if map.is_empty() {
            continue;
        }
        // `>=` so a zero budget truncates at the first commit in scope.
        if rule.enforcer.is_script() && started.elapsed() >= script_budget {
            truncated = true;
            break;
        }
        commits_in_scope += 1;
        let Some(failures) = eval_blobs(project_root, id, rule, map)? else {
            commits_no_verdict += 1;
            continue;
        };
        if failures.is_empty() {
            continue;
        }
        commits_flagged += 1;
        last_flagged = Some(LastFlagged::at(commit));
        let sigs: BTreeSet<(String, String)> =
            failures.iter().cloned().map(failure_signature).collect();
        let newly_introduced: Vec<(String, String)> =
            sigs.difference(&seen_signatures).cloned().collect();
        seen_signatures.extend(sigs);

        let outcome = if newly_introduced.is_empty() {
            "pre_existing"
        } else {
            match &head_signatures {
                None => "no_verdict_at_head",
                Some(head) if newly_introduced.iter().any(|sig| head.contains(sig)) => {
                    commits_survived_to_head += 1;
                    "survived_to_head"
                }
                Some(_) => {
                    commits_fixed_later += 1;
                    last_fixed_later = Some(LastFlagged::at(commit));
                    "fixed_later"
                }
            }
        };

        if samples.len() < 20 {
            samples.push(FlaggedCommitSample {
                commit: commit.sha[..commit.sha.len().min(12)].to_string(),
                at: commit.date.clone(),
                subject: commit.subject.clone(),
                findings: failures.len(),
                outcome,
            });
        }
    }

    let judged = commits_in_scope - commits_no_verdict;
    let report = HistoryReport {
        commits_inspected: commits.len(),
        commits_in_scope,
        commits_flagged,
        historical_flag_rate: (judged > 0).then_some(commits_flagged as f64 / judged as f64),
        commits_fixed_later,
        commits_survived_to_head,
        truncated,
        duration_ms: started.elapsed().as_millis() as u64,
        samples,
        last_flagged,
        commits_no_verdict,
        last_fixed_later,
        fixes_told: head_signatures.is_some() && judged > 0,
        ..empty
    };
    if commits_no_verdict == 0 || judged > 0 {
        return Ok(report);
    }
    Ok(report.refused(
        NotReplayable::CommandNotSelfContained,
        format!(
            "The script reached no verdict at any of the {commits_no_verdict} commit(s) it was run over: a replay gives it only the files a commit touched, with no Git history. Run `wh check --rule {}` on the current tree instead.",
            id.as_str()
        ),
    ))
}

/// How many commits `wh explain <rule>` and the dashboard's rule view replay
/// to say when a rule last flagged.
pub const LAST_FLAGGED_WINDOW: usize = 50;

/// How long a `whetstone/checks/` script rule's last-flagged replay may run.
/// Only the commits that touch the rule's scope run the script, so this is
/// enough for most repositories; past it the note gives the command instead.
pub const LAST_FLAGGED_SCRIPT_BUDGET: Duration = Duration::from_secs(3);

/// When a rule last flagged, as `wh explain <rule>` and the dashboard's rule
/// view say it. Information only: it never changes a check's verdict, never
/// makes a rule worth retiring and never runs at a gate.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LastFlaggedNote {
    /// The newest commit inspected at which an AST or script rule flagged.
    Flagged {
        commit: String,
        at: String,
        subject: String,
        commits_inspected: usize,
    },
    /// An AST or script rule that flagged at none of the commits inspected;
    /// `commits_no_verdict` of them gave no verdict.
    NotFlagged {
        commits_inspected: usize,
        #[serde(skip_serializing_if = "is_zero")]
        commits_no_verdict: usize,
    },
    /// A `whetstone/checks/` script whose replay did not finish within
    /// `LAST_FLAGGED_SCRIPT_BUDGET`, so the window would be incomplete;
    /// `command` replays it in full.
    NotReplayed { command: String },
}

impl LastFlaggedNote {
    /// The one line `wh explain <rule>` prints.
    pub fn line(&self) -> String {
        match self {
            Self::Flagged {
                commit,
                at,
                subject,
                ..
            } => format!(
                "Last flagged: {} ({}) {subject}",
                short_sha(commit),
                day(at)
            ),
            Self::NotFlagged {
                commits_inspected,
                commits_no_verdict,
            } => format!(
                "Last flagged: {}.",
                not_in_last(*commits_inspected, *commits_no_verdict)
            ),
            Self::NotReplayed { command } => {
                format!("Last flagged: the script took too long to replay here; run {command}")
            }
        }
    }
}

/// `not in the last N commits`, singular for one, and how many of them gave
/// no verdict when any did.
pub fn not_in_last(commits: usize, no_verdict: usize) -> String {
    let mut text = if commits == 1 {
        "not in the last commit".to_string()
    } else {
        format!("not in the last {commits} commits")
    };
    if no_verdict > 0 {
        text.push_str(&format!(", {no_verdict} of which gave no verdict"));
    }
    text
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// The first seven characters of a commit id.
pub fn short_sha(commit: &str) -> &str {
    &commit[..commit.len().min(7)]
}

/// The date of an ISO timestamp (`2026-12-01T10:00:00Z` -> `2026-12-01`).
fn day(at: &str) -> &str {
    at.get(..10).unwrap_or(at)
}

/// The commits a rule caught in the last `LAST_FLAGGED_WINDOW` commits: ones
/// it flagged whose flag a later commit fixed.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Caught {
    pub count: usize,
    pub newest: Option<LastFlagged>,
    /// How many commits were read: the count says nothing of older ones.
    pub commits_inspected: usize,
}

/// What one replay of the last `LAST_FLAGGED_WINDOW` commits says of a rule.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recent {
    pub last_flagged: Option<LastFlaggedNote>,
    /// `None` when the replay cannot say: the rule is not replayable, its
    /// script did not finish in time, or it gave no verdict at `HEAD` or at
    /// any commit in scope.
    pub caught: Option<Caught>,
}

/// When `rule` last flagged and what it caught in the last
/// `LAST_FLAGGED_WINDOW` commits, from one replay. An AST rule and a
/// `whetstone/checks/` script rule are replayed (a script within
/// `LAST_FLAGGED_SCRIPT_BUDGET`, else it gets the command that replays it);
/// every other enforcer gets nothing. Nothing either outside a Git
/// repository, in a shallow clone, without commits or when the replay
/// fails.
pub fn recent(project_root: &Path, id: &RecordId, rule: &Rule) -> Recent {
    recent_within(project_root, id, rule, LAST_FLAGGED_SCRIPT_BUDGET)
}

/// When `rule` last flagged ([`recent`]). `wh explain <rule>` and the
/// dashboard both read it there, so they say the same thing.
pub fn last_flagged(project_root: &Path, id: &RecordId, rule: &Rule) -> Option<LastFlaggedNote> {
    recent(project_root, id, rule).last_flagged
}

/// [`recent`] with the script budget given, so a test can force the
/// fallback without depending on timing.
fn recent_within(
    project_root: &Path,
    id: &RecordId,
    rule: &Rule,
    script_budget: Duration,
) -> Recent {
    if !rule.enforcer.runs_staged() || !full_history(project_root) {
        return Recent::default();
    }
    let Ok(report) = replay_rule_within(project_root, id, rule, LAST_FLAGGED_WINDOW, script_budget)
    else {
        return Recent::default();
    };
    if report.truncated {
        return Recent {
            last_flagged: Some(LastFlaggedNote::NotReplayed {
                command: format!(
                    "wh check --rule {} --history {LAST_FLAGGED_WINDOW}",
                    id.as_str()
                ),
            }),
            caught: None,
        };
    }
    if !report.replayable || report.commits_inspected == 0 {
        return Recent::default();
    }
    Recent {
        caught: report.fixes_told.then_some(Caught {
            count: report.commits_fixed_later,
            newest: report.last_fixed_later,
            commits_inspected: report.commits_inspected,
        }),
        last_flagged: Some(match report.last_flagged {
            Some(last) => LastFlaggedNote::Flagged {
                commit: last.commit,
                at: last.at,
                subject: last.subject,
                commits_inspected: report.commits_inspected,
            },
            None => LastFlaggedNote::NotFlagged {
                commits_inspected: report.commits_inspected,
                commits_no_verdict: report.commits_no_verdict,
            },
        }),
    }
}

/// Whether `project_root` is in a Git repository with its full history.
fn full_history(project_root: &Path) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["rev-parse", "--is-shallow-repository"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|out| {
            out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "false"
        })
}

fn failure_signature(failure: ArtifactFailure) -> (String, String) {
    // Strip line number from `path:line` so line shifts in later commits don't break survival tracking.
    let path = match failure.location.rsplit_once(':') {
        Some((p, line)) if line.chars().all(|c| c.is_ascii_digit()) => p.to_string(),
        _ => failure.location,
    };
    (path, failure.message.trim().to_string())
}

/// Whether the script a rule names and the program that starts it are here;
/// an AST rule needs neither.
fn replayed_program(project_root: &Path, rule: &Rule) -> Result<(), String> {
    if let Some(script) = rule.enforcer.script() {
        if !project_root.join(script).is_file() {
            return Err(format!(
                "The script {script} does not exist in the repository."
            ));
        }
    }
    let Some(command) = rule.enforcer.command() else {
        return Ok(());
    };
    match crate::gates::parse_command(command)?.first() {
        Some(argv) => crate::gates::resolve_program(project_root, &argv[0]).map(|_| ()),
        None => Ok(()),
    }
}

/// What the rule flags in `blobs`, or `None` when it reaches no verdict.
fn eval_blobs(
    project_root: &Path,
    id: &RecordId,
    rule: &Rule,
    blobs: BTreeMap<String, Vec<u8>>,
) -> Result<Option<Vec<ArtifactFailure>>, String> {
    match &rule.enforcer {
        Enforcer::Ast { query, language } => {
            let fileset = FileSet::from_contents(Source::Staged, blobs);
            let run = crate::gates::ast::run_query(&fileset, query, language.as_deref(), |path| {
                rule.applies_to(path)
            })?;
            Ok(Some(run.failures))
        }
        Enforcer::Validator { command } | Enforcer::Test { command }
            if rule.enforcer.is_script() =>
        {
            eval_script_on_blobs(project_root, id, command, &blobs)
        }
        _ => Ok(None),
    }
}

struct ScratchDir(std::path::PathBuf);

impl ScratchDir {
    fn create() -> Result<Self, String> {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("whetstone-history-{}-{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| format!("scratch dir failed: {e}"))?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn eval_script_on_blobs(
    project_root: &Path,
    id: &RecordId,
    command: &str,
    blobs: &BTreeMap<String, Vec<u8>>,
) -> Result<Option<Vec<ArtifactFailure>>, String> {
    let sequences = crate::gates::parse_command(command)?;
    let Some(argv) = sequences.first() else {
        return Ok(None);
    };
    let scratch = ScratchDir::create()?;
    let mut paths_list = String::new();
    for (rel, bytes) in blobs {
        let dest = scratch.path().join(rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
        }
        fs::write(&dest, bytes).map_err(|e| format!("write blob failed: {e}"))?;
        paths_list.push_str(rel);
        paths_list.push('\n');
    }
    let paths_file = scratch.path().join(".wh_paths");
    fs::write(&paths_file, &paths_list).map_err(|e| format!("write paths file failed: {e}"))?;

    // Resolve the program and any whetstone/checks/ script argument against project_root
    // so the script executes in scratch_dir (reading historical blobs) without mutating project_root.
    let program = crate::gates::resolve_program(project_root, &argv[0])?;
    let mut resolved_args = Vec::with_capacity(argv.len().saturating_sub(1));
    for arg in &argv[1..] {
        if arg.starts_with("whetstone/checks/") || arg.starts_with("./whetstone/checks/") {
            resolved_args.push(project_root.join(arg).display().to_string());
        } else {
            resolved_args.push(arg.clone());
        }
    }

    let env = crate::gates::gate_environment(&[
        ("WH_MODE", "all".to_string()),
        ("WH_RULE", id.as_str().to_string()),
        ("WH_PATHS", paths_file.display().to_string()),
    ]);
    let mut cmd = Command::new(&program);
    cmd.args(&resolved_args)
        .current_dir(scratch.path())
        .env_clear()
        .envs(&env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("script `{command}` could not start: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let output = child
                    .wait_with_output()
                    .map_err(|e| format!("reading script output failed: {e}"))?;
                if status.success() {
                    return Ok(Some(Vec::new()));
                }
                // A script killed by a signal has no exit code and said nothing.
                if matches!(status.code(), None | Some(crate::gates::NO_VERDICT_EXIT)) {
                    return Ok(None);
                }
                let combined = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
                let mut failures = crate::gates::extract_failures(scratch.path(), &combined);
                if failures.is_empty() {
                    let first_line = combined
                        .lines()
                        .find(|l| !l.trim().is_empty())
                        .unwrap_or("script exited non-zero")
                        .trim()
                        .to_string();
                    let first_path = blobs
                        .keys()
                        .next()
                        .cloned()
                        .unwrap_or_else(|| "repository".into());
                    failures.push(ArtifactFailure {
                        location: first_path,
                        message: first_line,
                    });
                }
                return Ok(Some(failures));
            }
            Ok(None) => {
                if start.elapsed() > SCRIPT_PER_COMMIT_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(format!("waiting for script failed: {e}")),
        }
    }
}

fn recent_commits(project_root: &Path, limit: usize) -> Result<Vec<CommitEntry>, String> {
    let head = Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["rev-parse", "--verify", "--quiet", "HEAD"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .map_err(|e| format!("git could not start: {e}"))?;
    if !head.status.success() {
        return Ok(Vec::new());
    }
    let output = Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args([
            "log",
            &format!("-n{limit}"),
            "--first-parent",
            "--root",
            "--date=format-local:%Y-%m-%dT%H:%M:%SZ",
            "--format=%x1e%H%x1f%ad%x1f%s",
            "--name-only",
            "--diff-filter=AMCR",
            "--no-renames",
            "HEAD",
        ])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("TZ", "UTC")
        .output()
        .map_err(|e| format!("git log failed: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "git log failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut commits = Vec::new();
    for block in text.split('\u{1e}') {
        let block = block.trim();
        if block.is_empty() {
            continue;
        }
        let mut lines = block.lines();
        let Some(header) = lines.next() else {
            continue;
        };
        let mut fields = header.splitn(3, '\u{1f}');
        let (Some(sha), Some(date), Some(subject)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let touched: Vec<String> = lines
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        commits.push(CommitEntry {
            sha: sha.to_string(),
            date: date.to_string(),
            subject: subject.to_string(),
            touched,
        });
    }
    Ok(commits)
}

fn batch_read_blobs(project_root: &Path, specs: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["cat-file", "--batch"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("git cat-file could not start: {e}"))?;
    let payload = specs.iter().map(|s| format!("{s}\n")).collect::<String>();
    let mut stdin = child.stdin.take().ok_or("git cat-file has no stdin")?;
    let writer = std::thread::spawn(move || stdin.write_all(payload.as_bytes()));
    let output = child
        .wait_with_output()
        .map_err(|e| format!("git cat-file failed: {e}"))?;
    let _ = writer.join();
    if !output.status.success() {
        return Err("git cat-file exited with an error".into());
    }
    let raw = output.stdout;
    let mut out = Vec::with_capacity(specs.len());
    let mut cursor = 0usize;
    while cursor < raw.len() && out.len() < specs.len() {
        let Some(nl_rel) = raw[cursor..].iter().position(|&b| b == b'\n') else {
            break;
        };
        let header = String::from_utf8_lossy(&raw[cursor..cursor + nl_rel]);
        cursor += nl_rel + 1;
        let mut parts = header.split(' ');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(_), Some("blob"), Some(size_str)) => {
                let size = size_str
                    .parse::<usize>()
                    .map_err(|_| format!("bad git cat-file size: {header}"))?;
                if cursor + size <= raw.len() {
                    out.push(Some(raw[cursor..cursor + size].to_vec()));
                    cursor += size;
                    if cursor < raw.len() && raw[cursor] == b'\n' {
                        cursor += 1;
                    }
                } else {
                    out.push(None);
                    break;
                }
            }
            _ => out.push(None),
        }
    }
    out.resize(specs.len(), None);
    Ok(out)
}

/// Build a `ServiceResponse` for `wh check [--rule <id>] --history <N>`.
pub(crate) fn history_response(
    request_id: String,
    project: &Path,
    rules: &[super::SelectedRule],
    limit: usize,
) -> crate::service::ServiceResponse {
    let mut reports = Vec::with_capacity(rules.len());
    for selected in rules {
        match replay_rule(project, &selected.id, &selected.rule, limit) {
            Ok(report) => reports.push(report),
            Err(error) => {
                return crate::service::unknown_response(
                    "check",
                    request_id,
                    format!(
                        "History replay failed for {}: {error}",
                        selected.id.as_str()
                    ),
                );
            }
        }
    }
    let summary = reports
        .iter()
        .map(HistoryReport::summary_line)
        .collect::<Vec<_>>()
        .join("\n");
    let mut response = crate::service::ServiceResponse::new(
        request_id,
        "check",
        crate::service::ServiceState::Success,
        summary,
    );
    response.permitted_actions = vec![
        "review flagged commits; add false positives with wh change --add-pass-example".into(),
        "wh explain <rule id>".into(),
    ];
    response.data = json!({
        "history": reports,
        "commits_requested": limit.clamp(1, MAX_HISTORY_COMMITS),
    });
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(root: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .expect("git");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// A zero script budget gives the command, not an answer about an
    /// incomplete window, once a commit touches the rule's scope.
    #[test]
    fn a_script_replay_past_its_budget_gives_the_command() {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path();
        git(root, &["init", "--quiet"]);
        git(root, &["config", "user.name", "Test Owner"]);
        git(root, &["config", "user.email", "owner@example.invalid"]);
        git(root, &["config", "commit.gpgsign", "false"]);
        fs::create_dir_all(root.join("src")).expect("src");
        fs::create_dir_all(root.join("whetstone/checks")).expect("checks");
        fs::write(root.join("src/lib.rs"), "pub fn f() {}\n").expect("lib");
        let script = root.join("whetstone/checks/quiet.sh");
        fs::write(&script, "#!/bin/sh\nexit 0\n").expect("script");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        fs::write(
            root.join("whetstone/rulebook.json"),
            serde_json::to_vec_pretty(&json!({
                "schema": "whetstone.rulebook.v1",
                "mission": {"statement": "Nothing broken reaches the team."},
                "principles": [],
                "rules": [{
                    "id": "rule.quiet",
                    "statement": "The quiet script holds.",
                    "rationale": "The team relies on it.",
                    "source": {"kind": "owner"},
                    "strength": "should",
                    "enforcer": {"kind": "validator", "command": "whetstone/checks/quiet.sh"},
                    "paths": ["src/**"],
                }],
            }))
            .expect("encode"),
        )
        .expect("rulebook");
        git(root, &["add", "-A"]);
        git(root, &["commit", "--quiet", "-m", "base"]);

        let book = crate::rulebook::load(root).expect("rulebook");
        let entry = book.rules.first().expect("rule");
        let recent = recent_within(root, &entry.id, &entry.rule, Duration::ZERO);
        assert_eq!(recent.caught, None);
        let fallback = recent.last_flagged;
        assert_eq!(
            fallback,
            Some(LastFlaggedNote::NotReplayed {
                command: "wh check --rule rule.quiet --history 50".into(),
            })
        );
        assert_eq!(
            fallback.map(|note| note.line()).unwrap_or_default(),
            "Last flagged: the script took too long to replay here; run wh check --rule rule.quiet --history 50"
        );
        assert_eq!(
            last_flagged(root, &entry.id, &entry.rule),
            Some(LastFlaggedNote::NotFlagged {
                commits_inspected: 1,
                commits_no_verdict: 0,
            })
        );
    }
}
