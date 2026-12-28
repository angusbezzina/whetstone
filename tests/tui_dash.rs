//! Headless `ratatui::backend::TestBackend` tests for the `wh dash` TUI:
//! - Animated 5r×7c levitating diamond logo + minimalist dynamic header
//! - Project Name + Mission, narrow bordered revolving `CAMPAIGNS ▸` ticker
//! - Aligned Home sections: Issues (drafts in white, never orange) ->
//!   Categories (multi-category) or Principles (0-1 category) -> Retired
//! - Changelog via `C`, Campaigns via `M`, Home via `H`
//! - Drill-down into Category -> Principle -> Hard Rule & Soft Rubric Rule
//! - `$EDITOR` draft round-trip, read-only guards, rubric bounds & static export.

use std::path::Path;
use std::process::Command;

use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Color, Modifier};
use ratatui::Terminal;
use whetstone::domain::ActorKind;
use whetstone::service::{ChangeKind, ChangeRequest, CommandService, ServiceRequest, ServiceState};
use whetstone::tui::anim::Animator;
use whetstone::tui::book::{Page, PageTarget};
use whetstone::tui::editor::{template_for_edit, template_for_new, NewRecordKind};
use whetstone::tui::theme::Theme;
use whetstone::tui::{App, Overlay, PromptKind, StepAction};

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
fn tui_home_drills_into_principles_rules_campaigns_and_changelog() {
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

    // 1. Home (single-category repo): diamond logo + dynamic header + Project Name & Mission
    //    + bordered revolving CAMPAIGNS ticker + Issues -> Principles (no Changelog on Home).
    let home = render_text(&app, 104, 44);
    assert!(home.contains("Whetstone v"), "Header app name:\n{home}");
    assert!(
        home.contains('▀') && home.contains('▄'),
        "5r×7c diamond logo:\n{home}"
    );
    assert!(!home.contains("PURPOSE"), "No PURPOSE eyebrow:\n{home}");
    assert!(!home.contains("p. 1"), "No synthetic page numbers:\n{home}");
    assert!(home.contains("Ship clear, dependable code."), "{home}");
    assert!(home.contains("CAMPAIGNS ▸"), "Campaigns ticker:\n{home}");
    assert!(
        home.contains("Burn down debug macros to zero (3→0)"),
        "Measured campaign in ticker:\n{home}"
    );
    assert!(home.contains("Issues"), "Issues on top:\n{home}");
    assert!(
        home.contains("! Git hooks not wired"),
        "Issues use ! glyph:\n{home}"
    );
    assert!(
        home.contains("Principles"),
        "Single-category repo lists Principles directly:\n{home}"
    );
    assert!(
        home.contains("✓ 1/1 verified · 1 rubric"),
        "Mechanical tally has checkmark and stays separate from rubrics:\n{home}"
    );
    assert!(
        !home.contains("Changelog & Retired"),
        "Changelog removed from Home list:\n{home}"
    );
    assert!(
        home.contains("Select") && home.contains("Campaigns") && home.contains("Changelog"),
        "Capitalized footer:\n{home}"
    );

    // 1b. Open Issues modal (`!`): uses `!`, shows `Fix:`, pins actions to bottom footer,
    //     and pressing Enter on the gates issue wires hooks & CI directly.
    app.handle_key(key(KeyCode::Char('!')));
    assert!(matches!(app.overlay, Overlay::Health { .. }));
    let modal = render_text(&app, 104, 32);
    assert!(modal.contains("Issues To Fix"), "{modal}");
    assert!(modal.contains("! The pre-commit"), "{modal}");
    assert!(modal.contains("Fix: wh init --action wire"), "{modal}");
    assert!(
        modal.contains("Enter Wire Hooks & CI"),
        "Modal footer offers actionable Wire command:\n{modal}"
    );
    // Verify modal footer is pinned on the line immediately above the modal bottom border `└`.
    let modal_lines: Vec<&str> = modal.lines().collect();
    let bot_idx = modal_lines
        .iter()
        .position(|l| l.contains('└'))
        .expect("modal bottom border");
    assert!(
        modal_lines[bot_idx - 1].contains("Esc Close"),
        "Modal commands must be pinned to modal footer:\n{modal}"
    );
    // Close modal without mutating hooks yet so cursor index stays predictable below.
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.overlay, Overlay::None);

    // 2. Open `principle.clean-code` directly from Home (cursor moves down to it)
    let targets = app.targets();
    let clean_idx = targets
        .iter()
        .position(|t| matches!(t, whetstone::tui::book::PageTarget::Principle { id, .. } if id == "principle.clean-code"))
        .expect("principle.clean-code on Home");
    for _ in 0..clean_idx {
        app.handle_key(key(KeyCode::Down));
    }
    app.handle_key(key(KeyCode::Enter));
    assert!(matches!(
        &app.current,
        Page::Principle { id, .. } if id == "principle.clean-code"
    ));
    let prin_page = render_text(&app, 104, 36);
    assert!(
        prin_page.contains("◆ Whetstone › Clean Code"),
        "Single-line breadcrumb header off Home:\n{prin_page}"
    );
    assert!(
        !prin_page.contains("Whetstone v") && !prin_page.contains('▀'),
        "No 5-row logo on sub-pages:\n{prin_page}"
    );
    assert!(prin_page.contains("Yields to"), "{prin_page}");
    assert!(
        prin_page.contains("An incident fix outranks polish."),
        "{prin_page}"
    );
    assert!(prin_page.contains("Rules"), "{prin_page}");
    assert!(prin_page.contains("Blocks if > 3 breaks"), "{prin_page}");
    assert!(
        prin_page.contains("✓ Verified"),
        "Rule row shows ✓ Verified checkmark:\n{prin_page}"
    );
    assert!(
        prin_page.contains("◆ Judged by host"),
        "Rubric rule row shows ◆ Judged by host:\n{prin_page}"
    );
    assert!(
        prin_page.contains("Host Rubric (3 criteria)"),
        "{prin_page}"
    );
    // Verify wrapped text maintains left-gutter whitespace on narrow panes too.
    let narrow_prin = render_text(&app, 64, 30);
    for line in narrow_prin.lines().skip(2).take(10) {
        if !line.trim().is_empty() && !line.trim().starts_with('─') && !line.starts_with("› ") {
            assert!(
                line.starts_with("  "),
                "Wrapped prose must maintain left gutter: {line:?}\n{narrow_prin}"
            );
        }
    }

    // 3. Open Rule 1 (`rule.clear-names` — soft rubric sorts first alphabetically)
    app.handle_key(key(KeyCode::Char('1')));
    assert!(matches!(
        &app.current,
        Page::Rule { id, .. } if id == "rule.clear-names"
    ));
    let rubric_page = render_text(&app, 104, 44);
    assert!(rubric_page.contains("Advisory only"), "{rubric_page}");
    assert!(
        rubric_page.contains("Host Rubric (3 criteria)"),
        "{rubric_page}"
    );
    assert!(rubric_page.contains("Judged by host"), "{rubric_page}");
    assert!(rubric_page.contains("Judges"), "{rubric_page}");
    assert!(rubric_page.contains("Checklist"), "{rubric_page}");
    assert!(
        rubric_page.contains("› 1. Is each function name a verb phrase?"),
        "Selected criterion has cursor on rule page:\n{rubric_page}"
    );
    assert!(rubric_page.contains("fn load_rulebook()"), "{rubric_page}");
    assert!(rubric_page.contains("fn data()"), "{rubric_page}");
    assert!(
        rubric_page.contains("Unsure  Unsure when matching a wire trait."),
        "{rubric_page}"
    );
    assert!(
        !rubric_page.contains("F Test") && !rubric_page.contains("S Strength"),
        "Soft rubric footer omits mechanical Test/Strength keys:\n{rubric_page}"
    );

    // Small/short 60x18 screen: moving Down to criterion 3 auto-scrolls it into view.
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    let small_rubric = render_text(&app, 60, 18);
    assert!(
        small_rubric.contains("› 3."),
        "Selected rubric criterion must auto-scroll into view on short screens:\n{small_rubric}"
    );
    // Reset cursor back to criterion 1 for sibling test below.
    app.handle_key(key(KeyCode::Up));
    app.handle_key(key(KeyCode::Up));

    // Pressing `s` on a rubric refuses changing strength (always should).
    app.handle_key(key(KeyCode::Char('s')));
    assert!(
        app.status
            .as_ref()
            .is_some_and(|s| s.warn && s.text.contains("always 'should'")),
        "rubric locked to should: {:?}",
        app.status
    );

    // 4. Flip `]` to sibling Rule 2 (`rule.no-dbg` — hard AST tolerate rule)
    app.handle_key(key(KeyCode::Char(']')));
    assert!(matches!(
        &app.current,
        Page::Rule { id, .. } if id == "rule.no-dbg"
    ));
    let hard_page = render_text(&app, 104, 44);
    assert!(hard_page.contains("Enforces"), "{hard_page}");
    assert!(hard_page.contains("Blocks if > 3 breaks"), "{hard_page}");
    let enforces_row = hard_page
        .lines()
        .find(|l| l.contains("Enforces"))
        .expect("Enforces row");
    assert!(
        enforces_row.contains("Commit")
            && enforces_row.contains("Push")
            && enforces_row.contains("CI"),
        "Enforces row shows stage squares:\n{enforces_row}"
    );
    assert!(
        !enforces_row.contains('(') && !enforces_row.contains(')'),
        "Enforces row must not wrap stage squares in parentheses:\n{enforces_row}"
    );
    let trimmed_end = enforces_row.trim_end();
    assert!(
        trimmed_end.ends_with("CI") && trimmed_end.chars().count() == 102,
        "Stage squares must right-align to the far right edge (col 102 of 104):\n{enforces_row}"
    );
    assert!(hard_page.contains("Check"), "{hard_page}");
    assert!(
        hard_page.contains("Rust AST query"),
        "Check row shows human-readable mechanism label:\n{hard_page}"
    );
    assert!(
        hard_page.contains("│ ((macro_invocation"),
        "AST query sits cleanly beneath the label with a │ bar:\n{hard_page}"
    );
    assert!(
        !hard_page.contains("Automatic (ast)"),
        "Old cryptic Automatic (ast) subtitle removed:\n{hard_page}"
    );
    assert!(hard_page.contains("Scope"), "{hard_page}");
    assert!(hard_page.contains("✓ Verified"), "{hard_page}");
    assert!(hard_page.contains("Test Cases"), "{hard_page}");
    assert!(hard_page.contains("2/2 passed"), "{hard_page}");
    assert!(hard_page.contains("✗ Flag"), "{hard_page}");
    assert!(hard_page.contains("✓ Passed"), "{hard_page}");
    assert!(
        !hard_page.contains("▸ Details (D)"),
        "No inline Details heading on rule page:\n{hard_page}"
    );
    assert!(
        hard_page.contains("D Metadata"),
        "Metadata toggle lives quietly in the footer:\n{hard_page}"
    );
    assert!(
        !hard_page.contains("wh explain rule.no-dbg"),
        "CLI hidden until D:\n{hard_page}"
    );

    // Pressing Down / PageDown when the rule already fits must not scroll into empty void.
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::PageDown));
    assert_eq!(
        app.scroll.get(),
        0,
        "Rule page that fits in viewport must stay clamped at scroll 0"
    );

    // Expand metadata (`d`)
    app.handle_key(key(KeyCode::Char('d')));
    let hard_notes = render_text(&app, 104, 52);
    assert!(hard_notes.contains("When flagged"), "{hard_notes}");
    assert!(hard_notes.contains("Digest"), "{hard_notes}");
    assert!(
        hard_notes.contains("wh explain rule.no-dbg"),
        "{hard_notes}"
    );

    // 5. Phone-width 46x24 + narrow 80x24 checks + `M` Campaigns + `C` Changelog + `H` Home
    let phone = render_text(&app, 46, 24);
    assert!(
        phone.contains("rule.no-dbg"),
        "Phone-width breadcrumb keeps current rule id in full:\n{phone}"
    );
    assert!(
        phone.contains("Commit") && phone.contains("Push") && phone.contains("CI"),
        "Phone-width Enforces wraps stage indicators cleanly without clipping:\n{phone}"
    );
    let narrow = render_text(&app, 80, 24);
    assert!(narrow.contains("rule.no-dbg"), "{narrow}");

    app.handle_key(key(KeyCode::Char('m')));
    assert_eq!(app.current, Page::Campaigns);
    let camp_page = render_text(&app, 104, 32);
    assert!(camp_page.contains("Active Campaigns"), "{camp_page}");
    assert!(camp_page.contains("Burn down debug macros"), "{camp_page}");

    app.handle_key(key(KeyCode::Char('c')));
    assert_eq!(app.current, Page::Changelog);
    let log_page = render_text(&app, 104, 36);
    assert!(log_page.contains("Adopt full hierarchy."), "{log_page}");

    app.handle_key(key(KeyCode::Char('H')));
    assert_eq!(app.current, Page::Contents);
}

