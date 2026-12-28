//! Onboarding a repository from the guidance it already has: wh init lists
//! the prose, wh change --from-file compiles several files with each
//! candidate's file and lines, a drafted rule records the sentence it came
//! from, and wh change --accept names the prose a proven rule replaces.
//! wh never edits the prose and never runs a command it read in it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_whetstone"))
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("run git in isolated fixture");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("utf-8 git output")
}

/// A throwaway Git repository, never this one.
struct Repo {
    _temp: tempfile::TempDir,
    root: PathBuf,
}

impl Repo {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("create isolated repository");
        let root = temp.path().canonicalize().expect("canonical fixture root");
        git(&root, &["init", "--quiet"]);
        git(&root, &["config", "user.name", "Test Owner"]);
        git(&root, &["config", "user.email", "owner@example.invalid"]);
        git(&root, &["config", "commit.gpgsign", "false"]);
        Self { _temp: temp, root }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(bin())
            .args(args)
            .current_dir(&self.root)
            .output()
            .expect("run wh")
    }

    fn wh(&self, args: &[&str]) -> Value {
        let mut all = args.to_vec();
        all.push("--json");
        let output = self.run(&all);
        serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
            panic!(
                "expected JSON ({error})\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        })
    }

    fn write(&self, path: &str, text: &str) {
        let full = self.root.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).expect("create fixture directory");
        }
        std::fs::write(full, text).expect("write fixture file");
    }

    fn commit(&self, message: &str) {
        git(&self.root, &["add", "-A"]);
        git(
            &self.root,
            &["commit", "--quiet", "--no-verify", "-m", message],
        );
    }

    fn status(&self) -> String {
        git(
            &self.root,
            &["status", "--porcelain=v1", "--untracked-files=all"],
        )
    }

    fn rulebook(&self) -> Value {
        serde_json::from_slice(
            &std::fs::read(self.root.join("whetstone/rulebook.json")).expect("rulebook"),
        )
        .expect("rulebook JSON")
    }

    fn rule(&self, id: &str) -> Value {
        self.rulebook()["rules"]
            .as_array()
            .expect("rules")
            .iter()
            .find(|rule| rule["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("{id} is not in the rulebook"))
    }

    /// A Rust repository with a purpose committed.
    fn rust() -> Self {
        let repo = Self::new();
        repo.write(
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        );
        repo.write(
            "src/main.rs",
            "fn main() {\n    let x: Option<u8> = None;\n    x.unwrap();\n}\n",
        );
        repo.commit("base");
        repo.wh(&["change", "--kind", "mission", "--content", "Ship."]);
        repo.wh(&["change", "--accept"]);
        repo
    }
}

fn lines(entries: &Value) -> Vec<(String, u64, u64)> {
    entries
        .as_array()
        .expect("entries")
        .iter()
        .map(|entry| {
            (
                entry["file"].as_str().expect("file").to_string(),
                entry["line"].as_u64().expect("line"),
                entry["end_line"].as_u64().expect("end_line"),
            )
        })
        .collect()
}

#[test]
fn several_files_compile_in_one_envelope_with_each_candidates_file_and_lines() {
    let repo = Repo::rust();
    repo.write(
        "AGENTS.md",
        "# Agents\n\n- Never leave a `dbg!` in the code.\n- Prefer early returns over nested conditionals.\n",
    );
    repo.write(
        "docs/style.md",
        "# Style\n\nKeep functions short. You should name\nthings for what they do.\n",
    );
    repo.write(
        "docs/notes.md",
        "# Notes\n\nThis says nothing a rule can hold.\n",
    );
    // Larger than the 256 KiB a file may be.
    repo.write("docs/huge.md", &"- Never do this.\n".repeat(20_000));
    repo.commit("guidance");
    let preview = repo.wh(&[
        "change",
        "--from-file",
        "AGENTS.md",
        "--from-file",
        "docs/**/*.md",
        "--from-file",
        "missing/**/*.md",
        "--preview",
    ]);
    let data = &preview["data"];
    assert_eq!(data["found"], 4, "{preview}");
    assert_eq!(data["candidates"], 4);
    assert_eq!(data["remaining"], 0);
    assert!(data["continue"].is_null());
    assert_eq!(data["unmatched"], serde_json::json!(["missing/**/*.md"]));
    let mut all = lines(&data["drafts"]);
    all.extend(lines(&data["needs_enforcer"]));
    // The must rule is left out: its prose shows no example.
    assert_eq!(
        lines(&data["lacks_proof"]),
        [("AGENTS.md".to_string(), 3, 3)]
    );
    assert_eq!(data["files"][0]["lacks_proof"], 1, "{preview}");
    all.extend(lines(&data["lacks_proof"]));
    all.sort();
    assert_eq!(
        all,
        [
            ("AGENTS.md".to_string(), 3, 3),
            ("AGENTS.md".to_string(), 4, 4),
            ("docs/style.md".to_string(), 3, 3),
            ("docs/style.md".to_string(), 3, 4),
        ],
        "{preview}"
    );
    // One entry per file, in order; the counts sum to the request's.
    let files = data["files"].as_array().expect("files");
    let paths = files
        .iter()
        .map(|file| file["path"].as_str().expect("path"))
        .collect::<Vec<_>>();
    assert_eq!(
        paths,
        [
            "AGENTS.md",
            "docs/huge.md",
            "docs/notes.md",
            "docs/style.md"
        ]
    );
    let huge = &files[1];
    assert_eq!(huge["bytes"], 17 * 20_000);
    assert!(huge["skipped"]
        .as_str()
        .is_some_and(|why| why.contains("256 KiB")));
    for field in [
        "drafted",
        "not_validatable",
        "needs_enforcer",
        "already_covered",
    ] {
        let sum = files
            .iter()
            .map(|file| file[field].as_u64().expect("count"))
            .sum::<u64>();
        let total = match field {
            "drafted" => data["drafts"].as_array().map(Vec::len),
            "not_validatable" => data["not_validatable"].as_array().map(Vec::len),
            "needs_enforcer" => data["needs_enforcer"].as_array().map(Vec::len),
            _ => data["already"].as_array().map(Vec::len),
        };
        assert_eq!(Some(sum as usize), total, "{field}: {preview}");
    }
    let candidates = files
        .iter()
        .map(|file| file["candidates"].as_u64().expect("candidates"))
        .sum::<u64>();
    assert_eq!(candidates, 4);
}

#[test]
fn a_compile_past_the_bound_pages_and_its_continue_command_resumes_without_repeats() {
    let repo = Repo::rust();
    let items = (1..=70)
        .map(|index| format!("- Prefer plain rule number {index} over a clever one.\n"))
        .collect::<String>();
    repo.write("CONTRIBUTING.md", &items);
    repo.commit("guidance");
    let first = repo.wh(&["change", "--from-file", "CONTRIBUTING.md", "--preview"]);
    assert_eq!(first["data"]["candidates"], 64, "{first}");
    assert_eq!(first["data"]["found"], 70);
    assert_eq!(first["data"]["remaining"], 6);
    let command = first["data"]["continue"].as_str().expect("continue");
    assert_eq!(
        command,
        "wh change --from-file CONTRIBUTING.md --preview --start-at 65"
    );
    let args = command.split_whitespace().skip(1).collect::<Vec<_>>();
    let second = repo.wh(&args);
    assert_eq!(second["data"]["candidates"], 6, "{second}");
    assert_eq!(second["data"]["remaining"], 0);
    let firsts = lines(&first["data"]["needs_enforcer"]);
    let seconds = lines(&second["data"]["needs_enforcer"]);
    assert_eq!(firsts.len() + seconds.len(), 70);
    assert!(seconds.iter().all(|line| !firsts.contains(line)));
    assert_eq!(seconds[0].1, 65);
}

#[test]
fn a_command_named_in_prose_is_suggested_and_never_run() {
    let repo = Repo::rust();
    repo.write("make-marker.sh", "#!/bin/sh\ntouch ran-from-prose\n");
    repo.write(
        "AGENTS.md",
        "# Agents\n\n- Always run `sh make-marker.sh` before you push.\n",
    );
    repo.commit("guidance");
    let compiled = repo.wh(&["change", "--from-file", "AGENTS.md"]);
    assert!(
        !repo.root.join("ran-from-prose").exists(),
        "wh ran a command it read in prose: {compiled}"
    );
    let entry = &compiled["data"]["needs_enforcer"][0];
    assert_eq!(entry["suggested_enforcer"]["command"], "sh make-marker.sh");
    assert!(entry["preview"]
        .as_str()
        .expect("preview")
        .contains("--validator 'sh make-marker.sh'"));
    assert!(entry["preview"]
        .as_str()
        .expect("preview")
        .contains("--source-prose AGENTS.md:3"));
    assert_eq!(compiled["data"]["drafts"], serde_json::json!([]));
}

#[test]
fn a_drafted_rule_records_its_sentence_and_the_accept_names_the_prose_it_replaces() {
    let repo = Repo::rust();
    repo.write(
        "AGENTS.md",
        "# Agents\n\nOpen a draft first. Never call\n`.unwrap()` in `src`.\n\n- Never leave a `dbg!` in the code.\n",
    );
    repo.commit("guidance");
    let compiled = repo.wh(&[
        "change",
        "--from-file",
        "AGENTS.md",
        "--unproven-until",
        "9999-12-31",
        "--unproven-reason",
        "Examples follow.",
    ]);
    let drafts = compiled["data"]["drafts"].as_array().expect("drafts");
    assert_eq!(drafts.len(), 2, "{compiled}");
    let unwrap = drafts
        .iter()
        .find(|draft| draft["line"] == 3)
        .expect("the unwrap sentence");
    assert_eq!(unwrap["end_line"], 4);
    let id = unwrap["record_id"].as_str().expect("id").to_string();
    let rule = repo.rule(&id);
    assert_eq!(rule["source"]["kind"], "prose");
    assert_eq!(rule["source"]["reference"], "AGENTS.md:3-4");
    assert_eq!(
        rule["source"]["prose"],
        serde_json::json!({
            "path": "AGENTS.md",
            "line": 3,
            "end_line": 4,
            "text": "Never call `.unwrap()` in `src`."
        })
    );
    // The strict reader reads it back.
    let explained = repo.wh(&["explain", &id]);
    assert_eq!(explained["state"], "success", "{explained}");
    assert!(explained["data"]["text"]
        .as_str()
        .expect("text")
        .contains("From: AGENTS.md:3-4: \"Never call `.unwrap()` in `src`.\""));
    assert_eq!(
        explained["data"]["rule"]["source"]["prose"]["line"], 3,
        "{explained}"
    );

    // Proven by examples: the dbg! rule gets a flag and a pass example.
    let dbg = drafts
        .iter()
        .find(|draft| draft["line"] == 6)
        .expect("the dbg sentence")["record_id"]
        .as_str()
        .expect("id")
        .to_string();
    let proven = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        &dbg,
        "--flag-example",
        "fn f() { dbg!(1); }\n",
        "--flag-path",
        "src/a.rs",
        "--pass-example",
        "fn f() {}\n",
        "--pass-path",
        "src/a.rs",
    ]);
    assert_eq!(proven["state"], "success", "{proven}");
    // Its examples end the need for an allowance.
    assert_eq!(repo.rule(&dbg).get("proof_allowance"), None);
    assert_eq!(
        repo.rule(&id)["proof_allowance"],
        serde_json::json!({"until": "9999-12-31", "reason": "Examples follow."})
    );
    // The unwrap rule has no examples: it proves nothing, so its prose stays.
    let accepted = repo.wh(&["change", "--accept"]);
    assert_eq!(accepted["state"], "success", "{accepted}");
    let superseded = accepted["data"]["superseded"]
        .as_array()
        .expect("superseded");
    assert_eq!(superseded.len(), 1, "{accepted}");
    assert_eq!(superseded[0]["rule"], dbg.as_str());
    assert_eq!(superseded[0]["file"], "AGENTS.md");
    assert_eq!(superseded[0]["line"], 6);
    assert_eq!(superseded[0]["end_line"], 6);
    assert_eq!(superseded[0]["stale"], false);
    assert_eq!(superseded[0]["shares_lines"], false);
    assert_eq!(superseded[0]["prose"], "Never leave a `dbg!` in the code.");
    let unproven = accepted["data"]["unproven_prose"]
        .as_array()
        .expect("unproven");
    assert_eq!(unproven[0]["rule"], id.as_str(), "{accepted}");
    // wh never edits the prose.
    assert!(std::fs::read_to_string(repo.root.join("AGENTS.md"))
        .expect("AGENTS.md")
        .contains("Never leave a `dbg!`"));
}

