//! A check's flags as GitHub workflow commands, so a reviewer sees the rule
//! beside the code it flags: `::error` for a must rule, `::warning` for a
//! should rule. A rule that reached no verdict (unknown) gets one annotation
//! without a file that gives the reason, since an unknown must rule fails the
//! check as surely as a flag does. With a base revision only
//! flags on lines the change added or modified are annotated (a flag about a
//! whole file lands on line 1 of a changed file); a flag with no file is
//! annotated without one. A must rule that flags only outside the change
//! still fails the check, so its flags there get one annotation without a
//! file that names where they are. A gate that listed only its first flags
//! gets one more annotation saying how many were left out. In CI, a must rule
//! that fails the check for lack of proof gets one on the rulebook.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use serde_json::Value;

use crate::rulebook::RULEBOOK_PATH;

/// The workflow commands for the failed and unknown gates in a check's
/// envelope data and, with `ci`, for the must rules that lack proof.
pub fn render(project_root: &Path, data: &Value, base: Option<&str>, ci: bool) -> String {
    let changed = base.and_then(|base| changed_lines(project_root, base));
    let mut out = String::new();
    for gate in data
        .get("gates")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let state = gate.get("state").and_then(Value::as_str);
        if !matches!(state, Some("fail" | "unknown")) {
            continue;
        }
        let level = match gate.get("strength").and_then(Value::as_str) {
            Some("must" | "tolerate") => "error",
            _ => "warning",
        };
        let id = gate.get("id").and_then(Value::as_str).unwrap_or_default();
        let name = gate.get("name").and_then(Value::as_str).unwrap_or_default();
        let title = format!("{id}: {name}");
        if state == Some("unknown") {
            let summary = gate
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let note = format!("The rule reached no verdict, which is not a pass: {summary}");
            command(&mut out, level, None, &title, &note, id);
            continue;
        }
        let failures = gate
            .get("failures")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if failures.is_empty() {
            let summary = gate
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or_default();
            command(&mut out, level, None, &title, summary, id);
            continue;
        }
        let mut outside = Vec::new();
        for failure in failures {
            let location = failure
                .get("location")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let message = failure
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let place = place(project_root, location);
            let shown = match (&place, &changed) {
                (Some((path, line)), Some(changed)) => match changed.get(path) {
                    Some(lines) => line.map_or(true, |line| lines.contains(&line)),
                    None => false,
                },
                _ => true,
            };
            if shown {
                command(
                    &mut out,
                    level,
                    place.map(|(path, line)| (path, line.unwrap_or(1))),
                    &title,
                    message,
                    id,
                );
            } else if level == "error" {
                outside.push(location.to_string());
            }
        }
        if !outside.is_empty() {
            const NAMED: usize = 3;
            let mut places = outside
                .iter()
                .take(NAMED)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            if outside.len() > NAMED {
                let _ = write!(places, " and {} more", outside.len() - NAMED);
            }
            let note = format!(
                "{} flag(s) of this must rule are on lines this change did not touch, and they still fail the check: {places}.",
                outside.len()
            );
            command(&mut out, level, None, &title, &note, id);
        }
        let omitted = gate.get("omitted").and_then(Value::as_u64).unwrap_or(0);
        if omitted > 0 {
            let note =
                format!("{omitted} more flag(s) of this rule are left out of these annotations.");
            command(&mut out, level, None, &title, &note, id);
        }
    }
    let owing = if ci { owing_proof(data) } else { Vec::new() };
    fixtures(&mut out, data, &owing);
    let line = crate::service::check::proofs::line_finder(project_root);
    for rule in owing {
        let id = text(rule, "id");
        let allowance = match rule["allowance"]["until"].as_str() {
            Some(until) => format!("its allowance ended {until}"),
            None => "it has no allowance".to_string(),
        };
        let note = format!(
            "No flag and pass example its enforcer can run proves this must rule, and {allowance}, so it fails the check. Prove it: {}",
            text(rule, "prove")
        );
        command(
            &mut out,
            "error",
            Some((RULEBOOK_PATH.to_string(), line(id).max(1))),
            &format!("{id}: not proven"),
            &note,
            id,
        );
    }
    out
}

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value[field].as_str().unwrap_or_default()
}

