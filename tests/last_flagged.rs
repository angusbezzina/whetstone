//! When a rule last flagged: `wh explain <rule>` replays an AST rule over
//! the last 50 commits and names the newest commit it flagged at, or says it
//! flagged at none; a `whetstone/checks/` script gets the command that
//! replays it, never a replay; every other enforcer gets nothing, and so
//! does a shallow clone. `wh check --history` carries the same commit, and
//! the dashboard's rule view shows it as one line at the bottom.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use ratatui::backend::TestBackend;
use ratatui::Terminal;
use serde_json::{json, Value};
use whetstone::domain::ActorKind;
use whetstone::tui::anim::Animator;
use whetstone::tui::book::page_for_record;
use whetstone::tui::theme::Theme;
use whetstone::tui::App;

#[path = "support/rulebook.rs"]
mod rulebook;

const DBG_QUERY: &str =
    "((macro_invocation macro: (identifier) @name) @match (#eq? @name \"dbg\"))";

struct Repo {
    _temp: tempfile::TempDir,
    root: PathBuf,
}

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

fn commit(root: &Path, rel: &str, text: &str, subject: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    std::fs::write(path, text).expect("write");
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", subject]);
}

impl Repo {
    /// A repository whose second commit adds a `dbg!` the third removes,
    /// with one rule of each kind the note treats differently.
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().join("project");
        std::fs::create_dir_all(&root).expect("project");
        git(&root, &["init", "--quiet"]);
        git(&root, &["config", "user.name", "Test Owner"]);
        git(&root, &["config", "user.email", "owner@example.invalid"]);
        git(&root, &["config", "commit.gpgsign", "false"]);
        commit(&root, "src/main.rs", "fn main() {}\n", "base");
        commit(
            &root,
            "src/lib.rs",
            "pub fn f() { dbg!(1); }\n",
            "add a debug print",
        );
        commit(
            &root,
            "src/lib.rs",
            "pub fn f() {}\n",
            "remove the debug print",
        );
        for (id, enforcer) in [
            (
                "rule.no-dbg",
                json!({"kind": "ast", "query": DBG_QUERY, "language": "rust"}),
            ),
            (
                "rule.no-unsafe",
                json!({"kind": "ast", "query": "(unsafe_block) @match", "language": "rust"}),
            ),
            (
                "rule.script",
                json!({"kind": "validator", "command": "whetstone/checks/script.sh"}),
            ),
            (
                "rule.formatted",
                json!({"kind": "formatter", "tool": "cargo fmt --all --check"}),
            ),
        ] {
            rulebook::add_rule(
                &root,
                id,
                &format!("{id} holds."),
                &json!({
                    "type": "rule",
                    "strength": "should",
                    "enforcer": enforcer,
                    "paths": ["src/**"],
                }),
            );
        }
        commit(
            &root,
            "whetstone/checks/script.sh",
            "#!/bin/sh\nexit 0\n",
            "add the rulebook",
        );
        Self { _temp: temp, root }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_whetstone"))
            .args(args)
            .current_dir(&self.root)
            .output()
            .expect("whetstone")
    }

    fn ok(&self, args: &[&str]) -> Value {
        let mut all = args.to_vec();
        all.push("--json");
        let output = self.run(&all);
        let response: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
            panic!(
                "no envelope ({error}): {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        });
        assert_eq!(response["state"], "success", "{args:?}: {response}");
        response
    }
}

/// The terminal text `wh explain` prints, as its envelope carries it.
fn text(response: &Value) -> &str {
    response["data"]["text"].as_str().expect("text")
}

#[test]
fn explain_names_the_newest_commit_an_ast_rule_flagged_at() {
    let repo = Repo::new();
    let response = repo.ok(&["explain", "rule.no-dbg"]);
    let note = &response["data"]["last_flagged"];
    assert_eq!(note["state"], "flagged", "{note}");
    assert_eq!(note["subject"], "add a debug print", "{note}");
    assert_eq!(note["commits_inspected"], 4, "{note}");
    let commit = note["commit"].as_str().expect("commit");
    let lines: Vec<&str> = text(&response)
        .lines()
        .filter(|line| line.starts_with("Last flagged: "))
        .collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with(&format!("Last flagged: {} (", &commit[..7]))
            && lines[0].ends_with(") add a debug print"),
        "{lines:?}"
    );

    // `wh check --history` carries the same commit.
    let history = repo.ok(&["check", "--rule", "rule.no-dbg", "--history", "50"]);
    let last = &history["data"]["history"][0]["last_flagged"];
    assert_eq!(last["commit"], commit, "{history}");
    assert_eq!(last["subject"], "add a debug print", "{history}");
}