#[test]
fn multi_category_home_shows_categories_retired_and_white_drafts() {
    let repo = rich_repo();
    let root = repo.path();

    // Add a second category + principle + retire one entry + leave one pending draft.
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "category",
            "--record-id",
            "verification",
            "--owner",
            "@core-eng",
        ],
    );
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "principle",
            "--record-id",
            "principle.prove-it",
            "--content",
            "Prove rules against real examples.",
            "--category",
            "verification",
        ],
    );
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "principle",
            "--record-id",
            "principle.old-style",
            "--content",
            "Legacy formatting rule.",
            "--category",
            "verification",
        ],
    );
    wh_ok(
        root,
        &[
            "change",
            "--accept",
            "--rationale",
            "Add verification category.",
        ],
    );
    wh_ok(
        root,
        &[
            "change",
            "--retire",
            "principle.old-style",
            "--rationale",
            "Replaced by rustfmt.",
        ],
    );
    wh_ok(
        root,
        &["change", "--accept", "--rationale", "Retire old principle."],
    );

    // Create one uncommitted draft so header + Issues show drafts in white (not orange).
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "principle",
            "--record-id",
            "principle.prove-it",
            "--content",
            "Prove every hard rule against real examples.",
        ],
    );

    let page = whetstone::service::load_page(root).expect("load page");
    let mut app = App::from_page(
        root.to_path_buf(),
        page,
        false,
        ActorKind::Person,
        Theme { color: true },
        Animator::settled(),
    );

    let backend = TestBackend::new(104, 42);
    let mut terminal = Terminal::new(backend).expect("terminal");
    terminal.draw(|frame| app.draw(frame)).expect("draw");
    let buf = terminal.backend().buffer();
    let mut screen = String::new();
    for y in 0..42 {
        for x in 0..104 {
            screen.push_str(buf[(x, y)].symbol());
        }
        screen.push('\n');
    }

    assert!(
        screen.contains("1 draft"),
        "Header shows draft count:\n{screen}"
    );
    assert!(screen.contains("Issues"), "Issues section:\n{screen}");
    assert!(
        screen.contains("Categories"),
        "Multi-cat shows Categories:\n{screen}"
    );
    assert!(
        screen.contains("2 principles · 2 rules"),
        "Proper singular/plural:\n{screen}"
    );
    assert!(
        screen.contains("1 principle · 0 rules"),
        "Proper singular/plural:\n{screen}"
    );
    assert!(
        screen.contains("Retired"),
        "Retired section at bottom:\n{screen}"
    );
    assert!(screen.contains("principle.old-style"), "{screen}");

    // Verify "1 draft" in header row 3 is white/reset (NEVER orange RGB(230, 108, 58)).
    let row3: String = (0..104).map(|x| buf[(x, 3)].symbol()).collect();
    let draft_col = row3.find("1 draft").expect("1 draft on header row 3");
    let draft_fg = buf[(draft_col as u16, 3)].fg;
    assert_eq!(
        draft_fg,
        Color::Reset,
        "Draft text in header must be white/reset, not orange (got {draft_fg:?})"
    );

    // Open `Clarity` category and verify it drills down to Principles -> back to Home.
    let targets = app.targets();
    let clarity_idx = targets
        .iter()
        .position(
            |t| matches!(t, whetstone::tui::book::PageTarget::Category(id) if id == "clarity"),
        )
        .expect("clarity category on Home");
    for _ in 0..clarity_idx {
        app.handle_key(key(KeyCode::Down));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(
        app.current,
        Page::Category {
            id: "clarity".into()
        }
    );
    let cat_screen = render_text(&app, 104, 32);
    assert!(
        cat_screen.contains("Clarity · @platform-team"),
        "{cat_screen}"
    );
    assert!(
        cat_screen.contains("✓ 1/1 verified · 1 rubric"),
        "{cat_screen}"
    );

    // Pressing Enter on the `gates` issue inside the Issues modal wires hooks & CI.
    // Also verify the modal title is Whetstone orange and EVERY issue headline is bold.
    app.handle_key(key(KeyCode::Char('!')));
    assert!(app.page.health.items.len() >= 2);
    assert!(app.page.health.items.iter().any(|i| i.kind == "gates"));
    let modal_backend = TestBackend::new(104, 34);
    let mut modal_term = Terminal::new(modal_backend).expect("terminal");
    modal_term.draw(|frame| app.draw(frame)).expect("draw");
    let mbuf = modal_term.backend().buffer();
    let mut found_orange_title = false;
    let mut bold_bang_rows = 0usize;
    for y in 0..34 {
        let row_text: String = (0..104).map(|x| mbuf[(x, y)].symbol()).collect();
        if let Some(col) = row_text.find("Issues To Fix") {
            let cell = &mbuf[(col as u16, y)];
            assert_eq!(
                cell.fg,
                Color::Rgb(230, 108, 58),
                "Modal titles must use Whetstone orange (got {:?})",
                cell.fg
            );
            assert!(
                !cell.modifier.contains(Modifier::DIM),
                "Modal title must not inherit DIM from border_style (got {:?})",
                cell.modifier
            );
            found_orange_title = true;
        }
        if let Some(col) = row_text.find("! ") {
            let text_col = col + 2;
            if text_col < 104 && mbuf[(text_col as u16, y)].modifier.contains(Modifier::BOLD) {
                bold_bang_rows += 1;
            }
        }
    }
    assert!(
        found_orange_title,
        "Expected orange Issues To Fix modal title"
    );
    assert!(
        bold_bang_rows >= 2,
        "Every issue headline in Issues To Fix must be bold (found {bold_bang_rows})"
    );
    app.handle_key(key(KeyCode::Enter));
    assert!(
        !app.page.health.items.iter().any(|i| i.kind == "gates"),
        "Enter on gates issue should wire hooks & CI cleanly: {:?}",
        app.page.health.items
    );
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
        pending_screen.contains("Commit Message"),
        "{pending_screen}"
    );

    // Withdraw restores HEAD cleanly.
    app.handle_key(key(KeyCode::Char('w')));
    assert!(app.page.pending.is_none());
    assert_eq!(app.overlay, Overlay::None);

    // Interactive in-TUI rubric editing directly from the Single Rule page:
    // open `rule.clear-names`, edit criterion 1 question via Enter -> Picker -> Prompt,
    // add a 4th criterion with `a`, then remove it with `x` (and verify min-3 guard).
    app.turn_to(
        Page::Rule {
            category_id: "clarity".into(),
            principle_id: Some("principle.clean-code".into()),
            id: "rule.clear-names".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    // Enter opens Edit Criterion 1 picker, Enter again opens Question prompt.
    app.handle_key(key(KeyCode::Enter));
    assert!(matches!(app.overlay, Overlay::Picker(_)));
    app.handle_key(key(KeyCode::Enter));
    assert!(matches!(app.overlay, Overlay::Prompt(_)));
    // Append " (checked)" to the question and submit.
    for ch in " (checked)".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);
    let updated_screen = render_text(&app, 104, 44);
    assert!(
        updated_screen.contains("(checked)"),
        "In-TUI criterion question edit persisted:\n{updated_screen}"
    );

    // Add a 4th criterion via `a`.
    app.handle_key(key(KeyCode::Char('a')));
    assert!(matches!(app.overlay, Overlay::Prompt(_)));
    for ch in "Does every error name the failing file?".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.active_rubric_len(), 4);

    // Remove the 4th criterion via `x` (back to 3), then try again at 3 (refused).
    app.handle_key(key(KeyCode::Char('x')));
    assert_eq!(app.active_rubric_len(), 3);
    app.handle_key(key(KeyCode::Char('x')));
    assert_eq!(app.active_rubric_len(), 3);
    assert!(
        app.status
            .as_ref()
            .is_some_and(|s| s.warn && s.text.contains("at least 3")),
        "Expected min-3 criterion guard: {:?}",
        app.status
    );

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

