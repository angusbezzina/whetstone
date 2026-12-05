//! Headless `ratatui::backend::TestBackend` tests for the `wh dash` TUI,
//! covering the full 5-tier trickle-down hierarchy (Purpose -> Campaigns ->
//! Categories/Owners -> Principles/Yields-to -> Rules with hard checks and
//! soft rubrics), responsive layouts, overlays, `$EDITOR` draft round-trip,
//! read-only guards, and rubric validation/preview improvements.

use std::path::Path;
use std::process::Command;

use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use whetstone::domain::ActorKind;
use whetstone::service::{ChangeKind, ChangeRequest, CommandService, ServiceRequest, ServiceState};
use whetstone::tui::editor::{template_for_new, NewRecordKind};
use whetstone::tui::theme::Theme;
use whetstone::tui::{App, Overlay, Pane};

fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    std::fs::write(path, text).expect("write");
}

fn wh_ok(root: &Path, args: &[&str]) -> serde_json::Value {
    let mut all = args.to_vec();
    all.push("--json");
    let out = Command::new(env!("CARGO_BIN_EXE_whetstone"))
        .args(&all)
        .current_dir(root)
        .output()
        .expect("run wh");
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "{args:?}: {e}\n{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    assert_eq!(value["state"], "success", "{args:?}: {value:#}");
    value
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn render_text(app: &App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).expect("terminal");
    terminal.draw(|frame| app.draw(frame)).expect("draw");
    let buf = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..height {
        for x in 0..width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

/// Build a repo holding the full 5-tier trickle-down cascade:
/// Purpose -> Campaign (with measure) -> Category + Owner -> Principle (+ yields_to)
/// -> Hard rule (`tolerate`) + Soft rubric rule (`should`, 3 criteria).
fn rich_repo() -> tempfile::TempDir {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path();
    git(root, &["init", "--quiet"]);
    git(root, &["config", "user.name", "Owner"]);
    git(root, &["config", "user.email", "owner@example.test"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    write(root, "src/lib.rs", "pub fn ok() -> u8 { 1 }\n");
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", "initial"]);

    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "purpose",
            "--content",
            "Ship clear, dependable code.",
            "--rationale",
            "Every reader can trace why a rule holds.",
        ],
    );
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "category",
            "--record-id",
            "clarity",
            "--owner",
            "@platform-team",
        ],
    );
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "principle",
            "--record-id",
            "principle.ship-fast",
            "--content",
            "Ship small changes safely.",
            "--category",
            "clarity",
        ],
    );
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "principle",
            "--record-id",
            "principle.clean-code",
            "--content",
            "Leave no debug macros or vague names.",
            "--category",
            "clarity",
            "--yields-to",
            "principle.ship-fast",
            "--yields-reason",
            "An incident fix outranks polish.",
        ],
    );
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "rule",
            "--record-id",
            "rule.no-dbg",
            "--content",
            "Source has no dbg! macro.",
            "--rationale",
            "Debug output is unfinished work.",
            "--strength",
            "tolerate",
            "--tolerate",
            "3",
            "--path",
            "src/**",
            "--serves",
            "principle.clean-code",
            "--ast",
            "((macro_invocation macro: (identifier) @name) @match (#eq? @name \"dbg\"))",
            "--language",
            "rust",
            "--flag-example",
            "fn f() { dbg!(1); }",
            "--flag-path",
            "src/lib.rs",
            "--pass-example",
            "fn f() {}",
            "--pass-path",
            "src/lib.rs",
        ],
    );
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "rule",
            "--record-id",
            "rule.clear-names",
            "--content",
            "Function names say what they do.",
            "--rationale",
            "Readers should not guess behaviour.",
            "--strength",
            "should",
            "--path",
            "src/**",
            "--serves",
            "principle.clean-code",
            "--rubric-scope",
            "the diff",
            "--criterion",
            "Is each function name a verb phrase?",
            "--criterion-pass",
            "1=fn load_rulebook()",
            "--criterion-flag",
            "1=fn data()",
            "--criterion-unsure",
            "1=Unsure when matching a wire trait.",
            "--criterion",
            "Is each name free of cryptic abbreviations?",
            "--criterion-pass",
            "2=let count = 0;",
            "--criterion-flag",
            "2=let cnt = 0;",
            "--criterion",
            "Does each name match its use?",
            "--criterion-pass",
            "3=let total = sum;",
            "--criterion-flag",
            "3=let x = sum;",
        ],
    );
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "campaign",
            "--record-id",
            "campaign.zero-dbg",
            "--content",
            "Burn down debug macros to zero.",
            "--rationale",
            "Remove temporary logs across src/.",
            "--measure",
            "rule.no-dbg=0",
        ],
    );
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "principle",
            "--record-id",
            "principle.clean-code",
            "--content",
            "Leave no debug macros or vague names.",
            "--campaign",
            "campaign.zero-dbg",
        ],
    );
    wh_ok(
        root,
        &["change", "--accept", "--rationale", "Adopt full hierarchy."],
    );
    temp
}