#[test]
fn a_hand_drafted_rule_takes_the_same_source_and_a_changed_line_is_stale() {
    let repo = Repo::rust();
    repo.write(
        "AGENTS.md",
        "# Agents\n\n- Handlers never print to stdout\n  in library code.\n- Something else entirely here.\n",
    );
    repo.commit("guidance");
    let drafted = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.no-println",
        "--content",
        "Library code never prints to stdout.",
        "--rationale",
        "Output belongs to the caller.",
        "--strength",
        "must",
        "--ast",
        "((macro_invocation macro: (identifier) @name) @match (#eq? @name \"println\"))",
        "--language",
        "rust",
        "--flag-example",
        "fn f() { println!(\"x\"); }\n",
        "--flag-path",
        "src/a.rs",
        "--pass-example",
        "fn f() {}\n",
        "--pass-path",
        "src/a.rs",
        "--source-prose",
        "AGENTS.md:4",
    ]);
    assert_eq!(drafted["state"], "success", "{drafted}");
    let rule = repo.rule("rule.no-println");
    assert_eq!(rule["source"]["kind"], "prose");
    assert_eq!(rule["source"]["reference"], "AGENTS.md:3-4");
    assert_eq!(
        rule["source"]["prose"],
        serde_json::json!({
            "path": "AGENTS.md",
            "line": 3,
            "end_line": 4,
            "text": "Handlers never print to stdout in library code."
        })
    );
    // The sentence is edited before the rule is accepted: the entry says
    // so and still names no wrong line as the place to delete.
    repo.write(
        "AGENTS.md",
        "# Agents\n\n- Something else entirely here.\n- Handlers never print to stdout\n  in library code.\n",
    );
    let accepted = repo.wh(&["change", "--accept"]);
    let entry = &accepted["data"]["superseded"][0];
    assert_eq!(entry["rule"], "rule.no-println", "{accepted}");
    assert_eq!(entry["stale"], true);
    assert_eq!(
        entry["now_at"],
        serde_json::json!({"line": 4, "end_line": 5})
    );

    // A rubric is never grounds for deleting prose.
    let rubric = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.small-changes",
        "--content",
        "Changes stay small.",
        "--rationale",
        "Review holds.",
        "--strength",
        "should",
        "--rubric-scope",
        "src/**",
        "--criterion",
        "Is the change small enough to review in one sitting?",
        "--criterion",
        "Does it do one thing?",
        "--criterion",
        "Is each step named?",
        "--criterion-pass",
        "1=a ten-line fix",
        "--criterion-flag",
        "1=a two-thousand-line rewrite",
        "--criterion-pass",
        "2=one bug fixed",
        "--criterion-flag",
        "2=a fix and a refactor",
        "--criterion-pass",
        "3=steps named in the description",
        "--criterion-flag",
        "3=no description",
        "--source-prose",
        "AGENTS.md:3",
    ]);
    assert_eq!(rubric["state"], "success", "{rubric}");
    let accepted = repo.wh(&["change", "--accept"]);
    assert_eq!(
        accepted["data"]["superseded"],
        serde_json::json!([]),
        "{accepted}"
    );
    assert!(accepted["data"]["unproven_prose"][0]["reason"]
        .as_str()
        .is_some_and(|why| why.contains("rubric")));
}