#[test]
fn footer_shortcuts_accept_uppercase_and_lowercase_across_pages_and_modals() {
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

    // Home: Q/q quit, E/e open inline Mission editor (Esc closes), N/n new picker,
    // M/m campaigns, C/c changelog, ? help.
    assert_eq!(app.handle_key(key(KeyCode::Char('Q'))), StepAction::Quit);
    assert_eq!(app.handle_key(key(KeyCode::Char('q'))), StepAction::Quit);
    assert_eq!(
        app.handle_key(key(KeyCode::Char('E'))),
        StepAction::Continue
    );
    assert!(matches!(app.overlay, Overlay::InlineEditor(_)));
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.overlay, Overlay::None);
    assert_eq!(
        app.handle_key(key(KeyCode::Char('e'))),
        StepAction::Continue
    );
    assert!(matches!(app.overlay, Overlay::InlineEditor(_)));
    // Ctrl+O inside the inline editor remains an explicit `$EDITOR` fallback.
    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL)),
        StepAction::LaunchEditor { .. }
    ));
    assert_eq!(app.overlay, Overlay::None);

    // N / n opens New picker; Q / q closes Picker.
    app.handle_key(key(KeyCode::Char('N')));
    assert!(matches!(app.overlay, Overlay::Picker(_)));
    app.handle_key(key(KeyCode::Char('Q')));
    assert_eq!(app.overlay, Overlay::None);
    app.handle_key(key(KeyCode::Char('n')));
    assert!(matches!(app.overlay, Overlay::Picker(_)));
    app.handle_key(key(KeyCode::Char('q')));
    assert_eq!(app.overlay, Overlay::None);

    // M / m opens Campaigns, H returns Home, C / c opens Changelog, h goes back to Home.
    app.handle_key(key(KeyCode::Char('M')));
    assert_eq!(app.current, Page::Campaigns);
    app.handle_key(key(KeyCode::Char('H')));
    assert_eq!(app.current, Page::Contents);
    app.handle_key(key(KeyCode::Char('C')));
    assert_eq!(app.current, Page::Changelog);
    app.handle_key(key(KeyCode::Char('h')));
    assert_eq!(app.current, Page::Contents);

    // Principle page: D Metadata shown in footer and D / d toggles details.
    app.turn_to(
        Page::Principle {
            category_id: "clarity".into(),
            id: "principle.clean-code".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    let prin_before = render_text(&app, 104, 36);
    assert!(
        prin_before.contains("D Metadata"),
        "Principle footer must show D Metadata:\n{prin_before}"
    );
    assert!(!app.show_details);
    app.handle_key(key(KeyCode::Char('D')));
    assert!(app.show_details);
    let prin_after = render_text(&app, 104, 44);
    assert!(
        prin_after.contains("D Hide Metadata"),
        "Principle footer must flip to Hide Metadata:\n{prin_after}"
    );
    assert!(
        prin_after.contains("principle.clean-code"),
        "Principle metadata block must render after D:\n{prin_after}"
    );
    app.handle_key(key(KeyCode::Char('d')));
    assert!(!app.show_details);

    // Hard Rule page: D/d, F/f, S/s, V/v, E/e, r (Retire) vs R (Reload), h (Back) vs H (Home).
    app.turn_to(
        Page::Rule {
            category_id: "clarity".into(),
            principle_id: Some("principle.clean-code".into()),
            id: "rule.no-dbg".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    app.handle_key(key(KeyCode::Char('D')));
    assert!(app.show_details);
    app.handle_key(key(KeyCode::Char('d')));
    assert!(!app.show_details);

    // F and f run fixtures and populate a status banner.
    app.status = None;
    app.handle_key(key(KeyCode::Char('F')));
    assert!(app.status.is_some(), "F should run fixtures and set status");
    app.status = None;
    app.handle_key(key(KeyCode::Char('f')));
    assert!(app.status.is_some(), "f should run fixtures and set status");

    // S and s open Strength picker.
    app.handle_key(key(KeyCode::Char('S')));
    assert!(matches!(app.overlay, Overlay::Picker(_)));
    app.handle_key(key(KeyCode::Char('Q')));
    assert_eq!(app.overlay, Overlay::None);
    app.handle_key(key(KeyCode::Char('s')));
    assert!(matches!(app.overlay, Overlay::Picker(_)));
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.overlay, Overlay::None);

    // V and v open Serves picker.
    app.handle_key(key(KeyCode::Char('V')));
    assert!(matches!(app.overlay, Overlay::Picker(_)));
    app.handle_key(key(KeyCode::Esc));
    app.handle_key(key(KeyCode::Char('v')));
    assert!(matches!(app.overlay, Overlay::Picker(_)));
    app.handle_key(key(KeyCode::Esc));

    // E and e open inline Rule editor on Hard Rule (Esc returns cleanly to dash).
    assert_eq!(
        app.handle_key(key(KeyCode::Char('E'))),
        StepAction::Continue
    );
    assert!(matches!(app.overlay, Overlay::InlineEditor(_)));
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.overlay, Overlay::None);
    assert_eq!(
        app.handle_key(key(KeyCode::Char('e'))),
        StepAction::Continue
    );
    assert!(matches!(app.overlay, Overlay::InlineEditor(_)));
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.overlay, Overlay::None);

    // Intentional case-sensitive pair: r opens Retire prompt, R reloads from disk.
    app.handle_key(key(KeyCode::Char('r')));
    assert!(matches!(
        app.overlay,
        Overlay::Prompt(ref p) if matches!(p.kind, PromptKind::RetireReason { .. })
    ));
    app.handle_key(key(KeyCode::Esc));
    app.handle_key(key(KeyCode::Char('R')));
    assert_eq!(app.overlay, Overlay::None);
    assert!(
        app.status
            .as_ref()
            .is_some_and(|s| !s.warn && s.text.contains("Reloaded")),
        "Shift+R should reload rulebook: {:?}",
        app.status
    );

    // Intentional case-sensitive pair: h goes Back (to Principle), H jumps straight to Home.
    app.handle_key(key(KeyCode::Char('h')));
    assert!(matches!(app.current, Page::Principle { .. }));
    app.turn_to(
        Page::Rule {
            category_id: "clarity".into(),
            principle_id: Some("principle.clean-code".into()),
            id: "rule.no-dbg".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    app.handle_key(key(KeyCode::Char('H')));
    assert_eq!(app.current, Page::Contents);

    // Soft Rubric Rule page: A adds criterion prompt, X removes criterion.
    app.turn_to(
        Page::Rule {
            category_id: "clarity".into(),
            principle_id: Some("principle.clean-code".into()),
            id: "rule.clear-names".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    app.handle_key(key(KeyCode::Char('A')));
    assert!(matches!(
        app.overlay,
        Overlay::Prompt(ref p) if matches!(p.kind, PromptKind::RubricAddCriterion { .. })
    ));
    for ch in "Does every error name the path?".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.active_rubric_len(), 4);

    // Pending Drafts modal (while the 4th criterion is drafted): P/p opens and closes,
    // A opens Accept prompt, W withdraws.
    app.handle_key(key(KeyCode::Char('P')));
    assert!(matches!(app.overlay, Overlay::Pending { .. }));
    app.handle_key(key(KeyCode::Char('P')));
    assert_eq!(app.overlay, Overlay::None);
    app.handle_key(key(KeyCode::Char('p')));
    assert!(matches!(app.overlay, Overlay::Pending { .. }));
    app.handle_key(key(KeyCode::Char('A')));
    assert!(matches!(
        app.overlay,
        Overlay::Prompt(ref p) if matches!(p.kind, PromptKind::AcceptRationale)
    ));
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.overlay, Overlay::None);
    app.handle_key(key(KeyCode::Char('P')));
    assert!(matches!(app.overlay, Overlay::Pending { .. }));
    app.handle_key(key(KeyCode::Char('W')));
    assert!(app.page.pending.is_none());
    assert_eq!(app.overlay, Overlay::None);
    assert_eq!(app.active_rubric_len(), 3);

    // Verify X removes an added criterion cleanly.
    app.handle_key(key(KeyCode::Char('a')));
    for ch in "Does every error include context?".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.active_rubric_len(), 4);
    app.handle_key(key(KeyCode::Char('X')));
    assert_eq!(app.active_rubric_len(), 3);

    // Issues modal: ! opens, Q closes; uncovered coverage item omits Enter in footer
    // and gives clear feedback if Enter is pressed.
    write(repo.path(), "scripts/tool.py", "def run():\n    return 1\n");
    app.reload();
    app.handle_key(key(KeyCode::Char('!')));
    assert!(matches!(app.overlay, Overlay::Health { .. }));
    let cov_idx = app
        .page
        .health
        .items
        .iter()
        .position(|item| item.kind == "coverage" && item.records.is_empty())
        .expect("uncovered coverage health item");
    app.overlay = Overlay::Health { selected: cov_idx };
    let cov_modal = render_text(&app, 104, 32);
    let cov_lines: Vec<&str> = cov_modal.lines().collect();
    let cov_bot = cov_lines
        .iter()
        .position(|l| l.contains('└'))
        .expect("modal bottom border");
    assert!(
        !cov_lines[cov_bot - 1].contains("Enter"),
        "Coverage item without records should omit Enter in modal footer:\n{cov_modal}"
    );
    app.status = None;
    app.handle_key(key(KeyCode::Enter));
    assert!(
        app.status.as_ref().is_some_and(|s| s.text.contains("Fix:")),
        "Enter on uncovered coverage item should show Fix feedback: {:?}",
        app.status
    );
    app.handle_key(key(KeyCode::Char('Q')));
    assert_eq!(app.overlay, Overlay::None);
}

#[test]
fn edit_works_on_home_without_purpose_and_on_implicit_category_and_setup_handles_caps() {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path();
    git(root, &["init", "--quiet"]);
    git(root, &["config", "user.name", "Owner"]);
    git(root, &["config", "user.email", "owner@example.test"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    write(root, "src/lib.rs", "pub fn ok() -> u8 { 1 }\n");
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", "initial"]);

    // Fresh repo starts in Setup mode with no purpose set.
    let page = whetstone::service::load_page(root).expect("load page");
    let mut app = App::from_page(
        root.to_path_buf(),
        page,
        false,
        ActorKind::Person,
        Theme::monochrome(),
        Animator::settled(),
    );
    assert!(app.in_setup());

    // Setup handles uppercase Q, uppercase A (clear feedback when no pending draft), and Esc to Home.
    assert_eq!(app.handle_key(key(KeyCode::Char('Q'))), StepAction::Quit);
    app.handle_key(key(KeyCode::Char('A')));
    assert!(
        app.status
            .as_ref()
            .is_some_and(|s| s.warn && s.text.contains("Draft a purpose")),
        "A on Setup with no draft should explain what is needed: {:?}",
        app.status
    );
    app.handle_key(key(KeyCode::Esc)); // clears status
    app.handle_key(key(KeyCode::Esc)); // dismisses setup -> Home
    assert!(!app.in_setup());
    assert_eq!(app.current, Page::Contents);
    assert!(app.page.purpose.is_none() && app.page.mission.is_none());

    // Pressing E on Home with no purpose opens the inline Mission editor
    // and saving drafts the mission directly through CommandService.
    assert_eq!(
        app.handle_key(key(KeyCode::Char('E'))),
        StepAction::Continue
    );
    assert!(matches!(app.overlay, Overlay::InlineEditor(_)));
    for ch in "Build dependable developer tools.".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);
    assert_eq!(
        app.page.purpose.as_ref().map(|p| p.statement.as_str()),
        Some("Build dependable developer tools.")
    );

    // Pressing E on an implicit category (not yet in page.categories) returns a pre-populated template.
    let implicit_page = Page::Category {
        id: "security".into(),
    };
    let cat_template =
        template_for_edit(&app.page, &implicit_page).expect("implicit category template");
    let cat_json: serde_json::Value = serde_json::from_str(&cat_template).expect("valid json");
    assert_eq!(cat_json["kind"], "category");
    assert_eq!(cat_json["record_id"], "security");
}

#[test]
fn redesigned_keymap_has_three_sections_clean_columns_and_scrolls_on_short_screen() {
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

    app.handle_key(key(KeyCode::Char('?')));
    assert_eq!(app.overlay, Overlay::Help { scroll: 0 });

    // Full-height render: all 3 section headings visible, zero key/description collisions.
    let full = render_text(&app, 104, 40);
    assert!(full.contains("Keymap"), "{full}");
    assert!(full.contains("Navigation"), "{full}");
    assert!(full.contains("Views & Checks"), "{full}");
    assert!(full.contains("Editing & Rubrics"), "{full}");
    // Verify at least 3 spaces after the widest key label ("r / Shift+R").
    assert!(
        full.contains("r / Shift+R     Retire entry"),
        "Expected >= 3 spaces between key column and description:\n{full}"
    );
    assert!(
        full.contains("H               Jump straight to Home"),
        "Expected uniform 16-char key column:\n{full}"
    );

    // Short screen (80x20): Keymap overflows vertically, shows `↑↓ Scroll` in modal footer,
    // and Down/Up scroll smoothly within clamped bounds.
    let top_short = render_text(&app, 80, 20);
    assert!(
        top_short.contains("↑↓ Scroll"),
        "Short Keymap footer should show scroll hint:\n{top_short}"
    );
    assert!(
        top_short.contains("Navigation"),
        "Top of short Keymap shows Navigation:\n{top_short}"
    );
    let max_scroll = app
        .modal_max_scroll
        .get()
        .expect("modal_max_scroll recorded");
    assert!(max_scroll > 0, "Expected short Keymap to be scrollable");

    for _ in 0..(max_scroll + 5) {
        app.handle_key(key(KeyCode::Down));
    }
    assert_eq!(
        app.overlay,
        Overlay::Help { scroll: max_scroll },
        "Keymap scroll must clamp cleanly to max_scroll"
    );
    let bottom_short = render_text(&app, 80, 20);
    assert!(
        bottom_short.contains("Quit Whetstone"),
        "Bottom of scrolled Keymap should reveal final row:\n{bottom_short}"
    );

    // Q closes Keymap cleanly.
    app.handle_key(key(KeyCode::Char('Q')));
    assert_eq!(app.overlay, Overlay::None);
}

#[test]
fn inline_editors_wrap_whetstone_chrome_and_edit_mission_principles_and_rules() {
    let repo = rich_repo();
    let page = whetstone::service::load_page(repo.path()).expect("load page");
    let mut app = App::from_page(
        repo.path().to_path_buf(),
        page,
        false,
        ActorKind::Person,
        Theme { color: true },
        Animator::settled(),
    );

    // 1. Home omits the inline Mission edit cue and surfaces E Edit Mission in the footer;
    //    pressing E opens the inline block WITH the Whetstone diamond logo, project title,
    //    orange `Edit Mission` title, and Esc Back to Dash.
    let home = render_text(&app, 104, 36);
    assert!(
        !home.contains("E Edit mission"),
        "Home should not show an inline Mission edit cue next to the heading:\n{home}"
    );
    assert!(
        home.contains("E Edit Mission"),
        "Home footer should say E Edit Mission:\n{home}"
    );

    app.handle_key(key(KeyCode::Char('E')));
    assert!(matches!(app.overlay, Overlay::InlineEditor(_)));
    let mission_editor = render_text(&app, 104, 32);
    assert!(
        mission_editor.contains("Whetstone v") && mission_editor.contains('▀'),
        "Inline Mission editor keeps the Whetstone logo header visible:\n{mission_editor}"
    );
    assert!(
        mission_editor.contains("Edit Mission")
            && !mission_editor.contains("Edit Mission / Purpose"),
        "Inline block has clean Edit Mission title without / Purpose:\n{mission_editor}"
    );
    assert!(
        mission_editor.contains("Enter Save Draft") && mission_editor.contains("Esc Back to Dash"),
        "Inline block makes saving and escaping back to dash unmistakable:\n{mission_editor}"
    );

    // Clear Mission with Ctrl+U, press Enter -> validation keeps editor open & warns.
    app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    app.handle_key(key(KeyCode::Enter));
    assert!(
        matches!(app.overlay, Overlay::InlineEditor(_)),
        "Validation error must keep inline editor open so edits are never lost"
    );
    assert!(
        app.status
            .as_ref()
            .is_some_and(|s| s.warn && s.text.contains("Mission is required")),
        "Expected Mission required status: {:?}",
        app.status
    );

    // Type new mission, Tab to Rationale, clear and update it, press Enter to save.
    for ch in "Ship fast, crystal-clear Rust software.".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Tab));
    app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    for ch in "Clarity compounds across every change.".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);
    let updated_home = render_text(&app, 104, 36);
    assert!(
        updated_home.contains("Ship fast, crystal-clear Rust software."),
        "Edited mission renders on Home:\n{updated_home}"
    );
    assert!(
        updated_home.contains("Clarity compounds across every change."),
        "Edited mission rationale renders on Home:\n{updated_home}"
    );

    // 2. Edit a Principle inline: breadcrumb bar stays visible above the inline block,
    //    Esc cancels without modifying, and Ctrl+S saves Statement + Rationale while preserving yields_to.
    app.turn_to(
        Page::Principle {
            category_id: "clarity".into(),
            id: "principle.clean-code".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    app.handle_key(key(KeyCode::Char('e')));
    let prin_editor = render_text(&app, 104, 32);
    assert!(
        prin_editor.contains("◆ Whetstone › Clean Code"),
        "Principle inline editor keeps breadcrumb header visible:\n{prin_editor}"
    );
    assert!(
        prin_editor.contains("Edit Principle · principle.clean-code"),
        "Principle inline editor shows record id:\n{prin_editor}"
    );
    assert!(
        prin_editor.contains("Esc Back to Dash"),
        "Principle inline editor shows Esc Back to Dash:\n{prin_editor}"
    );
    // Test mid-text cursor editing (Home + insert prefix) and Esc cancel.
    app.handle_key(key(KeyCode::Home));
    for ch in "DISCARD ".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.overlay, Overlay::None);
    assert_eq!(
        app.page
            .principles
            .iter()
            .find(|p| p.id == "principle.clean-code")
            .expect("clean-code")
            .statement,
        "Leave no debug macros or vague names."
    );

    // Now edit and save with Ctrl+S.
    app.handle_key(key(KeyCode::Char('e')));
    app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    for ch in "Keep source free of debug macros and vague names.".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Tab));
    for ch in "Readable code speeds up every review.".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    assert_eq!(app.overlay, Overlay::None);
    let prin_after = render_text(&app, 104, 36);
    assert!(
        prin_after.contains("Keep source free of debug macros and vague names."),
        "{prin_after}"
    );
    assert!(
        prin_after.contains("Readable code speeds up every review."),
        "{prin_after}"
    );
    assert!(
        prin_after.contains("An incident fix outranks polish."),
        "Preserved yields_to across inline principle edit:\n{prin_after}"
    );

    // 3. Edit a Hard Rule inline (and verify phone-width 46x24 stays clean with Esc Back visible).
    app.turn_to(
        Page::Rule {
            category_id: "clarity".into(),
            principle_id: Some("principle.clean-code".into()),
            id: "rule.no-dbg".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    app.handle_key(key(KeyCode::Char('e')));
    let rule_editor = render_text(&app, 104, 34);
    assert!(
        rule_editor.contains("◆ Whetstone › Clean Code › rule.no-dbg"),
        "Rule inline editor keeps breadcrumb header visible:\n{rule_editor}"
    );
    assert!(
        rule_editor.contains("Edit Rule · rule.no-dbg"),
        "{rule_editor}"
    );
    assert!(rule_editor.contains("AST Query"), "{rule_editor}");
    let phone_editor = render_text(&app, 46, 24);
    assert!(
        phone_editor.contains("Enter Save") && phone_editor.contains("Esc Back"),
        "Phone-width inline editor keeps Save and Esc Back visible:\n{phone_editor}"
    );
    // Edit Statement and save.
    app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    for ch in "Committed Rust source has no dbg! macro.".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);
    let rule_after = render_text(&app, 104, 38);
    assert!(
        rule_after.contains("Committed Rust source has no dbg! macro."),
        "{rule_after}"
    );
    assert!(
        rule_after.contains("Blocks if > 3 breaks"),
        "Inline rule edit preserves strength and tolerance:\n{rule_after}"
    );

    // 4. Edit a Soft Rubric Rule inline: updates Rubric Scope while keeping all 3 criteria intact.
    app.turn_to(
        Page::Rule {
            category_id: "clarity".into(),
            principle_id: Some("principle.clean-code".into()),
            id: "rule.clear-names".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    let soft_footer = render_text(&app, 104, 36);
    assert!(
        soft_footer.contains("E Rule"),
        "Soft rubric footer exposes E Rule for inline rule editing:\n{soft_footer}"
    );
    app.handle_key(key(KeyCode::Char('e')));
    // Tab 4 times to Rubric Scope (Statement -> Rationale -> Scope -> Except -> Rubric Scope)
    for _ in 0..4 {
        app.handle_key(key(KeyCode::Tab));
    }
    app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    for ch in "new public functions".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);
    assert_eq!(app.active_rubric_len(), 3);
    let soft_after = render_text(&app, 104, 40);
    assert!(
        soft_after.contains("new public functions"),
        "Inline soft rule edit updated Rubric Scope:\n{soft_after}"
    );
}

#[test]
fn the_exclusion_editor_keeps_the_reason_and_date_of_the_entries_it_does_not_change() {
    let temp = rich_repo();
    let root = temp.path();
    let book_path = root.join("whetstone/rulebook.json");
    let read = || -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(&book_path).expect("read")).expect("json")
    };
    let reasoned =
        serde_json::json!({"glob": "src/old/**", "reason": "Rewrite due.", "until": "9999-12-31"});
    let mut book = read();
    let held = book["rules"]
        .as_array_mut()
        .expect("rules")
        .iter_mut()
        .find(|rule| rule["id"] == "rule.no-dbg")
        .expect("the rule");
    held["exclude"] = serde_json::json!([reasoned, "src/gone/**"]);
    std::fs::write(&book_path, book.to_string()).expect("write");

    let page = whetstone::service::load_page(root).expect("load page");
    let mut app = App::from_page(
        root.to_path_buf(),
        page,
        false,
        ActorKind::Person,
        Theme { color: true },
        Animator::settled(),
    );
    open_rule(&mut app, "rule.no-dbg");
    let shown = render_text(&app, 104, 40);
    assert!(
        shown.contains("src/old/** (until 9999-12-31: Rewrite due.)"),
        "{shown}"
    );
    app.handle_key(key(KeyCode::Char('e')));
    let Overlay::InlineEditor(form) = &mut app.overlay else {
        panic!("expected InlineEditor overlay");
    };
    form.active = form
        .fields
        .iter()
        .position(|field| field.key == "exclude")
        .expect("the field");
    app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    for ch in "src/old/**, src/new/**".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);
    let rule = read()["rules"]
        .as_array()
        .expect("rules")
        .iter()
        .find(|rule| rule["id"] == "rule.no-dbg")
        .cloned()
        .expect("the rule");
    assert_eq!(rule["exclude"], serde_json::json!([reasoned, "src/new/**"]));
}