fn select_node(app: &mut App, target: whetstone::tui::tree::NodeKind) {
    let index = app
        .rows
        .iter()
        .position(|row| row.kind == target)
        .unwrap_or_else(|| panic!("target {target:?} not found in rows: {:?}", app.rows));
    while app.selected < index {
        app.handle_key(key(KeyCode::Down));
    }
    while app.selected > index {
        app.handle_key(key(KeyCode::Up));
    }
    assert_eq!(app.selected_node(), Some(&target));
}

#[test]
fn tui_renders_full_five_tier_trickle_down_including_tolerate_and_rubrics() {
    let repo = rich_repo();
    let page = whetstone::service::load_page(repo.path()).expect("load page");
    let mut app = App::from_page(
        repo.path().to_path_buf(),
        page,
        false,
        ActorKind::Person,
        Theme::monochrome(),
    );

    // Wide layout (120x36): Purpose, Campaign measure, Category, Principle tally, Tolerate & Rubric rules all visible upfront!
    let wide = render_text(&app, 120, 36);
    assert!(wide.contains("PURPOSE"), "Purpose visible:\n{wide}");
    assert!(wide.contains("Ship clear, dependable code."), "{wide}");
    assert!(wide.contains("CAMPAIGN"), "Campaign visible:\n{wide}");
    assert!(
        wide.contains("3→0"),
        "Measured campaign progress visible:\n{wide}"
    );
    assert!(wide.contains("[clarity]"), "Category visible:\n{wide}");
    assert!(
        wide.contains("1/1 proven · 1 rubric"),
        "Tally keeps mechanical proof separate from rubrics:\n{wide}"
    );
    assert!(
        wide.contains("tol≤3"),
        "Tolerate count visible in tree:\n{wide}"
    );
    assert!(
        wide.contains("rubric"),
        "Rubric tag visible in tree:\n{wide}"
    );

    // Navigate to the Principle to verify owner & yields_to render cleanly.
    select_node(
        &mut app,
        whetstone::tui::tree::NodeKind::Principle("principle.clean-code".into()),
    );
    let principle_screen = render_text(&app, 120, 36);
    assert!(
        principle_screen.contains("@platform-team"),
        "{principle_screen}"
    );
    assert!(principle_screen.contains("YIELDS TO"), "{principle_screen}");
    assert!(
        principle_screen.contains("An incident fix outranks polish."),
        "{principle_screen}"
    );

    // Navigate to the tolerate hard rule: verify Gate vs Validation separation + folded details (`d`).
    select_node(
        &mut app,
        whetstone::tui::tree::NodeKind::Rule("rule.no-dbg".into()),
    );
    let hard_folded = render_text(&app, 120, 36);
    assert!(hard_folded.contains("TOLERATE ≤ 3"), "{hard_folded}");
    assert!(hard_folded.contains("HARD · ast"), "{hard_folded}");
    assert!(hard_folded.contains("PROVEN"), "{hard_folded}");
    assert!(
        hard_folded.contains("▸ Details (press d):"),
        "{hard_folded}"
    );
    assert!(
        !hard_folded.contains("wh explain rule.no-dbg"),
        "CLI hidden until d:\n{hard_folded}"
    );

    app.handle_key(key(KeyCode::Char('d')));
    let hard_expanded = render_text(&app, 120, 36);
    assert!(
        hard_expanded.contains("wh explain rule.no-dbg"),
        "{hard_expanded}"
    );

    // Navigate to the soft rubric rule: verify scope + numbered yes/no criteria + pass/flag/unsure render!
    select_node(
        &mut app,
        whetstone::tui::tree::NodeKind::Rule("rule.clear-names".into()),
    );
    let rubric_screen = render_text(&app, 120, 42);
    assert!(
        rubric_screen.contains("SOFT RUBRIC (3 criteria)"),
        "{rubric_screen}"
    );
    assert!(rubric_screen.contains("JUDGED BY HOST"), "{rubric_screen}");
    assert!(
        rubric_screen.contains("Is each function name a verb phrase?"),
        "{rubric_screen}"
    );
    assert!(rubric_screen.contains("fn data()"), "{rubric_screen}");
    assert!(
        rubric_screen.contains("fn load_rulebook()"),
        "{rubric_screen}"
    );
    assert!(
        rubric_screen.contains("Unsure when matching a wire trait."),
        "{rubric_screen}"
    );

    // Pressing `s` on a rubric refuses changing strength (always should).
    app.handle_key(key(KeyCode::Char('s')));
    assert!(
        app.status
            .as_ref()
            .is_some_and(|s| s.warn && s.text.contains("always 'should'")),
        "rubric locked to should: {:?}",
        app.status
    );

    // Narrow layout (80x24): single-pane drilldown Enter <-> Esc works cleanly.
    let narrow_tree = render_text(&app, 80, 24);
    assert!(narrow_tree.contains("WHETSTONE"), "{narrow_tree}");
    assert_eq!(app.pane, Pane::Tree);
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.pane, Pane::Detail);
    let narrow_detail = render_text(&app, 80, 24);
    assert!(narrow_detail.contains("SOFT RUBRIC"), "{narrow_detail}");
    app.handle_key(key(KeyCode::Esc));
    // First Esc clears the status banner; second Esc returns to Tree.
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.pane, Pane::Tree);
}