#[test]
fn explain_says_an_ast_rule_flagged_at_none_of_the_commits_inspected() {
    let repo = Repo::new();
    let response = repo.ok(&["explain", "rule.no-unsafe"]);
    assert_eq!(
        response["data"]["last_flagged"],
        json!({"state": "not_flagged", "commits_inspected": 4})
    );
    assert!(text(&response).contains("Last flagged: not in the last 4 commits.\n"));
    let history = repo.ok(&["check", "--rule", "rule.no-unsafe", "--history", "50"]);
    assert!(history["data"]["history"][0].get("last_flagged").is_none());
}

#[test]
fn explain_gives_a_script_rule_the_command_and_does_not_replay_it() {
    let repo = Repo::new();
    let response = repo.ok(&["explain", "rule.script"]);
    assert_eq!(
        response["data"]["last_flagged"],
        json!({"state": "not_replayed", "command": "wh check --rule rule.script --history 50"})
    );
    assert!(text(&response).contains(
        "Last flagged: a script rule is not replayed here; run wh check --rule rule.script --history 50\n"
    ));
}

#[test]
fn explain_says_nothing_for_an_enforcer_history_cannot_replay_or_a_shallow_clone() {
    let repo = Repo::new();
    let response = repo.ok(&["explain", "rule.formatted"]);
    assert!(response["data"].get("last_flagged").is_none(), "{response}");
    assert!(!text(&response).contains("Last flagged"));

    let shallow = repo._temp.path().join("shallow");
    let source = format!("file://{}", repo.root.display());
    git(
        repo._temp.path(),
        &[
            "clone",
            "--quiet",
            "--depth",
            "1",
            &source,
            shallow.to_str().expect("path"),
        ],
    );
    for rule in ["rule.no-dbg", "rule.script"] {
        let output = Command::new(env!("CARGO_BIN_EXE_whetstone"))
            .args(["explain", rule, "--json"])
            .current_dir(&shallow)
            .output()
            .expect("whetstone");
        let response: Value = serde_json::from_slice(&output.stdout).expect("envelope");
        assert_eq!(response["state"], "success", "{response}");
        assert!(response["data"].get("last_flagged").is_none(), "{response}");
    }
}

fn render(app: &App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");
    terminal.draw(|frame| app.draw(frame)).expect("draw");
    let buffer = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..height {
        for x in 0..width {
            out.push_str(buffer[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

/// The rule view of `id` once its last-flagged replay has come back.
fn rule_view(app: &mut App, id: &str) -> String {
    let page = page_for_record(&app.page, id).expect("the rule's page");
    app.turn_to(page, whetstone::tui::anim::TurnDir::Forward);
    let started = Instant::now();
    app.refresh_last_flagged();
    while app.last_flagged.waiting() {
        assert!(started.elapsed() < Duration::from_secs(60), "replay hung");
        std::thread::sleep(Duration::from_millis(20));
        app.refresh_last_flagged();
    }
    render(app, 100, 60)
}

#[test]
fn the_rule_view_shows_when_it_last_flagged_as_its_last_line_and_nothing_elsewhere() {
    let repo = Repo::new();
    let page = whetstone::service::load_page(&repo.root).expect("page");
    let mut app = App::from_page(
        repo.root.clone(),
        page,
        true,
        ActorKind::Person,
        Theme::monochrome(),
        Animator::settled(),
    );
    // The overview starts no replay and shows nothing.
    app.refresh_last_flagged();
    assert!(!app.last_flagged.waiting());
    assert!(!render(&app, 100, 60).contains("Last flagged"));

    let last_line = |view: &str| -> String {
        view.lines()
            .rev()
            .find(|line| !line.trim().is_empty() && line.contains("Last flagged"))
            .unwrap_or_default()
            .trim()
            .to_string()
    };

    let flagged = rule_view(&mut app, "rule.no-dbg");
    let line = last_line(&flagged);
    assert!(
        line.starts_with("Last flagged  ") && line.ends_with("· add a debug print"),
        "{flagged}"
    );
    assert_eq!(flagged.matches("Last flagged").count(), 1, "{flagged}");
    assert!(
        flagged.find("Test Cases") < flagged.find("Last flagged"),
        "the section comes last: {flagged}"
    );

    let none = rule_view(&mut app, "rule.no-unsafe");
    assert_eq!(
        last_line(&none),
        "Last flagged  Not in the last 4 commits",
        "{none}"
    );

    let script = rule_view(&mut app, "rule.script");
    assert_eq!(
        last_line(&script),
        "Last flagged  wh check --rule rule.script --history 50",
        "{script}"
    );

    let formatted = rule_view(&mut app, "rule.formatted");
    assert!(!formatted.contains("Last flagged"), "{formatted}");
}