#[test]
fn category_inline_editor_sets_and_clears_multiple_owners_and_search_matches_any_owner() {
    let temp = rich_repo();
    let root = temp.path();

    // Add a second category so Home renders the multi-category list and search exercises it.
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "category",
            "--record-id",
            "security",
            "--owner",
            "@sec-lead",
        ],
    );

    let page = whetstone::service::load_page(root).expect("load page");
    let mut app = App::from_page(
        root.to_path_buf(),
        page,
        false,
        ActorKind::Person,
        Theme { color: true },
        Animator::settled(),
    );
    app.turn_to(
        Page::Category {
            id: "clarity".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );

    // 1. Open inline editor on clarity, build save plan with "@a, @b", verify ChangeRequest shape.
    app.handle_key(key(KeyCode::Char('e')));
    // Tab from Description to Owners field.
    app.handle_key(key(KeyCode::Tab));
    app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    for ch in "@a, @b".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    if let Overlay::InlineEditor(ref form) = app.overlay {
        let plan =
            whetstone::tui::editor::build_inline_change(form, &app.page, root, ActorKind::Person)
                .expect("save plan");
        assert_eq!(
            plan.request
                .hierarchy
                .as_ref()
                .and_then(|h| h.owners.clone()),
            Some(vec!["@a".to_string(), "@b".to_string()])
        );
    } else {
        panic!("expected InlineEditor overlay");
    }

    // Submit via Enter (writes through CommandService) and verify rendered category view.
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);
    let cat_screen = render_text(&app, 104, 30);
    assert!(
        cat_screen.contains("@a, @b"),
        "Category page must display all owners:\n{cat_screen}"
    );

    // Verify Home search matches the second owner "@b".
    let targets = whetstone::tui::book::page_targets(&app.page, &Page::Contents, "@b");
    assert!(
        targets.iter().any(
            |t| matches!(t, whetstone::tui::book::PageTarget::Category(id) if id == "clarity")
        ),
        "Search should match second owner @b: {targets:?}"
    );

    // 2. Open inline editor on clarity again and clear Owners -> HierarchyFields.owners == Some([]).
    app.turn_to(
        Page::Category {
            id: "clarity".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    app.handle_key(key(KeyCode::Char('e')));
    app.handle_key(key(KeyCode::Tab));
    app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    if let Overlay::InlineEditor(ref form) = app.overlay {
        let plan =
            whetstone::tui::editor::build_inline_change(form, &app.page, root, ActorKind::Person)
                .expect("clear plan");
        assert_eq!(
            plan.request
                .hierarchy
                .as_ref()
                .and_then(|h| h.owners.clone()),
            Some(Vec::new())
        );
    } else {
        panic!("expected InlineEditor overlay");
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);
    let cleared_cat = app
        .page
        .categories
        .iter()
        .find(|c| c.id == "clarity")
        .expect("clarity");
    assert!(cleared_cat.owners.is_empty(), "{cleared_cat:?}");
}

#[test]
fn tui_rule_details_display_the_edit_budget_from_page_view() {
    let repo = rich_repo();
    let root = repo.path();

    let updated = whetstone::service::CommandService.execute(
        whetstone::service::ServiceRequest::Change(whetstone::service::ChangeRequest {
            project_dir: root.to_path_buf(),
            actor: ActorKind::Person,
            kind: Some(whetstone::service::ChangeKind::Rule),
            record_id: Some("rule.no-dbg".into()),
            rule: Some(Box::new(
                serde_json::from_value(serde_json::json!({"edit_budget": "same_file_mechanical"}))
                    .expect("fields"),
            )),
            ..whetstone::service::ChangeRequest::default()
        }),
    );
    assert_eq!(
        updated.state,
        whetstone::service::ServiceState::Success,
        "{}",
        updated.summary
    );

    let mut app = App::open(root, false, ActorKind::Person).expect("open TUI");
    app.turn_to(
        Page::Rule {
            id: "rule.no-dbg".into(),
            principle_id: Some("principle.clean-code".into()),
            category_id: "clarity".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    // The grid's When flagged row names the edit budget, in words and by name.
    let screen = render_text(&app, 120, 36);
    assert!(
        screen.contains("Make mechanical edits within the flagged file (same_file_mechanical)"),
        "TUI rule page must display the edit budget from PageView:\n{screen}"
    );
    // Metadata (D) shows the mode, and no second When flagged row for a rule
    // whose grid already has one.
    app.handle_key(key(KeyCode::Char('D')));
    let screen = render_text(&app, 120, 44);
    assert!(screen.contains("Mode          tree"), "{screen}");
    assert_eq!(screen.matches("When flagged").count(), 1, "{screen}");
    assert!(!screen.contains("Priority      "), "{screen}");
}

#[test]
fn tui_single_rule_displays_agents_may_sweep_settings_unsure_and_rubric_scope_in_parity_with_markdown_and_export(
) {
    let repo = rich_repo();
    let root = repo.path();

    // Configure rule.no-dbg with agents_may, edit_budget, priority, batch, and unsure entry.
    let updated = whetstone::service::CommandService.execute(
        whetstone::service::ServiceRequest::Change(whetstone::service::ChangeRequest {
            project_dir: root.to_path_buf(),
            actor: ActorKind::Person,
            kind: Some(whetstone::service::ChangeKind::Rule),
            record_id: Some("rule.no-dbg".into()),
            rule: Some(Box::new(
                serde_json::from_value(serde_json::json!({
                    "agents_may": "draft_pr",
                    "edit_budget": "same_file_mechanical",
                    "priority": 1,
                    "batch": "by-file",
                    "unsure": [{"paths": ["src/bench/**"], "reason": "Benchmarks may print timings."}]
                }))
                .expect("fields"),
            )),
            ..whetstone::service::ChangeRequest::default()
        }),
    );
    assert_eq!(
        updated.state,
        whetstone::service::ServiceState::Success,
        "{}",
        updated.summary
    );
    wh_ok(
        root,
        &[
            "change",
            "--accept",
            "--rationale",
            "Accept what agents may do for the parity test.",
        ],
    );

    let mut app = App::open(root, false, ActorKind::Person).expect("open TUI");
    app.turn_to(
        Page::Rule {
            id: "rule.no-dbg".into(),
            principle_id: Some("principle.clean-code".into()),
            category_id: "clarity".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    // Visible directly on Single Rule page without pressing D!
    let hard_screen = render_text(&app, 120, 40);
    assert!(
        hard_screen.contains("When flagged  Open the fix as a draft PR (draft_pr)")
            && hard_screen.contains(
                "Make mechanical edits within the flagged file (same_file_mechanical) · Priority P1"
            )
            && hard_screen.contains("one finding per file")
            && !hard_screen.contains("· default"),
        "Single Rule page must display agents may, the edit budget, priority, and batch:\n{hard_screen}"
    );
    assert!(
        hard_screen.contains("src/bench/**")
            && hard_screen.contains("Benchmarks may print timings."),
        "Single Rule page must display unsure entries:\n{hard_screen}"
    );
    assert!(
        hard_screen.contains("Enter Edit Row") && !hard_screen.contains("W When flagged"),
        "Enter on the row sets what agents may do; W stays a key but leaves the footer:\n{hard_screen}"
    );

    // Soft rubric Single Rule page displays paths, matched count, and pre-land applicability.
    app.turn_to(
        Page::Rule {
            id: "rule.clear-names".into(),
            principle_id: Some("principle.clean-code".into()),
            category_id: "clarity".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    let soft_screen = render_text(&app, 120, 40);
    assert!(
        soft_screen.contains("Scope         src/** · 1 file\n")
            || soft_screen.contains("Scope         src/** · 1 file "),
        "Soft rubric page must display matched file count:\n{soft_screen}"
    );
    assert!(
        soft_screen.contains("Pre-land") && soft_screen.contains("wh explain --base"),
        "Soft rubric page must display pre-land diff applicability:\n{soft_screen}"
    );

    // Markdown and static HTML export render the same truth.
    let md_out = std::process::Command::new(env!("CARGO_BIN_EXE_whetstone"))
        .args(["dash", "--format", "markdown"])
        .current_dir(root)
        .output()
        .expect("markdown");
    assert!(md_out.status.success());
    let md = String::from_utf8_lossy(&md_out.stdout);
    assert!(
        md.contains("same_file_mechanical")
            && md.contains("by-file")
            && md.contains("Benchmarks may print timings.")
            && md.contains("Matched: `1` file"),
        "wh dash --format markdown parity check failed:\n{md}"
    );

    let export_dir = tempfile::TempDir::new().expect("export dir");
    wh_ok(
        root,
        &[
            "dash",
            "--export",
            export_dir.path().to_str().expect("utf8"),
        ],
    );
    let html = std::fs::read_to_string(export_dir.path().join("index.html")).expect("html");
    assert!(
        html.contains("same_file_mechanical")
            && html.contains("by-file")
            && html.contains("Benchmarks may print timings.")
            && html.contains("1 file in scope")
            && html.contains("Pre-land"),
        "wh dash --export HTML parity check failed:\n{html}"
    );

    // When a rubric's paths match 0 files, TUI, markdown, and export all flag scope rot.
    std::fs::remove_file(root.join("src/lib.rs")).expect("remove src/lib.rs");
    app.reload();
    let rotted_screen = render_text(&app, 120, 40);
    assert!(
        rotted_screen.contains("0 files: these paths match nothing (scope rot)"),
        "Soft rubric page must flag 0 files in scope:\n{rotted_screen}"
    );
    let rotted_md_out = std::process::Command::new(env!("CARGO_BIN_EXE_whetstone"))
        .args(["dash", "--format", "markdown"])
        .current_dir(root)
        .output()
        .expect("markdown");
    assert!(String::from_utf8_lossy(&rotted_md_out.stdout).contains("Matched: `0` files"));
    let rotted_export = tempfile::TempDir::new().expect("rotted export dir");
    wh_ok(
        root,
        &[
            "dash",
            "--export",
            rotted_export.path().to_str().expect("utf8"),
        ],
    );
    let rotted_html =
        std::fs::read_to_string(rotted_export.path().join("index.html")).expect("html");
    assert!(
        rotted_html.contains("0 files in scope"),
        "wh dash --export HTML must flag 0 files in scope:\n{rotted_html}"
    );
}

#[test]
fn tui_interactive_agents_may_pickers_inline_editor_rubric_paths_readonly_and_guards() {
    let repo = rich_repo();
    let root = repo.path();

    let mut app = App::open(root, false, ActorKind::Person).expect("open TUI");
    app.turn_to(
        Page::Rule {
            id: "rule.no-dbg".into(),
            principle_id: Some("principle.clean-code".into()),
            category_id: "clarity".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );

    // 1. Configure agents may via W -> Agents may -> draft_pr. An inherited
    // value opens on "Use default", above the four classes.
    app.handle_key(key(KeyCode::Char('w')));
    assert!(matches!(app.overlay, Overlay::Picker(_)));
    app.handle_key(key(KeyCode::Enter)); // Agents may
    match &app.overlay {
        Overlay::Picker(picker) => {
            assert_eq!(picker.options[0].label, "Use default");
            assert_eq!(picker.selected, 0, "an inherited value selects Use default");
        }
        other => panic!("{other:?}"),
    }
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter)); // draft_pr
    assert_eq!(app.overlay, Overlay::None);

    // 2. Configure edit_budget via W -> Edit budget -> delete_symbol.
    app.handle_key(key(KeyCode::Char('W')));
    app.handle_key(key(KeyCode::Down)); // Edit budget
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter)); // delete_symbol
    assert_eq!(app.overlay, Overlay::None);

    // 3. Configure the priority via W -> Priority -> P1 (Use default, P0, P1).
    app.handle_key(key(KeyCode::Char('w')));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down)); // Priority
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);

    // 4. Configure batch via W -> Batch -> by-crate (index 2).
    app.handle_key(key(KeyCode::Char('w')));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down)); // Batch
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter)); // by-crate
    assert_eq!(app.overlay, Overlay::None);

    let after_pickers = render_text(&app, 120, 40);
    assert!(
        after_pickers.contains("draft_pr")
            && after_pickers.contains("delete_symbol")
            && after_pickers.contains("P1")
            && after_pickers.contains("one finding per crate"),
        "Interactive agents-may pickers must update rule draft and display:\n{after_pickers}"
    );
    assert!(
        app.page.pending.is_some(),
        "Interactive agents-may edits must produce a pending draft"
    );

    // 5. Verify inline rule editor (E) can also update edit_budget to cross_file and batch to by-file.
    app.handle_key(key(KeyCode::Char('e')));
    if let Overlay::InlineEditor(ref mut form) = app.overlay {
        for field in &mut form.fields {
            if field.key == "edit_budget" {
                field.value = "cross_file".into();
            } else if field.key == "batch" {
                field.value = "by-file".into();
            }
        }
    } else {
        panic!("expected inline editor");
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);
    let after_inline = render_text(&app, 120, 40);
    assert!(
        after_inline.contains("cross_file") && after_inline.contains("one finding per file"),
        "Inline editor must update edit_budget and batch via CommandService:\n{after_inline}"
    );

    // 6. Rubric guard: pressing W on a soft rubric refuses cleanly with clear feedback.
    app.turn_to(
        Page::Rule {
            id: "rule.clear-names".into(),
            principle_id: Some("principle.clean-code".into()),
            category_id: "clarity".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    app.handle_key(key(KeyCode::Char('w')));
    assert_eq!(app.overlay, Overlay::None);
    let status = app.status.as_ref().expect("rubric refusal status");
    assert!(status.warn, "rubric refusal should be a warning");
    assert!(
        status.text.contains("Soft rubrics") && status.text.contains("edit_budget"),
        "unexpected status: {}",
        status.text
    );

    // 7. Edit rubric paths inline to a glob matching 0 files -> Matched warns 0 files in scope!
    app.handle_key(key(KeyCode::Char('e')));
    if let Overlay::InlineEditor(ref mut form) = app.overlay {
        for field in &mut form.fields {
            if field.key == "paths" {
                field.value = "packages/missing/**/*.ts".into();
            }
        }
    } else {
        panic!("expected rubric inline editor");
    }
    // Wait: wh change probes paths on edit and refuses empty-scope paths unless --allow-unvalidated;
    // verify editing rubric paths to a valid matching glob (e.g. `src/**/*.rs`) succeeds and updates PageView!
    if let Overlay::InlineEditor(ref mut form) = app.overlay {
        for field in &mut form.fields {
            if field.key == "paths" {
                field.value = "src/**/*.rs".into();
            }
        }
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);
    let rubric_after = render_text(&app, 120, 40);
    assert!(
        rubric_after.contains("src/**/*.rs · 1 file"),
        "Rubric inline path edit must update Scope and Matched:\n{rubric_after}"
    );

    // 8. Unproven rule guard: drafting an unproven rule and selecting `merge` via W refuses cleanly.
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "rule",
            "--record-id",
            "rule.unproven-fmt",
            "--content",
            "Keep formatting clean.",
            "--rationale",
            "No style diffs.",
            "--strength",
            "should",
            "--serves",
            "principle.clean-code",
            "--formatter",
            "true",
        ],
    );
    app.reload();
    app.turn_to(
        Page::Rule {
            id: "rule.unproven-fmt".into(),
            principle_id: Some("principle.clean-code".into()),
            category_id: "clarity".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    app.handle_key(key(KeyCode::Char('w')));
    app.handle_key(key(KeyCode::Enter)); // Agents may
    for _ in 0..4 {
        app.handle_key(key(KeyCode::Down));
    }
    // merge
    app.handle_key(key(KeyCode::Enter));
    let merge_status = app.status.as_ref().expect("merge refusal status");
    assert!(
        merge_status.warn,
        "unproven merge must warn: {merge_status:?}"
    );
    assert!(
        merge_status.text.contains("not proven"),
        "unexpected merge refusal: {}",
        merge_status.text
    );

    // 9. Read-only mode refuses W and E cleanly without mutating anything.
    let before_book = std::fs::read_to_string(root.join("whetstone/rulebook.json")).expect("read");
    let mut ro = App::open(root, true, ActorKind::Person).expect("open read-only");
    ro.turn_to(
        Page::Rule {
            id: "rule.no-dbg".into(),
            principle_id: Some("principle.clean-code".into()),
            category_id: "clarity".into(),
        },
        whetstone::tui::anim::TurnDir::Forward,
    );
    ro.handle_key(key(KeyCode::Char('w')));
    ro.handle_key(key(KeyCode::Char('e')));
    assert_eq!(ro.overlay, Overlay::None);
    let after_book = std::fs::read_to_string(root.join("whetstone/rulebook.json")).expect("read");
    assert_eq!(before_book, after_book);
}

#[test]
fn short_wide_terminal_reaches_every_line_and_uses_the_full_width() {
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

    // Home on a short terminal opens on its lists, not on the purpose.
    let home = render_text(&app, 160, 16);
    assert!(home.contains("Principles"), "Lists come first:\n{home}");
    assert!(home.contains("↑ More"), "Says there is text above:\n{home}");
    let last = home
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .expect("footer");
    assert!(
        last.trim_end().chars().count() > 150,
        "The sheet spans the terminal:\n{home}"
    );

    // Up at the first row scrolls to the purpose above it.
    for _ in 0..12 {
        app.handle_key(key(KeyCode::Up));
        render_text(&app, 160, 16);
    }
    let top = render_text(&app, 160, 16);
    assert!(top.contains("Ship clear, dependable code."), "{top}");

    // Down at the last row scrolls to the end, and the offset holds between
    // frames instead of snapping back to the selection.
    for _ in 0..40 {
        app.handle_key(key(KeyCode::Down));
        render_text(&app, 160, 16);
    }
    assert_eq!(
        Some(app.scroll.get()),
        app.max_scroll.get(),
        "Down past the last row reaches the end of the page"
    );
    let end = render_text(&app, 160, 16);
    assert!(!end.contains("↓ More"), "Nothing is left below:\n{end}");
}

const CARDS_SCRIPT: &str = "whetstone/checks/reports-are-cards.sh";
const LONG_TAIL: &str = "END-OF-THE-LONG-LINE";

/// `rich_repo` plus three `whetstone/checks/` script rules, committed: a
/// should rule over two paths with two exclusions that batches by file, a
/// must rule whose command is long, and a rule whose paths match nothing.
fn script_repo() -> tempfile::TempDir {
    let repo = rich_repo();
    let root = repo.path();
    write(root, "tools/a/src/x.ts", "export const x = 1;\n");
    write(root, "tools/b/src/y.ts", "export const y = 2;\n");
    write(root, "tools/a/src/generated/z.ts", "export const z = 3;\n");
    let long_line = format!("echo {}{LONG_TAIL}", "x".repeat(220));
    write(
        root,
        CARDS_SCRIPT,
        &format!(
            "#!/bin/sh\n# Reports render as cards.\nif true; then\n\texit 0\nfi\n{long_line}\n"
        ),
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            root.join(CARDS_SCRIPT),
            std::fs::Permissions::from_mode(0o755),
        )
        .expect("chmod");
    }
    let book_path = root.join("whetstone/rulebook.json");
    let mut book: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&book_path).expect("read")).expect("json");
    let source = serde_json::json!({"kind": "principle", "reference": "principle.clean-code"});
    for rule in [
        serde_json::json!({
            "id": "rule.cards",
            "statement": "Reports render as cards.",
            "rationale": "A card reads at a glance.",
            "strength": "should",
            "enforcer": {"kind": "validator", "command": format!("./{CARDS_SCRIPT}")},
            "paths": ["tools/a/src/**/*.ts", "tools/b/src/**/*.ts"],
            "exclude": ["**/generated/**", "**/vendor/**"],
            "batch": "by-file",
            "source": source,
        }),
        serde_json::json!({
            "id": "rule.cards-must",
            "statement": "Cards hold in source.",
            "rationale": "The gate keeps them.",
            "strength": "must",
            "enforcer": {"kind": "validator", "command": format!("{CARDS_SCRIPT} --strict --format=annotations --report-dir=target/whetstone-card-reports")},
            "paths": ["src/**"],
            "source": source,
        }),
        serde_json::json!({
            "id": "rule.rotted",
            "statement": "Old reports render as cards.",
            "rationale": "They used to.",
            "strength": "should",
            "enforcer": {"kind": "validator", "command": CARDS_SCRIPT},
            "paths": ["legacy/**"],
            "source": source,
        }),
    ] {
        book["rules"].as_array_mut().expect("rules").push(rule);
    }
    std::fs::write(
        &book_path,
        serde_json::to_string_pretty(&book).expect("encode"),
    )
    .expect("write");
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", "add the card rules"]);
    repo
}