#[test]
fn init_lists_tracked_guidance_once_and_writes_nothing() {
    let repo = Repo::new();
    repo.write(
        "AGENTS.md",
        "# Agents\n\n- Never push to main.\n- Always run the tests.\n",
    );
    std::os::unix::fs::symlink("AGENTS.md", repo.root.join("CLAUDE.md")).expect("symlink");
    repo.write("docs/guide.md", "# Guide\n\nYou should keep it short.\n");
    repo.write("node_modules/pkg/AGENTS.md", "- Never read me.\n");
    repo.write("README.md", "- Never listed: not guidance.\n");
    repo.commit("guidance");
    repo.write("GEMINI.md", "- Never tracked.\n");
    let before = repo.status();
    let inspected = repo.wh(&["init"]);
    assert_eq!(repo.status(), before, "inspection wrote to the tree");
    let guidance = &inspected["data"]["onboarding"]["guidance"];
    assert_eq!(
        guidance["files"],
        serde_json::json!([
            {"path": "AGENTS.md", "bytes": 56, "candidates": 2},
            {"path": "docs/guide.md", "bytes": 35, "candidates": 1},
        ]),
        "{inspected}"
    );
    assert_eq!(guidance["total_files"], 2);
    assert_eq!(guidance["total_bytes"], 91);
    assert_eq!(guidance["total_candidates"], 3);
    assert_eq!(guidance["left_out"], 0);
    let command = guidance["command"].as_str().expect("command");
    assert_eq!(
        command,
        "wh change --from-file AGENTS.md --from-file docs/guide.md --preview"
    );
    assert!(inspected["permitted_actions"]
        .as_array()
        .expect("actions")
        .iter()
        .any(|action| action
            .as_str()
            .is_some_and(|action| action.contains(command))));
    // No rulebook is committed yet, so the ablation is not suggested.
    assert!(guidance.get("ablation").is_none());

    // A repository with no guidance lists none, and the rest is unchanged.
    let empty = Repo::new();
    empty.write("src/lib.rs", "pub fn f() {}\n");
    empty.commit("base");
    let inspected = empty.wh(&["init"]);
    let guidance = &inspected["data"]["onboarding"]["guidance"];
    assert_eq!(guidance["files"], serde_json::json!([]));
    assert!(guidance["command"].is_null());
    assert!(inspected["data"]["onboarding"]["starters"].is_array());
}

