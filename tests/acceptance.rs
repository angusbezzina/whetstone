//! The epic's acceptance, from a terminal alone: every step is a `wh`
//! invocation read through its envelope, and no step needs the page. At the
//! end, the dashboard's backend reads the same map bare `wh` prints.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use serde_json::Value;
use whetstone::dashboard::{DashboardHandle, DashboardMode};
use whetstone::dashboard_service::CommandDashboardBackend;

fn wh(root: &Path, args: &[&str]) -> Output {
    Command::new(PathBuf::from(env!("CARGO_BIN_EXE_whetstone")))
        .args(args)
        .current_dir(root)
        .output()
        .expect("run wh")
}

fn envelope(root: &Path, args: &[&str]) -> Value {
    let mut all = args.to_vec();
    all.push("--json");
    let output = wh(root, &all);
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{args:?}: {error}\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
    std::fs::write(path, text).expect("write");
}

#[test]
fn from_prose_to_a_blocked_violation_in_a_terminal_alone() {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path();
    git(root, &["init", "--quiet"]);
    git(root, &["config", "user.name", "Owner"]);
    git(root, &["config", "user.email", "owner@example.test"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    write(
        root,
        "src/handlers/orders.rs",
        "use crate::service::Orders;\n",
    );
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", "base"]);

    // 1. Init with a mission and a principle.
    let init = envelope(
        root,
        &[
            "init",
            "--action",
            "agree",
            "--mission",
            "Ship finished, layered code.",
            "--custom-principle",
            "Handlers go through the service layer.",
        ],
    );
    assert_eq!(init["state"], "success", "{init:#}");
    let map = envelope(root, &[]);
    let principle = map["data"]["current"]["principles"][0]["id"]
        .as_str()
        .expect("a principle")
        .to_string();

    // 2. Prose to a candidate, then the loop to a proven hard rule.
    let compiled = envelope(
        root,
        &[
            "change",
            "--from-text",
            "Handlers must never import the storage module.",
        ],
    );
    let candidate = &compiled["data"]["needs_enforcer"][0];
    let id = candidate["suggested_record_id"]
        .as_str()
        .expect("id")
        .to_string();
    let prose = candidate["prose"].as_str().expect("prose").to_string();
    let draft = |query: &str, preview: bool| {
        let mut args = vec![
            "change",
            "--kind",
            "rule",
            "--record-id",
            &id,
            "--content",
            &prose,
            "--rationale",
            "Storage changes stay behind the service layer.",
            "--strength",
            "must",
            "--path",
            "src/handlers/**",
            "--serves",
            &principle,
            "--ast",
            query,
            "--language",
            "rust",
            "--flag-example",
            "use crate::storage::Db;\n",
            "--flag-path",
            "src/handlers/a.rs",
            "--pass-example",
            "use crate::service::Orders;\n",
            "--pass-path",
            "src/handlers/a.rs",
        ];
        if preview {
            args.push("--preview");
        }
        envelope(root, &args)
    };
    let missed = draft(
        r#"((use_declaration) @match (#match? @match "store"))"#,
        true,
    );
    assert_eq!(missed["data"]["loop"][0]["proof"], "failing", "{missed:#}");
    let query = r#"((use_declaration) @match (#match? @match "\\bstorage\\b"))"#;
    let previewed = draft(query, true);
    assert_eq!(
        previewed["data"]["loop"][0]["proof"], "proven",
        "{previewed:#}"
    );
    let written = draft(query, false);
    assert_eq!(written["state"], "success", "{written:#}");

    // 3. A person accepts.
    let accepted = envelope(
        root,
        &["change", "--accept", "--rationale", "The first rule."],
    );
    assert_eq!(accepted["state"], "success", "{accepted:#}");

    // 4. Bare wh: the rule under its principle, proven.
    let map = envelope(root, &[]);
    let current = &map["data"]["current"];
    assert_eq!(current["principles"][0]["served_by"][0], id.as_str());
    let rule = current["groups"][0]["rules"]
        .as_array()
        .expect("hard rules")
        .iter()
        .find(|rule| rule["id"] == id.as_str())
        .expect("the rule on the map");
    assert_eq!(rule["proof"]["state"], "proven");

    // 5. Explain reaches the mission.
    let explained = envelope(root, &["explain", &id]);
    assert_eq!(
        explained["data"]["chain"]["mission"]["statement"],
        "Ship finished, layered code."
    );
    assert_eq!(
        explained["data"]["chain"]["principle"]["id"],
        principle.as_str()
    );

    // 6. A seeded must violation is blocked; its repair passes.
    let base = git(root, &["rev-parse", "HEAD"]);
    write(root, "src/handlers/orders.rs", "use crate::storage::Db;\n");
    git(
        root,
        &["commit", "--quiet", "-am", "reach storage directly"],
    );
    let blocked = wh(root, &["check", "--ci", "--base", &base, "--json"]);
    assert_eq!(
        blocked.status.code(),
        Some(1),
        "the violation fails whetstone/policy"
    );
    write(
        root,
        "src/handlers/orders.rs",
        "use crate::service::Store;\n",
    );
    git(root, &["commit", "--quiet", "-am", "repair"]);
    let repaired = wh(root, &["check", "--ci", "--base", &base, "--json"]);
    assert_eq!(
        repaired.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&repaired.stdout)
    );

    // 7. The dashboard's backend reads the same map.
    let terminal = envelope(root, &[]);
    let handle = DashboardHandle::start(
        DashboardMode::Local {
            allow_mutations: false,
        },
        Arc::new(CommandDashboardBackend::new(root.to_path_buf(), None)),
    )
    .expect("dashboard");
    let host = format!("127.0.0.1:{}", handle.address().port());
    let mut stream = std::net::TcpStream::connect(handle.address()).expect("connect");
    use std::io::{Read, Write};
    write!(
        stream,
        "GET /api/inspect HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .expect("send");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    let body = response.split_once("\r\n\r\n").expect("a body").1;
    let page: Value = serde_json::from_str(body).expect("JSON");
    assert_eq!(page["data"]["current"], terminal["data"]["current"]);
}