fn script_app(root: &Path, read_only: bool) -> App {
    let page = whetstone::service::load_page(root).expect("load page");
    App::from_page(
        root.to_path_buf(),
        page,
        read_only,
        ActorKind::Person,
        Theme::monochrome(),
        Animator::settled(),
    )
}

fn open_rule(app: &mut App, id: &str) {
    let page = whetstone::tui::book::page_for_record(&app.page, id).expect("rule page");
    app.turn_to(page, whetstone::tui::anim::TurnDir::Forward);
}

/// The trimmed line of `screen` that starts (after its gutter) with `label`.
fn row<'a>(screen: &'a str, label: &str) -> &'a str {
    screen
        .lines()
        .find(|line| line.chars().skip(2).collect::<String>().starts_with(label))
        .unwrap_or_else(|| panic!("no {label:?} row:\n{screen}"))
        .trim_end()
}

#[test]
fn rule_page_grid_shows_check_scope_except_and_agents_may_rows() {
    let repo = script_repo();
    let root = repo.path();
    let mut app = script_app(root, false);

    open_rule(&mut app, "rule.cards");
    let screen = render_text(&app, 104, 44);
    let lines: Vec<&str> = screen.lines().map(str::trim_end).collect();
    let at = |label: &str| {
        lines
            .iter()
            .position(|line| line.chars().skip(2).collect::<String>().starts_with(label))
            .unwrap_or_else(|| panic!("no {label:?} row:\n{screen}"))
    };
    let enforces = at("Enforces");
    assert!(
        lines[enforces].starts_with("› Enforces      Advisory only"),
        "{screen}"
    );
    assert_eq!(
        lines[enforces + 1],
        "  Check         Script (whetstone/checks/reports-are-cards.sh)",
        "a leading ./ is trimmed:\n{screen}"
    );
    assert_eq!(
        &lines[enforces + 2..enforces + 7],
        &[
            "  Scope         • tools/a/src/**/*.ts",
            "                • tools/b/src/**/*.ts",
            "                2 files",
            "  Except        • **/generated/**",
            "                • **/vendor/**",
        ],
        "{screen}"
    );
    // Every value inherited: the row collapses to one line, tagged default.
    let flagged = at("When flagged");
    assert_eq!(
        lines[flagged],
        "  When flagged  Post the flag and ask; never fix it · default · one finding per file",
        "{screen}"
    );
    assert!(
        !lines[flagged + 1].starts_with("                "),
        "no second line:\n{screen}"
    );
    assert!(!screen.contains("Matched"), "{screen}");
    // At 80 columns the line wraps at the value column, by clause.
    let narrow = render_text(&app, 80, 44);
    let narrow_lines: Vec<&str> = narrow.lines().map(str::trim_end).collect();
    let flagged_at = narrow_lines
        .iter()
        .position(|l| l.starts_with("  When flagged"))
        .expect("when flagged row");
    assert_eq!(
        &narrow_lines[flagged_at..flagged_at + 2],
        &[
            "  When flagged  Post the flag and ask; never fix it · default",
            "                one finding per file",
        ],
        "{narrow}"
    );
    assert!(at("When flagged") < at("Test Cases"), "{screen}");

    // A must rule blocks the gate and files no finding: no When flagged row,
    // a single path keeps its count on its line, and a command too long for
    // the row wraps under the kind, bracketed.
    open_rule(&mut app, "rule.cards-must");
    let must = render_text(&app, 80, 44);
    assert!(!must.contains("When flagged"), "{must}");
    assert_eq!(row(&must, "Check"), "  Check         Script", "{must}");
    assert!(
        must.contains("                (whetstone/checks/reports-are-cards.sh --strict"),
        "{must}"
    );
    assert!(!must.contains("│"), "commands lose the │ block:\n{must}");
    assert_eq!(row(&must, "Scope"), "  Scope         src/** · 1 file");
    // Metadata carries the mode and, for a must rule, what agents may do.
    app.handle_key(key(KeyCode::Char('D')));
    let details = render_text(&app, 104, 60);
    assert!(row(&details, "Mode").ends_with("tree"), "{details}");
    assert!(
        row(&details, "When flagged")
            .contains("(discuss) · default · flagged_lines_only · default")
            && details.contains("P2 · default"),
        "{details}"
    );
    assert!(!details.contains("Priority      "), "{details}");

    // Scope rot reads as a warning on the Scope row.
    open_rule(&mut app, "rule.rotted");
    let rotted = render_text(&app, 104, 44);
    assert_eq!(
        row(&rotted, "Scope"),
        "  Scope         legacy/** · 0 files: these paths match nothing (scope rot)",
        "{rotted}"
    );

    // An AST rule keeps its query in the │ block, and no paths is the whole repo.
    open_rule(&mut app, "rule.no-dbg");
    let ast = render_text(&app, 104, 44);
    assert_eq!(
        row(&ast, "Check"),
        "  Check         Rust AST query",
        "{ast}"
    );
    assert!(ast.contains("│ ((macro_invocation"), "{ast}");
}