/// The must rules without proof that no allowance covers today, which fail
/// a CI check by themselves.
fn owing_proof(data: &Value) -> Vec<&Value> {
    data["unproven_must"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|rule| rule["allowance"].is_null() || rule["expired"] == true)
        .collect()
}

/// A rule's fixtures that did not prove it, on the rulebook line that names
/// the rule: `::error` for a must rule
/// whose fixture failed or reached no verdict, `::warning` otherwise. The
/// rules `owing` proof have an annotation of their own.
fn fixtures(out: &mut String, data: &Value, owing: &[&Value]) {
    let gates = data
        .pointer("/fixtures/gates")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for gate in gates {
        let proof = gate
            .get("proof")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if proof == "proven" || owing.iter().any(|rule| rule["id"] == gate["id"]) {
            continue;
        }
        let must = matches!(
            gate.get("strength").and_then(Value::as_str),
            Some("must" | "tolerate")
        );
        let level = if must && matches!(proof, "failing" | "unknown") {
            "error"
        } else {
            "warning"
        };
        let id = gate.get("id").and_then(Value::as_str).unwrap_or_default();
        let summary = gate
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let place = gate
            .get("location")
            .and_then(Value::as_str)
            .and_then(|location| location.rsplit_once(':'))
            .map(|(path, line)| (path.to_string(), line.parse().unwrap_or(1)));
        let title = format!("{id}: fixtures {proof}");
        command(out, level, place, &title, summary, id);
    }
}

fn command(
    out: &mut String,
    level: &str,
    place: Option<(String, usize)>,
    title: &str,
    message: &str,
    rule: &str,
) {
    let message = format!("{message} (wh explain {rule})");
    let _ = match place {
        Some((path, line)) => writeln!(
            out,
            "::{level} file={},line={line},title={}::{}",
            property(&path),
            property(title),
            data(&message)
        ),
        None => writeln!(
            out,
            "::{level} title={}::{}",
            property(title),
            data(&message)
        ),
    };
}

/// A failure location as a repository file and line, when it names one.
fn place(project_root: &Path, location: &str) -> Option<(String, Option<usize>)> {
    let mut parts = location.splitn(3, ':');
    let path = parts.next()?.trim().trim_start_matches("./");
    if path.is_empty() || !crate::domain::safe_relative_path(path) {
        return None;
    }
    if !project_root.join(path).is_file() {
        return None;
    }
    let line = parts
        .next()
        .and_then(|line| line.trim().parse::<usize>().ok());
    Some((path.to_string(), line))
}

/// The lines each changed file added or modified since `base`, read from a
/// zero-context diff of the working tree.
pub fn changed_lines(project_root: &Path, base: &str) -> Option<BTreeMap<String, BTreeSet<usize>>> {
    if base.starts_with('-') {
        return None;
    }
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args([
            "diff",
            "--unified=0",
            "--no-color",
            "--no-ext-diff",
            "--no-renames",
            base,
            "--",
        ])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut changed = BTreeMap::<String, BTreeSet<usize>>::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("+++ b/") {
            current = Some(path.to_string());
            changed.entry(path.to_string()).or_default();
        } else if line.starts_with("+++ ") {
            current = None;
        } else if let (Some(hunk), Some(path)) = (line.strip_prefix("@@ "), current.as_ref()) {
            // @@ -a,b +c,d @@: lines c .. c+d-1 are new (d defaults to 1).
            let Some(added) = hunk.split_whitespace().find(|part| part.starts_with('+')) else {
                continue;
            };
            let mut numbers = added.trim_start_matches('+').split(',');
            let start = numbers.next().and_then(|start| start.parse::<usize>().ok());
            let count = numbers
                .next()
                .map_or(Some(1), |count| count.parse::<usize>().ok());
            if let (Some(start), Some(count)) = (start, count) {
                changed
                    .entry(path.clone())
                    .or_default()
                    .extend(start..start + count);
            }
        }
    }
    Some(changed)
}