#[test]
fn tui_mutations_go_through_command_service_and_pending_accept_withdraw_works() {
    let repo = rich_repo();
    let mut app = App::open(repo.path(), false, ActorKind::Person).expect("open");

    // Draft a new 3-criterion soft rubric directly from the TUI's `$EDITOR` starter template!
    let starter = template_for_new(NewRecordKind::SoftRubric, Some("principle.clean-code"));
    app.apply_editor_text(starter, false);
    assert!(
        app.page.pending.is_some(),
        "draft created pending change: {:?}",
        app.status
    );

    // Open pending overlay and verify it renders the diff & commit preview.
    app.handle_key(key(KeyCode::Char('p')));
    assert!(matches!(app.overlay, Overlay::Pending { .. }));
    let pending_screen = render_text(&app, 110, 32);
    assert!(
        pending_screen.contains("rule.soft-example"),
        "{pending_screen}"
    );
    assert!(
        pending_screen.contains("COMMIT MESSAGE"),
        "{pending_screen}"
    );

    // Withdraw restores HEAD cleanly.
    app.handle_key(key(KeyCode::Char('w')));
    assert!(app.page.pending.is_none());
    assert_eq!(app.overlay, Overlay::None);

    // Read-only mode blocks mutations cleanly.
    let mut ro = App::open(repo.path(), true, ActorKind::Person).expect("open ro");
    ro.handle_key(key(KeyCode::Char('n')));
    assert_eq!(ro.overlay, Overlay::None);
}

#[test]
fn rubric_preview_loop_and_length_bounds_and_static_export_hold() {
    let repo = rich_repo();

    // 1. Previewing a rubric gives JudgedByHost guidance, not an enforcer error.
    let preview = CommandService.execute(ServiceRequest::Change(ChangeRequest {
        project_dir: repo.path().to_path_buf(),
        kind: Some(ChangeKind::Rule),
        record_id: Some("rule.clear-names".into()),
        content: Some("Function names clearly state what they do.".into()),
        preview: true,
        actor: ActorKind::Person,
        ..ChangeRequest::default()
    }));
    assert_eq!(preview.state, ServiceState::NeedsDecision, "{preview:?}");
    let next = preview.data["loop"][0]["next"].as_str().unwrap_or("");
    assert!(
        next.contains("soft rubric"),
        "expected soft rubric guidance, got: {next}"
    );

    // 2. Oversized rubric criterion question is rejected cleanly.
    let long_question = "x".repeat(305);
    let out = Command::new(env!("CARGO_BIN_EXE_whetstone"))
        .args([
            "change",
            "--kind",
            "rule",
            "--record-id",
            "rule.too-long",
            "--content",
            "Too verbose rubric.",
            "--rationale",
            "Test.",
            "--strength",
            "should",
            "--rubric-scope",
            "the diff",
            "--criterion",
            &long_question,
            "--criterion-pass",
            "1=a",
            "--criterion-flag",
            "1=b",
            "--criterion",
            "Q2?",
            "--criterion-pass",
            "2=a",
            "--criterion-flag",
            "2=b",
            "--criterion",
            "Q3?",
            "--criterion-pass",
            "3=a",
            "--criterion-flag",
            "3=b",
            "--json",
        ])
        .current_dir(repo.path())
        .output()
        .expect("run wh");
    let body: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_ne!(body["state"], "success", "{body:#}");
    assert!(
        body.to_string().contains("300 characters"),
        "expected length cap error: {body:#}"
    );

    // 3. Static HTML export renders the full 5-tier cascade with zero scripts.
    let export_dir = repo.path().join("site");
    let exported = wh_ok(
        repo.path(),
        &["dash", "--export", export_dir.to_str().expect("utf8")],
    );
    assert_eq!(exported["data"]["counts"]["rules"], 2);
    let html = std::fs::read_to_string(export_dir.join("index.html")).expect("read html");
    assert!(!html.contains("<script"));
    assert!(html.contains("Ship clear, dependable code."), "{html}");
    assert!(html.contains("Burn down debug macros to zero."), "{html}");
    assert!(html.contains("3 → 0"), "{html}");
    assert!(html.contains("@platform-team"), "{html}");
    assert!(html.contains("An incident fix outranks polish."), "{html}");
    assert!(html.contains("Tolerate ≤ 3"), "{html}");
    assert!(html.contains("Soft rubric · judged by host"), "{html}");
    assert!(
        html.contains("Is each function name a verb phrase?"),
        "{html}"
    );
}