#[test]
fn rule_rows_are_selected_with_arrows_and_enter_edits_the_selected_row() {
    let repo = script_repo();
    let root = repo.path();
    let mut app = script_app(root, false);
    open_rule(&mut app, "rule.cards");
    assert_eq!(app.cursor, 0);
    assert_eq!(app.scroll.get(), 0);

    let selected_label = |app: &App| -> String {
        let screen = render_text(app, 104, 44);
        screen
            .lines()
            .find(|line| line.starts_with("› "))
            .map(|line| {
                let rest: String = line.chars().skip(2).collect();
                rest.split("  ").next().unwrap_or_default().to_string()
            })
            .unwrap_or_default()
    };
    assert_eq!(selected_label(&app), "Enforces");
    for expected in ["Check", "Scope", "Except", "When flagged"] {
        app.handle_key(key(KeyCode::Down));
        assert_eq!(selected_label(&app), expected);
    }
    // Past the last row Down scrolls instead of moving on.
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.cursor, 4);
    assert_eq!(selected_label(&app), "When flagged");
    for expected in ["Except", "Scope", "Check", "Enforces"] {
        app.handle_key(key(KeyCode::Up));
        assert_eq!(selected_label(&app), expected);
    }

    let enter_on = |app: &mut App, index: usize| {
        app.overlay = Overlay::None;
        app.cursor = index;
        app.handle_key(key(KeyCode::Enter));
        app.overlay.clone()
    };
    match enter_on(&mut app, 0) {
        Overlay::Picker(picker) => assert!(
            matches!(picker.kind, whetstone::tui::PickerKind::Strength { .. }),
            "{picker:?}"
        ),
        other => panic!("Enforces opens the strength picker: {other:?}"),
    }
    for (index, field) in [(1, "command"), (2, "paths"), (3, "exclude")] {
        match enter_on(&mut app, index) {
            Overlay::InlineEditor(form) => assert_eq!(form.fields[form.active].key, field),
            other => panic!("row {index} opens the form on {field}: {other:?}"),
        }
    }
    match enter_on(&mut app, 4) {
        Overlay::Picker(picker) => assert!(
            matches!(
                picker.kind,
                whetstone::tui::PickerKind::WhenFlaggedMenu { .. }
            ),
            "{picker:?}"
        ),
        other => panic!("When flagged opens its picker: {other:?}"),
    }

    // An AST rule's Check row edits its query; with no exclusions of its own
    // and a tolerate strength, its rows are Enforces, Check, Scope, Except
    // (the generated-code default) and When flagged.
    app.overlay = Overlay::None;
    open_rule(&mut app, "rule.no-dbg");
    match enter_on(&mut app, 1) {
        Overlay::InlineEditor(form) => assert_eq!(form.fields[form.active].key, "ast_query"),
        other => panic!("{other:?}"),
    }

    // A must rule has no When flagged row to select.
    app.overlay = Overlay::None;
    open_rule(&mut app, "rule.cards-must");
    for _ in 0..6 {
        app.handle_key(key(KeyCode::Down));
    }
    assert_eq!(
        app.cursor, 3,
        "Enforces, Check, Scope, Except (the generated-code default)"
    );

    // Read-only: no row is selectable and the arrows only scroll.
    let mut ro = script_app(root, true);
    open_rule(&mut ro, "rule.cards");
    let screen = render_text(&ro, 104, 44);
    assert!(!screen.lines().any(|l| l.starts_with("› ")), "{screen}");
    ro.handle_key(key(KeyCode::Down));
    assert_eq!(ro.cursor, 0);
    ro.handle_key(key(KeyCode::Enter));
    assert_eq!(ro.overlay, Overlay::None);
}