/// Escape workflow command data.
fn data(text: &str) -> String {
    text.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// Escape a workflow command property.
fn property(text: &str) -> String {
    data(text).replace(':', "%3A").replace(',', "%2C")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_become_workflow_commands_by_strength_and_place() {
        let temp = tempfile::tempdir().expect("temp");
        std::fs::create_dir_all(temp.path().join("src")).expect("src");
        std::fs::write(temp.path().join("src/a.rs"), "a\nb\n").expect("a");
        let data = serde_json::json!({"gates": [
            {"id": "rule.must", "name": "No unwrap, ever", "strength": "must", "state": "fail",
             "failures": [{"location": "src/a.rs:2", "message": "x.unwrap()"}]},
            {"id": "rule.should", "name": "Short files", "strength": "should", "state": "fail",
             "failures": [{"location": "src/a.rs", "message": "100% too long"}]},
            {"id": "rule.repo", "name": "Tests pass", "strength": "must", "state": "fail",
             "failures": [{"location": "exit code 1", "message": "failed"}]},
            {"id": "rule.ok", "name": "Fine", "strength": "must", "state": "pass", "failures": []}
        ]});
        assert_eq!(
            render(temp.path(), &data, None, false),
            "::error file=src/a.rs,line=2,title=rule.must%3A No unwrap%2C ever::x.unwrap() (wh explain rule.must)\n\
             ::warning file=src/a.rs,line=1,title=rule.should%3A Short files::100%25 too long (wh explain rule.should)\n\
             ::error title=rule.repo%3A Tests pass::failed (wh explain rule.repo)\n"
        );
    }

    #[test]
    fn an_unknown_rule_is_annotated_with_its_reason_by_strength() {
        let temp = tempfile::tempdir().expect("temp");
        let data = serde_json::json!({"gates": [
            {"id": "rule.desktop", "name": "Buttons are named", "strength": "must", "state": "unknown",
             "summary": "The command could not reach a verdict (exit 69): PERM_DENIED", "failures": []},
            {"id": "rule.soft", "name": "Soft", "strength": "should", "state": "unknown",
             "summary": "The gate timed out after 900s; a timeout is not a result.", "failures": []},
            {"id": "rule.ok", "name": "Fine", "strength": "must", "state": "pass", "summary": "Passed.", "failures": []}
        ]});
        assert_eq!(
            render(temp.path(), &data, None, false),
            "::error title=rule.desktop%3A Buttons are named::The rule reached no verdict, which is not a pass: The command could not reach a verdict (exit 69): PERM_DENIED (wh explain rule.desktop)\n\
             ::warning title=rule.soft%3A Soft::The rule reached no verdict, which is not a pass: The gate timed out after 900s; a timeout is not a result. (wh explain rule.soft)\n"
        );
    }

    #[test]
    fn a_must_flag_outside_the_change_is_still_annotated() {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path();
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .arg("-C")
                .arg(root)
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .status()
                .expect("git");
            assert!(status.success(), "git {args:?}");
        };
        git(&["init", "-q"]);
        std::fs::create_dir_all(root.join("src")).expect("src");
        std::fs::write(root.join("src/a.rs"), "a\nb\n").expect("a");
        std::fs::write(root.join("src/old.rs"), "x\n").expect("old");
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "base"]);
        std::fs::write(root.join("src/a.rs"), "a\nb\nc\n").expect("a");
        let data = serde_json::json!({"gates": [
            {"id": "rule.must", "name": "No unwrap", "strength": "must", "state": "fail",
             "failures": [
                {"location": "src/a.rs:3", "message": "in the change"},
                {"location": "src/a.rs:1", "message": "above the change"},
                {"location": "src/old.rs:1", "message": "in an untouched file"}
             ]},
            {"id": "rule.should", "name": "Short", "strength": "should", "state": "fail",
             "failures": [{"location": "src/old.rs:1", "message": "long"}]}
        ]});
        assert_eq!(
            render(root, &data, Some("HEAD"), false),
            "::error file=src/a.rs,line=3,title=rule.must%3A No unwrap::in the change (wh explain rule.must)\n\
             ::error title=rule.must%3A No unwrap::2 flag(s) of this must rule are on lines this change did not touch, and they still fail the check: src/a.rs:1, src/old.rs:1. (wh explain rule.must)\n"
        );
    }
}