#[test]
fn init_names_the_ablation_recipe_only_once_a_rulebook_is_committed_and_guidance_remains() {
    let repo = Repo::rust();
    let without = repo.wh(&["init"]);
    assert!(without["data"]["onboarding"]["guidance"]
        .get("ablation")
        .is_none());
    repo.write("AGENTS.md", "# Agents\n\n- Prefer small changes.\n");
    repo.commit("guidance");
    let with = repo.wh(&["init"]);
    let ablation = &with["data"]["onboarding"]["guidance"]["ablation"];
    assert_eq!(
        ablation["recipe"], "skills/whetstone/references/guidance-ablation.md",
        "{with}"
    );
    assert!(with["permitted_actions"]
        .as_array()
        .expect("actions")
        .iter()
        .any(|action| action
            .as_str()
            .is_some_and(|action| action.contains("guidance-ablation.md"))));
}

#[test]
fn the_prose_budget_template_holds_a_count_that_only_falls() {
    let repo = Repo::rust();
    repo.write(
        "AGENTS.md",
        &"- Keep this guidance short and to the point.\n".repeat(4),
    );
    repo.write("docs/a.md", "A small note.\n");
    repo.commit("guidance");
    let listed = repo.wh(&["change", "--template", "list"]);
    assert!(listed["data"]["templates"]
        .as_array()
        .expect("templates")
        .iter()
        .any(|template| template["name"] == "prose-budget"));
    let preview = repo.wh(&[
        "change",
        "--template",
        "prose-budget",
        "--param",
        "paths={AGENTS.md,docs/**/*.md}",
        "--param",
        "bytes=100",
        "--preview",
    ]);
    assert_eq!(preview["state"], "needs_decision", "{preview}");
    // One file is over the budget today: the rule tolerates exactly that.
    let drafted = repo.wh(&[
        "change",
        "--template",
        "prose-budget",
        "--param",
        "paths={AGENTS.md,docs/**/*.md}",
        "--param",
        "bytes=100",
        "--strength",
        "tolerate",
        "--tolerate",
        "1",
    ]);
    assert_eq!(drafted["state"], "success", "{drafted}");
    let id = drafted["data"]["template"]["record_id"]
        .as_str()
        .expect("id")
        .to_string();
    let rule = repo.rule(&id);
    assert_eq!(rule["strength"], "tolerate");
    assert_eq!(
        rule["enforcer"]["command"],
        "sh whetstone/checks/prose-budget.sh 100"
    );
    assert!(rule["statement"]
        .as_str()
        .expect("statement")
        .contains("over 100 bytes"));
    let proven = repo.wh(&["check", "--fixtures", "--rule", &id]);
    assert_eq!(proven["data"]["gates"][0]["proof"], "proven", "{proven}");
    git(&repo.root, &["add", "whetstone/checks/prose-budget.sh"]);
    git(
        &repo.root,
        &["commit", "--quiet", "--no-verify", "-m", "budget script"],
    );
    let accepted = repo.wh(&["change", "--accept"]);
    assert_eq!(accepted["state"], "success", "{accepted}");
    let held = repo.wh(&["check", "--rule", &id]);
    assert_eq!(held["state"], "success", "{held}");

    // A second file over the budget raises the count: the gate fails.
    repo.write(
        "docs/a.md",
        &"Another long paragraph of guidance.\n".repeat(5),
    );
    let raised = repo.wh(&["check", "--rule", &id]);
    assert_eq!(raised["state"], "violated", "{raised}");

    // Trimming both brings it under what is held.
    repo.write("docs/a.md", "A small note.\n");
    repo.write("AGENTS.md", "- Keep it short.\n");
    let trimmed = repo.wh(&["check", "--rule", &id]);
    assert_eq!(trimmed["state"], "success", "{trimmed}");
    assert_eq!(trimmed["data"]["gates"][0]["count"], 0, "{trimmed}");
}