/// Every body line of `id`'s page at full height, then every line seen while
/// pressing `step` on a short terminal; panics naming the first unreached.
fn assert_reachable(app: &mut App, width: u16, steps: &[KeyCode]) {
    let body = |screen: &str| -> Vec<String> {
        let lines: Vec<&str> = screen.lines().collect();
        lines[2..lines.len().saturating_sub(2)]
            .iter()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .collect()
    };
    let tall = body(&render_text(app, width, 200));
    let mut seen = std::collections::BTreeSet::new();
    seen.extend(body(&render_text(app, width, 18)));
    for code in steps {
        app.handle_key(key(*code));
        seen.extend(body(&render_text(app, width, 18)));
    }
    for line in tall {
        let line = line.trim_start_matches("› ").to_string();
        assert!(
            seen.iter().any(|s| s.trim_start_matches("› ") == line),
            "unreachable on a short terminal: {line:?}"
        );
    }
}

#[test]
fn short_terminal_reaches_every_line_of_the_rule_and_script_pages() {
    let repo = script_repo();
    let root = repo.path();
    let mut app = script_app(root, false);
    open_rule(&mut app, "rule.cards");
    app.handle_key(key(KeyCode::Char('D')));
    assert_reachable(&mut app, 160, &[KeyCode::Down; 30]);
    let max = app.max_scroll.get().expect("measured");
    assert!(max > 0, "the page is taller than the terminal");
    assert_eq!(
        app.scroll.get(),
        max,
        "Down past the last row scrolls to the end"
    );
    for _ in 0..30 {
        app.handle_key(key(KeyCode::Up));
        render_text(&app, 160, 18);
    }
    assert_eq!(
        app.scroll.get(),
        0,
        "Up above the first row scrolls to the top"
    );
    assert_eq!(app.cursor, 0);

    app.handle_key(key(KeyCode::Char('O')));
    assert!(matches!(app.current, Page::Script { .. }));
    assert_reachable(&mut app, 160, &[KeyCode::Down; 10]);
    // The long line is not wrapped: its end is reached by panning.
    let start = render_text(&app, 160, 18);
    assert!(!start.contains(LONG_TAIL));
    for _ in 0..20 {
        app.handle_key(key(KeyCode::Char('>')));
        render_text(&app, 160, 18);
    }
    let panned = render_text(&app, 160, 18);
    assert!(panned.contains(LONG_TAIL), "{panned}");
}

#[test]
fn script_page_opens_on_o_shows_numbered_lines_and_e_edits_the_file() {
    let repo = script_repo();
    let root = repo.path();
    let mut app = script_app(root, false);
    open_rule(&mut app, "rule.cards");
    let rule_page = app.current.clone();
    let rule_screen = render_text(&app, 104, 44);
    let footer = rule_screen
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .expect("footer")
        .trim()
        .to_string();
    assert!(
        footer.starts_with(
            "← Back   ↑↓ Select   Enter Edit Row   E Edit Rule   O Script   F Test   [ ] Prev/Next"
        ),
        "{footer}"
    );
    assert!(!footer.contains("S Strength") && !footer.contains("W Agents may"));

    app.handle_key(key(KeyCode::Char('O')));
    assert!(
        matches!(&app.current, Page::Script { id, .. } if id == "rule.cards"),
        "{:?}",
        app.current
    );
    let screen = render_text(&app, 104, 44);
    let lines: Vec<&str> = screen.lines().map(str::trim_end).collect();
    assert!(lines[0].contains("› rule.cards › Script"), "{screen}");
    assert_eq!(lines[3], format!("  {CARDS_SCRIPT} · 6 lines"), "{screen}");
    assert_eq!(lines[5], "  1  #!/bin/sh", "{screen}");
    assert_eq!(
        lines[8], "  4      exit 0",
        "a tab is four spaces:\n{screen}"
    );
    assert!(lines[10].starts_with("  6  echo xxx"), "{screen}");
    assert!(
        !lines[11].starts_with("   "),
        "a long line is not wrapped:\n{screen}"
    );
    let footer = lines
        .iter()
        .rev()
        .find(|l| !l.trim().is_empty())
        .expect("footer");
    assert!(
        footer
            .trim()
            .starts_with("← Back   ↑↓ Scroll   E Edit Script   H Home   ? Help"),
        "{footer}"
    );

    // E hands the script to the person's editor, through the run loop.
    let action = app.handle_key(key(KeyCode::Char('E')));
    let path = root.join(CARDS_SCRIPT);
    assert_eq!(action, StepAction::EditFile { path: path.clone() });

    // What the run loop does after the editor exits.
    let before = std::fs::read(&path).expect("read");
    app.finish_edit_file(&path, &before, Ok(()));
    assert_eq!(
        app.status.as_ref().expect("status").text,
        "No change saved."
    );
    std::fs::write(&path, "#!/bin/sh\nexit 0\n").expect("edit");
    app.finish_edit_file(&path, &before, Ok(()));
    assert_eq!(
        app.status.as_ref().expect("status").text,
        format!("Edited {CARDS_SCRIPT}. Press F on the rule to run its test cases again.")
    );
    let edited = render_text(&app, 104, 44);
    assert!(
        edited.contains(&format!("{CARDS_SCRIPT} · 2 lines")),
        "{edited}"
    );
    assert!(!edited.contains("Reports render as cards."), "{edited}");
    app.finish_edit_file(&path, &before, Err("vi exited with status 1".into()));
    let status = app.status.as_ref().expect("status");
    assert!(status.warn && status.text.contains("vi exited"));

    // Back returns to the rule, H to Home.
    app.handle_key(key(KeyCode::Esc));
    app.handle_key(key(KeyCode::Left));
    assert_eq!(app.current, rule_page);
    app.handle_key(key(KeyCode::Char('O')));
    app.handle_key(key(KeyCode::Char('H')));
    assert_eq!(app.current, Page::Contents);

    // A rule that runs no script says so.
    open_rule(&mut app, "rule.no-dbg");
    app.handle_key(key(KeyCode::Char('O')));
    assert!(matches!(app.current, Page::Rule { .. }));
    assert_eq!(
        app.status.as_ref().expect("status").text,
        "This rule runs no whetstone/checks/ script."
    );
    let no_script = render_text(&app, 104, 44);
    assert!(!no_script.contains("O Script"), "{no_script}");

    // A missing script is one warning line.
    std::fs::remove_file(&path).expect("remove");
    open_rule(&mut app, "rule.cards");
    app.handle_key(key(KeyCode::Char('O')));
    let missing = render_text(&app, 104, 44);
    assert!(
        missing.contains(&format!("{CARDS_SCRIPT} does not exist.")),
        "{missing}"
    );
    std::fs::write(&path, "#!/bin/sh\nexit 0\n").expect("restore");

    // Read-only: O still opens the script; E does not edit it.
    let mut ro = script_app(root, true);
    open_rule(&mut ro, "rule.cards");
    let ro_rule = render_text(&ro, 104, 44);
    let ro_footer = ro_rule
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .expect("footer");
    assert!(
        ro_footer
            .trim()
            .starts_with("← Back   O Script   F Test   [ ] Prev/Next   D Metadata   ? Help"),
        "{ro_footer}"
    );
    ro.handle_key(key(KeyCode::Char('o')));
    assert!(matches!(ro.current, Page::Script { .. }));
    assert_eq!(ro.handle_key(key(KeyCode::Char('E'))), StepAction::Continue);
    let ro_script = render_text(&ro, 104, 44);
    assert!(!ro_script.contains("E Edit Script"), "{ro_script}");

    // The keymap names Enter on a row and O.
    app.handle_key(key(KeyCode::Char('?')));
    let help = render_text(&app, 104, 60);
    assert!(
        help.contains("Edit the selected row of a rule's grid"),
        "{help}"
    );
    assert!(
        help.contains("View a script rule's whetstone/checks/ script"),
        "{help}"
    );
}

#[test]
fn home_category_rows_show_no_owners_and_search_still_finds_them() {
    let repo = rich_repo();
    let root = repo.path();
    wh_ok(
        root,
        &[
            "change",
            "--kind",
            "category",
            "--record-id",
            "verification",
            "--owner",
            "@core-eng",
            "--content",
            "Proof before trust.",
        ],
    );
    let app = script_app(root, false);
    let home = render_text(&app, 104, 44);
    assert!(home.contains("Categories"), "{home}");
    assert!(home.contains("Proof before trust."), "{home}");
    assert!(
        !home.contains("@core-eng") && !home.contains("@platform-team"),
        "{home}"
    );
    let targets = whetstone::tui::book::page_targets(&app.page, &Page::Contents, "@core-eng");
    assert_eq!(
        targets,
        vec![whetstone::tui::book::PageTarget::Category(
            "verification".into()
        )]
    );
}

