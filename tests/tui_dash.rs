//! Headless `ratatui::backend::TestBackend` tests for the `wh dash` Notebook
//! TUI, covering the animated isometric Whetstone logo + Purpose + Campaigns +
//! Categories/Changelog TOC on p. 1, page-turning through Category ->
//! Principle -> Hard Rule (stage sweep + examples + margin notes) -> Soft
//! Rubric Rule (numbered criteria + pass/flag/unsure), sibling flipping,
//! `$EDITOR` draft round-trip, read-only guards, rubric bounds, and static
//! HTML export.

use std::path::Path;
use std::process::Command;

use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use whetstone::domain::ActorKind;
use whetstone::service::{ChangeKind, ChangeRequest, CommandService, ServiceRequest, ServiceState};
use whetstone::tui::anim::Animator;
use whetstone::tui::book::Page;
use whetstone::tui::editor::{template_for_new, NewRecordKind};
use whetstone::tui::theme::Theme;
use whetstone::tui::{App, Overlay};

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

/// Build a repo holding the full 5-tier cascade:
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

#[test]
fn notebook_tui_turns_from_contents_through_category_principle_and_hard_soft_rules() {
    let repo = rich_repo();
    let page = whetstone::service::load_page(repo.path()).expect("load page");
    let mut app = App::from_page(
        repo.path().to_path_buf(),
        page,
        false,
        ActorKind::Person,
        Theme::monochrome(),
        Animator::settled(),
    );

    // 1. Cover / Table of Contents (p. 1): Logo + Purpose + Campaigns + Categories TOC + Changelog
    let cover = render_text(&app, 100, 44);
    assert!(
        cover.contains("W H E T S T O N E"),
        "Wordmark visible:\n{cover}"
    );
    assert!(
        cover.contains("▄▄██▄▄"),
        "Isometric stone logo visible:\n{cover}"
    );
    assert!(cover.contains("PURPOSE"), "Purpose section:\n{cover}");
    assert!(cover.contains("Ship clear, dependable code."), "{cover}");
    assert!(cover.contains("CAMPAIGNS"), "Campaigns section:\n{cover}");
    assert!(
        cover.contains("3→0"),
        "Measured campaign progress:\n{cover}"
    );
    assert!(cover.contains("TABLE OF CONTENTS"), "{cover}");
    assert!(cover.contains("Clarity"), "Category in TOC:\n{cover}");
    assert!(
        cover.contains("@platform-team"),
        "Category owner in TOC:\n{cover}"
    );
    assert!(
        cover.contains("Changelog & Retired"),
        "Changelog in TOC:\n{cover}"
    );

    // 2. Press `2` to turn straight to the `Clarity` Category page (1 = Campaign, 2 = Clarity)
    app.handle_key(key(KeyCode::Char('2')));
    assert_eq!(
        app.current,
        Page::Category {
            id: "clarity".into()
        }
    );
    let cat_page = render_text(&app, 100, 36);
    assert!(
        cat_page.contains("CATEGORY  ·  @platform-team"),
        "{cat_page}"
    );
    assert!(
        cat_page.contains("Leave no debug macros or vague names."),
        "{cat_page}"
    );
    assert!(
        cat_page.contains("1/1 hard proven · 1 rubric"),
        "Mechanical tally stays separate from rubrics:\n{cat_page}"
    );

    // 3. Turn to `principle.clean-code` (item 1 on Clarity page)
    app.handle_key(key(KeyCode::Char('1')));
    assert!(matches!(
        &app.current,
        Page::Principle { id, .. } if id == "principle.clean-code"
    ));
    let prin_page = render_text(&app, 100, 36);
    assert!(prin_page.contains("PRINCIPLE"), "{prin_page}");
    assert!(prin_page.contains("YIELDS TO"), "{prin_page}");
    assert!(
        prin_page.contains("An incident fix outranks polish."),
        "{prin_page}"
    );
    assert!(
        prin_page.contains("RULES SERVING THIS PRINCIPLE (2)"),
        "{prin_page}"
    );
    assert!(prin_page.contains("tolerate ≤ 3"), "{prin_page}");
    assert!(prin_page.contains("soft · rubric (3)"), "{prin_page}");

    // 4. Turn to Rule 1 (`rule.clear-names` — soft rubric sorts first alphabetically)
    app.handle_key(key(KeyCode::Char('1')));
    assert!(matches!(
        &app.current,
        Page::Rule { id, .. } if id == "rule.clear-names"
    ));
    let rubric_page = render_text(&app, 100, 44);
    assert!(
        rubric_page.contains("SOFT RUBRIC (3 criteria)"),
        "{rubric_page}"
    );
    assert!(rubric_page.contains("judged by host"), "{rubric_page}");
    assert!(
        rubric_page.contains("Is each function name a verb phrase?"),
        "{rubric_page}"
    );
    assert!(rubric_page.contains("fn load_rulebook()"), "{rubric_page}");
    assert!(rubric_page.contains("fn data()"), "{rubric_page}");
    assert!(
        rubric_page.contains("Unsure when matching a wire trait."),
        "{rubric_page}"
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

    // 5. Flip `]` to sibling Rule 2 (`rule.no-dbg` — hard AST tolerate rule)
    app.handle_key(key(KeyCode::Char(']')));
    assert!(matches!(
        &app.current,
        Page::Rule { id, .. } if id == "rule.no-dbg"
    ));
    let hard_page = render_text(&app, 100, 44);
    assert!(hard_page.contains("TOLERATE ≤ 3"), "{hard_page}");
    assert!(hard_page.contains("HARD · ast"), "{hard_page}");
    assert!(hard_page.contains("✓ proven"), "{hard_page}");
    assert!(
        hard_page.contains("PUSH"),
        "Stage sweep rendered:\n{hard_page}"
    );
    assert!(hard_page.contains("MUST FLAG"), "{hard_page}");
    assert!(
        hard_page.contains("▸ Margin notes (press d):"),
        "{hard_page}"
    );
    assert!(
        !hard_page.contains("wh explain rule.no-dbg"),
        "CLI hidden in margin notes until d:\n{hard_page}"
    );

    // Expand margin notes (`d`)
    app.handle_key(key(KeyCode::Char('d')));
    let hard_notes = render_text(&app, 100, 52);
    assert!(
        hard_notes.contains("wh explain rule.no-dbg"),
        "{hard_notes}"
    );

    // 6. Narrow 80x24 check + jump to Changelog (`g`) + back to Contents (`c`)
    let narrow = render_text(&app, 80, 24);
    assert!(narrow.contains("rule.no-dbg"), "{narrow}");
    app.handle_key(key(KeyCode::Char('g')));
    assert_eq!(app.current, Page::Changelog);
    let log_page = render_text(&app, 100, 36);
    assert!(log_page.contains("Adopt full hierarchy."), "{log_page}");
    app.handle_key(key(KeyCode::Char('c')));
    assert_eq!(app.current, Page::Contents);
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