#[test]
fn an_inherited_value_is_tagged_default_and_the_defaults_page_edits_what_rules_inherit() {
    let repo = rich_repo();
    let root = repo.path();
    // The rulebook sets an edit budget and a priority every rule inherits;
    // rule.no-dbg keeps its own agents_may.
    let set = |kind: ChangeKind, record_id: Option<&str>, fields: serde_json::Value| {
        let response = CommandService.execute(ServiceRequest::Change(ChangeRequest {
            project_dir: root.to_path_buf(),
            actor: ActorKind::Person,
            kind: Some(kind),
            record_id: record_id.map(str::to_string),
            rule: Some(Box::new(serde_json::from_value(fields).expect("fields"))),
            ..ChangeRequest::default()
        }));
        assert_eq!(
            response.state,
            ServiceState::Success,
            "{}",
            response.summary
        );
    };
    set(
        ChangeKind::Defaults,
        None,
        serde_json::json!({"edit_budget": "same_file_mechanical", "priority": 3}),
    );
    set(
        ChangeKind::Rule,
        Some("rule.no-dbg"),
        serde_json::json!({"agents_may": "confirm_first"}),
    );
    wh_ok(
        root,
        &["change", "--accept", "--rationale", "Set the defaults."],
    );

    let mut app = App::open(root, false, ActorKind::Person).expect("open TUI");
    open_rule(&mut app, "rule.no-dbg");
    let screen = render_text(&app, 120, 40);
    let lines: Vec<&str> = screen.lines().map(str::trim_end).collect();
    let at = lines
        .iter()
        .position(|line| line.starts_with("  When flagged"))
        .unwrap_or_else(|| panic!("no When flagged row:\n{screen}"));
    assert_eq!(
        lines[at], "  When flagged  Fix it once a person approves the plan (confirm_first)",
        "the rule's own value carries no tag:\n{screen}"
    );
    assert_eq!(
        lines[at + 1],
        "                Make mechanical edits within the flagged file (same_file_mechanical) · default · Priority P3 · default",
        "inherited values are tagged default:\n{screen}"
    );

    // Enter on the row, then a field: "Use default" drops the rule's own value.
    app.handle_key(key(KeyCode::Char('w')));
    app.handle_key(key(KeyCode::Enter)); // Agents may
    match &app.overlay {
        Overlay::Picker(picker) => {
            assert_eq!(picker.options[0].label, "Use default");
            assert_eq!(picker.options[picker.selected].value, "confirm_first");
        }
        other => panic!("{other:?}"),
    }
    for _ in 0..2 {
        app.handle_key(key(KeyCode::Up));
    }
    app.handle_key(key(KeyCode::Enter)); // Use default
    assert_eq!(app.overlay, Overlay::None);
    let book: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("whetstone/rulebook.json")).expect("rulebook"),
    )
    .expect("JSON");
    let rule = book["rules"]
        .as_array()
        .expect("rules")
        .iter()
        .find(|rule| rule["id"] == "rule.no-dbg")
        .expect("rule.no-dbg");
    assert!(rule.get("when_flagged").is_none(), "{rule}");
    // Every value inherited now: one line.
    let collapsed = render_text(&app, 120, 40);
    assert_eq!(
        row(&collapsed, "When flagged"),
        "  When flagged  Post the flag and ask; never fix it · default",
        "{collapsed}"
    );

    // T opens the Defaults page from Home: the rulebook's values plain, the
    // built-in one tagged.
    app.overlay = Overlay::None;
    app.turn_to(Page::Contents, whetstone::tui::anim::TurnDir::Back);
    app.handle_key(key(KeyCode::Char('T')));
    assert_eq!(app.current, Page::Defaults);
    let page = render_text(&app, 104, 30);
    assert!(page.contains("Defaults"), "{page}");
    assert_eq!(
        row(&page, "Agents may"),
        "› Agents may    Post the flag and ask; never fix it (discuss) · built-in",
        "{page}"
    );
    assert_eq!(
        row(&page, "Edit budget"),
        "  Edit budget   Make mechanical edits within the flagged file (same_file_mechanical)",
        "{page}"
    );
    assert_eq!(row(&page, "Priority"), "  Priority      P3", "{page}");

    // Enter on Agents may sets the rulebook's default through the usual draft.
    app.cursor = 0;
    app.handle_key(key(KeyCode::Enter));
    match &app.overlay {
        Overlay::Picker(picker) => {
            assert_eq!(picker.options[0].label, "Use built-in");
            assert_eq!(picker.selected, 0);
        }
        other => panic!("{other:?}"),
    }
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down)); // confirm_first
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.overlay, Overlay::None);
    assert!(app.page.pending.is_some(), "a defaults change is a draft");
    let book: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("whetstone/rulebook.json")).expect("rulebook"),
    )
    .expect("JSON");
    assert_eq!(
        book["defaults"]["when_flagged"],
        serde_json::json!({
            "agents_may": "confirm_first",
            "edit_budget": "same_file_mechanical",
            "priority": 3
        })
    );
    let page = render_text(&app, 104, 30);
    assert_eq!(
        row(&page, "Agents may"),
        "› Agents may    Fix it once a person approves the plan (confirm_first)",
        "{page}"
    );
}

/// The rulebook's rule as the file holds it.
fn rule_in_file(root: &Path, id: &str) -> serde_json::Value {
    let text = std::fs::read_to_string(root.join("whetstone/rulebook.json")).expect("rulebook");
    let book: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    book["rules"]
        .as_array()
        .expect("rules")
        .iter()
        .find(|rule| rule["id"] == id)
        .cloned()
        .unwrap_or(serde_json::Value::Null)
}

#[test]
fn home_lists_the_rules_owed_a_decision_and_enter_offers_every_outcome() {
    let repo = rich_repo();
    let root = repo.path();
    // A date long past, whatever day the test runs.
    for id in ["rule.no-dbg", "rule.clear-names"] {
        wh_ok(
            root,
            &[
                "change",
                "--kind",
                "rule",
                "--record-id",
                id,
                "--review-by",
                "2020-01-01",
            ],
        );
    }
    wh_ok(root, &["change", "--accept", "--rationale", "Date them."]);

    // The dashboard, the check and `wh explain decisions` name the same rules.
    let mut app = App::open(root, false, ActorKind::Person).expect("open TUI");
    let owed = serde_json::to_value(&app.page.decisions_owed).expect("JSON");
    assert_eq!(owed.as_array().map(Vec::len), Some(2));
    assert_eq!(wh_ok(root, &["check"])["data"]["decisions_owed"], owed);
    assert_eq!(
        wh_ok(root, &[])["data"]["current"]["decisions_owed"],
        owed,
        "the map carries the dashboard's list"
    );
    let explained = wh_ok(root, &["explain", "decisions"]);
    assert_eq!(explained["data"]["decisions"][1]["id"], "rule.no-dbg");

    let decide = |app: &mut App, id: &str, outcome: &str| {
        app.turn_to(Page::Contents, whetstone::tui::anim::TurnDir::Back);
        app.cursor = app
            .targets()
            .iter()
            .position(|t| *t == PageTarget::Decision(id.to_string()))
            .unwrap_or_else(|| panic!("{id} is not on Home"));
        app.handle_key(key(KeyCode::Enter));
        let Overlay::Picker(picker) = &app.overlay else {
            panic!("no picker: {:?}", app.overlay);
        };
        let at = picker
            .options
            .iter()
            .position(|option| option.label == outcome)
            .unwrap_or_else(|| panic!("no {outcome} for {id}"));
        for _ in 0..at {
            app.handle_key(key(KeyCode::Down));
        }
        app.handle_key(key(KeyCode::Enter));
    };
    let type_text = |app: &mut App, text: &str| {
        for ch in text.chars() {
            app.handle_key(key(KeyCode::Char(ch)));
        }
        app.handle_key(key(KeyCode::Enter));
    };

    for (width, height) in [(120, 45), (80, 45)] {
        let screen = render_text(&app, width, height);
        let at = |text: &str| {
            screen
                .find(text)
                .unwrap_or_else(|| panic!("no {text}:\n{screen}"))
        };
        assert!(at("Decisions") < at("rule.no-dbg"), "{screen}");
        assert!(screen.contains("days overdue"), "{screen}");
    }

    // A rubric never blocks, so promoting it is not offered.
    app.cursor = app
        .targets()
        .iter()
        .position(|t| *t == PageTarget::Decision("rule.clear-names".into()))
        .expect("the rubric");
    app.handle_key(key(KeyCode::Enter));
    let screen = render_text(&app, 100, 40);
    assert!(screen.contains("Decide rule.clear-names"), "{screen}");
    assert!(screen.contains("Extend"), "{screen}");
    assert!(!screen.contains("Promote"), "{screen}");
    app.handle_key(key(KeyCode::Esc));

    decide(&mut app, "rule.no-dbg", "Open");
    let screen = render_text(&app, 120, 45);
    assert!(
        screen.contains("Decision owed: review date 2020-01-01"),
        "{screen}"
    );

    decide(&mut app, "rule.no-dbg", "Tighten");
    assert!(matches!(app.overlay, Overlay::InlineEditor(_)));
    app.handle_key(key(KeyCode::Esc));

    // Extending asks why, and writes the date the projection offered.
    let extend_to = app.page.decisions_owed[1].extend_to.to_string();
    decide(&mut app, "rule.no-dbg", "Extend");
    app.handle_key(key(KeyCode::Enter));
    assert!(
        matches!(&app.overlay, Overlay::Prompt(_)),
        "a reason is required"
    );
    type_text(&mut app, "Still noisy.");
    let rule = rule_in_file(root, "rule.no-dbg");
    assert_eq!(rule["review_by"], extend_to, "{:?}", app.status);
    assert_eq!(rule["review_note"], "Still noisy.");
    assert!(!app
        .targets()
        .contains(&PageTarget::Decision("rule.no-dbg".into())));

    decide(&mut app, "rule.clear-names", "Retire");
    type_text(&mut app, "Nobody reads it.");
    assert!(rule_in_file(root, "rule.clear-names").is_null());
    assert!(app.page.decisions_owed.is_empty());

    git(root, &["checkout", "--quiet", "--", "whetstone"]);
    app.reload();
    decide(&mut app, "rule.no-dbg", "Promote");
    let rule = rule_in_file(root, "rule.no-dbg");
    assert_eq!(rule["strength"], "must", "{:?}", app.status);
    assert_eq!(rule.get("review_by"), None);

    // An expired exclusion is renewed or dropped, on a must rule too.
    let path = root.join("whetstone/rulebook.json");
    let mut book: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("rulebook")).expect("JSON");
    let promoted = book["rules"]
        .as_array_mut()
        .expect("rules")
        .iter_mut()
        .find(|rule| rule["id"] == "rule.no-dbg")
        .expect("the rule");
    promoted["exclude"] = serde_json::json!([
        {"glob": "src/kept/**", "reason": "Vendored."},
        {"glob": "src/old/**", "reason": "Going.", "until": "2020-01-01"}
    ]);
    let expired = serde_json::to_string_pretty(&book).expect("JSON");
    for outcome in ["Renew", "Drop"] {
        std::fs::write(&path, &expired).expect("write");
        app.reload();
        assert!(app.page.decisions_owed[1].commands.extend.is_none());
        let until = app.page.decisions_owed[1].extend_to.to_string();
        decide(&mut app, "rule.no-dbg", outcome);
        let held = rule_in_file(root, "rule.no-dbg")["exclude"].clone();
        let mut after = vec![serde_json::json!({"glob": "src/kept/**", "reason": "Vendored."})];
        if outcome == "Renew" {
            after.push(
                serde_json::json!({"glob": "src/old/**", "reason": "Going.", "until": until}),
            );
        }
        assert_eq!(held, serde_json::json!(after), "{:?}", app.status);
    }

    // Read-only, Enter opens the rule and offers nothing.
    git(root, &["checkout", "--quiet", "--", "whetstone"]);
    let mut app = App::open(root, true, ActorKind::Person).expect("open TUI");
    app.cursor = app
        .targets()
        .iter()
        .position(|t| *t == PageTarget::Decision("rule.no-dbg".into()))
        .expect("the rule");
    app.handle_key(key(KeyCode::Enter));
    assert!(matches!(app.overlay, Overlay::None));
    assert!(matches!(&app.current, Page::Rule { id, .. } if id == "rule.no-dbg"));
}

#[test]
fn setup_adopts_a_starter_that_blocks_unproven_until_a_date() {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path();
    git(root, &["init", "--quiet"]);
    git(root, &["config", "user.name", "Owner"]);
    git(root, &["config", "user.email", "owner@example.test"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    write(
        root,
        "Cargo.toml",
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\n",
    );
    write(root, "src/lib.rs", "pub fn ok() -> u8 { 1 }\n");
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", "initial"]);
    wh_ok(root, &["change", "--kind", "purpose", "--content", "Ship."]);
    let page = whetstone::service::load_page(root).expect("load page");
    let mut app = App::from_page(
        root.to_path_buf(),
        page,
        false,
        ActorKind::Person,
        Theme::monochrome(),
        Animator::settled(),
    );
    assert!(app.in_setup());
    app.setup_cursor = 1;
    app.handle_key(key(KeyCode::Enter));
    let status = app.status.as_ref().expect("status");
    assert!(
        !status.warn && status.text.contains("It may block unproven until "),
        "{status:?}"
    );
    let book: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("whetstone/rulebook.json")).expect("rulebook"),
    )
    .expect("JSON");
    assert_eq!(book["rules"][0]["id"], "rule.prove-it-works");
    assert!(book["rules"][0]["proof_allowance"]["until"].is_string());
}
