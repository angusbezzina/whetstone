//! What a person reads in the terminal: one function per workflow, each
//! reading only the envelope, so the terminal never shows something
//! `--json` lacks. Plain text, no colour, short lines.

use std::fmt::Write as _;

use serde_json::Value;

use crate::service::ServiceResponse;

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value.get(field).and_then(Value::as_str).unwrap_or_default()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub(super) fn render(response: &ServiceResponse) -> String {
    let body = match response.workflow.as_str() {
        "init" => {
            if response.data.get("read_only") == Some(&Value::Bool(true)) {
                if let Some(walkthrough) = super::format_init_walkthrough(response) {
                    return walkthrough;
                }
            }
            String::new()
        }
        "explain" => {
            if let Some(text) = response.data.get("text").and_then(Value::as_str) {
                return text.to_string();
            }
            String::new()
        }
        "orientation" => match response.data.get("current") {
            Some(current) if !current.is_null() => return map(current),
            _ => orientation(response),
        },
        "change" => change(&response.data),
        "check" => check(&response.data),
        _ => String::new(),
    };
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Whetstone · {} · {}",
        response.workflow,
        response.state.label()
    );
    // A check's gate lines are drawn below from data.gates, so the
    // summary's own copies of them are left out.
    let gates_drawn = response.workflow == "check"
        && response.data["gates"]
            .as_array()
            .is_some_and(|gates| !gates.is_empty());
    let owed = judgement_owed(response);
    let decision = crate::service::check::decisions::owed_line(response);
    for line in response.summary.lines() {
        let gate_copy = ["PASS gate:", "FAIL gate:", "WARN gate:", "UNKNOWN gate:"]
            .iter()
            .any(|prefix| line.starts_with(prefix));
        // The judgement line at the end says this, with the command.
        let judgement_copy = owed.is_some() && line.contains("need judgement by the host");
        if !(gates_drawn && gate_copy) && !judgement_copy && Some(line) != decision {
            let _ = writeln!(out, "{line}");
        }
    }
    out.push_str(&body);
    for question in &response.blocking_questions {
        // A question whose substance the body already shows (a failing
        // example's line) is not printed twice.
        let substance = question.rsplit(": ").next().unwrap_or(question);
        if !body.contains(substance) {
            let _ = writeln!(out, "Needs: {question}");
        }
    }
    for action in &response.permitted_actions {
        if owed.as_ref().is_some_and(|(_, command)| *command == action) {
            continue;
        }
        let _ = writeln!(out, "Next: {action}");
    }
    if let Some(line) = judgement_line(response) {
        let _ = writeln!(out, "{line}");
    }
    if let Some(line) = decision {
        let _ = writeln!(out, "{line}");
    }
    out
}

/// The rubric rules a check left to a host, and the brief to grade the
/// change with: none when no rubric is in scope.
fn judgement_owed(response: &ServiceResponse) -> Option<(Vec<&str>, &String)> {
    if response.workflow != "check" {
        return None;
    }
    let ids = list(&response.data["judgement"])
        .iter()
        .filter_map(|rule| rule["id"].as_str())
        .collect::<Vec<_>>();
    let command = response.permitted_actions.iter().find(|action| {
        action.starts_with("wh explain ") && action.ends_with("--format markdown")
    })?;
    (!ids.is_empty()).then_some((ids, command))
}

/// The last line of a check that a rubric covers: what is still owed after
/// the mechanical rules, and the exact command for the brief.
pub(super) fn judgement_line(response: &ServiceResponse) -> Option<String> {
    judgement_owed(response).map(|(ids, command)| {
        format!(
            "Judgement owed (not checked by wh): {}. Grade the change: {command}",
            ids.join(", ")
        )
    })
}

/// Bare `wh` outside a repository with a rulebook.
fn orientation(response: &ServiceResponse) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "No rulebook here yet: wh init drafts one (wh init --no-open in the terminal)."
    );
    let _ = writeln!(
        out,
        "Commands: {}",
        list(&response.data["workflows"])
            .iter()
            .filter_map(Value::as_str)
            .map(|name| format!("wh {name}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    out
}

/// Every rule on the map, by id, from the page's groups.
fn rules(current: &Value) -> Vec<&Value> {
    list(&current["groups"])
        .iter()
        .flat_map(|group| list(&group["rules"]))
        .collect()
}

fn proof(rule: &Value) -> &str {
    rule.pointer("/proof/state")
        .and_then(Value::as_str)
        .unwrap_or("not_run")
}

/// A should or tolerate rule's review date and any rule's expired
/// exclusions, marked when a decision is owed.
fn review(rule: &Value) -> String {
    let expired = match list(&rule["expired_exclusions"]).len() {
        0 => String::new(),
        1 => " · decision owed (1 expired exclusion)".into(),
        count => format!(" · decision owed ({count} expired exclusions)"),
    };
    let dated = match rule["review_by"].as_str() {
        Some(date) if rule["days_overdue"].is_i64() => {
            format!(" · decision owed (review date {date})")
        }
        Some(date) => format!(" · decide by {date}"),
        None => String::new(),
    };
    dated + &expired
}

fn rule_line(rule: &Value) -> String {
    format!(
        "{}  {}{} · {} · {}{}  {}",
        text(rule, "id"),
        text(rule, "strength"),
        rule["tolerated"]
            .as_u64()
            .map(|count| format!(" {count}"))
            .unwrap_or_default(),
        rule.pointer("/check/kind")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        proof(rule),
        review(rule),
        text(rule, "statement")
    )
}

/// The rulebook map: header, purpose, campaigns, each principle with its
/// category and the rules that serve it, unlinked rules, health and
/// pending drafts.
pub(super) fn map(current: &Value) -> String {
    let mut out = String::new();
    let header = &current["header"];
    let revision = header["revision"]
        .as_str()
        .map_or("not committed".to_string(), |revision| {
            format!("rulebook {}", &revision[..revision.len().min(12)])
        });
    let strict = current
        .pointer("/principle_coverage/require_served")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let _ = writeln!(
        out,
        "{}{} · {revision} · {}{}",
        text(header, "project"),
        header["branch"]
            .as_str()
            .map(|branch| format!(" · {branch}"))
            .unwrap_or_default(),
        text(header, "summary"),
        if strict {
            " · every principle served (strict)"
        } else {
            ""
        }
    );
    let upkeep = list(&header["upkeep"])
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    if !upkeep.is_empty() {
        let _ = writeln!(out, "{}", upkeep.join(" · "));
    }
    match current.get("purpose").filter(|purpose| !purpose.is_null()) {
        Some(purpose) => {
            let _ = writeln!(out, "\nPurpose: {}", text(purpose, "statement"));
            if let Some(why) = purpose["rationale"].as_str() {
                let _ = writeln!(out, "  Why: {why}");
            }
        }
        None => {
            let _ = writeln!(
                out,
                "\nPurpose: none yet (wh change --kind purpose --content <text>)"
            );
        }
    }
    let campaigns = list(&current["campaigns"]);
    if !campaigns.is_empty() {
        let _ = writeln!(out, "\nCampaigns");
        for campaign in campaigns {
            let served = list(&campaign["principles"]).len() + list(&campaign["rules"]).len();
            let _ = writeln!(
                out,
                "  {}  {} · {}  {}",
                text(campaign, "id"),
                text(campaign, "status"),
                if campaign["idle"] == true {
                    "nothing serves it".to_string()
                } else {
                    format!("{served} serving")
                },
                text(campaign, "statement")
            );
            for measure in list(&campaign["measures"]) {
                let _ = writeln!(
                    out,
                    "    {}: {} -> {}",
                    text(measure, "rule"),
                    measure["count"]
                        .as_u64()
                        .map_or_else(|| "no count".to_string(), |count| count.to_string()),
                    measure["target"]
                );
            }
        }
    }
    let all = rules(current);
    let by_id = |id: &str| all.iter().find(|rule| text(rule, "id") == id).copied();
    let principles = list(&current["principles"]);
    if !principles.is_empty() {
        let _ = writeln!(out, "\nPrinciples");
        for principle in principles {
            let id = text(principle, "id");
            let served = list(&principle["served_by"]);
            let owners = principle["owners"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|joined| !joined.is_empty())
                .or_else(|| principle["owner"].as_str().map(str::to_string));
            let tag = match (principle["category"].as_str(), owners.as_deref()) {
                (Some(category), Some(owners)) => format!(" [{category} · {owners}]"),
                (Some(category), None) => format!(" [{category}]"),
                _ => String::new(),
            };
            let _ = writeln!(out, "  {id}{tag}  {}", text(principle, "statement"));
            for yielded in list(&principle["yields_to"]) {
                let _ = writeln!(
                    out,
                    "    yields to {}: {}",
                    text(yielded, "principle"),
                    text(yielded, "reason")
                );
            }
            if served.is_empty() {
                let _ = writeln!(
                    out,
                    "    ! no rule serves it ({}): wh change --kind rule --record-id <id> ... --serves {id}",
                    text(principle, "hint")
                );
            }
            for rule in served.iter().filter_map(Value::as_str).filter_map(by_id) {
                let _ = writeln!(out, "    {}", rule_line(rule));
            }
        }
    }
    let unlinked = all
        .iter()
        .filter(|rule| rule.get("serves").map_or(true, Value::is_null))
        .collect::<Vec<_>>();
    if !unlinked.is_empty() {
        let _ = writeln!(
            out,
            "\n{}",
            if principles.is_empty() {
                "Rules"
            } else {
                "Rules that serve no principle"
            }
        );
        for rule in unlinked {
            let mark = if principles.is_empty() { " " } else { "!" };
            let _ = writeln!(out, "  {mark} {}", rule_line(rule));
        }
    }
    let health = &current["health"];
    let items = list(&health["items"]);
    let _ = writeln!(out, "\nHealth");
    if items.is_empty() {
        let _ = writeln!(
            out,
            "  {}",
            health["healthy"].as_str().unwrap_or("Nothing to report.")
        );
    }
    for item in items {
        let mark = if text(item, "tone") == "fail" {
            "x"
        } else {
            "!"
        };
        let _ = writeln!(out, "  {mark} {}", text(item, "text"));
        for detail in list(&item["detail"])
            .iter()
            .filter_map(Value::as_str)
            .take(5)
        {
            let _ = writeln!(out, "      {detail}");
        }
        if let Some(fix) = item["fix"].as_str() {
            let _ = writeln!(out, "    fix: {fix}");
        }
    }
    if let Some(pending) = current.get("pending").filter(|pending| !pending.is_null()) {
        out.push('\n');
        out.push_str(&pending_block(pending));
    }
    let _ = writeln!(
        out,
        "\nNext: wh explain --for <paths> · wh explain <id> (or purpose) · wh change · wh check · wh check --fixtures · wh dash"
    );
    out
}

/// The drafts in the working tree: each entry's fields before and after,
/// the principle links they change, and the commit accepting would make.
pub(super) fn pending_block(pending: &Value) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Pending ({}): {}",
        pending["count"].as_u64().unwrap_or_default(),
        text(pending, "summary")
    );
    for change in list(&pending["changes"]) {
        out.push_str(&entry_change(change));
    }
    let links = &pending["links"];
    for link in list(&links["added"]) {
        let _ = writeln!(
            out,
            "  + link {} serves {}",
            text(link, "rule"),
            text(link, "principle")
        );
    }
    for link in list(&links["removed"]) {
        let _ = writeln!(
            out,
            "  - link {} no longer serves {}",
            text(link, "rule"),
            text(link, "principle")
        );
    }
    for link in list(&links["reaimed"]) {
        let _ = writeln!(
            out,
            "  ~ link {} serves {} instead of {}",
            text(link, "rule"),
            text(link, "to"),
            text(link, "from")
        );
    }
    for id in list(&links["unserved"]).iter().filter_map(Value::as_str) {
        let _ = writeln!(out, "  ! {id} would have no rule serving it");
    }
    for id in list(&links["unlinked"]).iter().filter_map(Value::as_str) {
        let _ = writeln!(out, "  ! {id} would serve no principle");
    }
    let message = &pending["message"];
    let _ = writeln!(out, "  Accepting commits: {}", text(message, "subject"));
    let _ = writeln!(out, "  wh change --accept   ·   wh change --withdraw");
    out
}

fn entry_change(change: &Value) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "  {} {} {}: {}",
        text(change, "action"),
        text(change, "kind"),
        text(change, "id"),
        text(change, "title")
    );
    for field in list(&change["fields"]) {
        let shown = |side: &str| {
            field[side].as_str().map_or("(none)".to_string(), |value| {
                let value = value.replace('\n', " ");
                if value.chars().count() > 100 {
                    format!("{}…", value.chars().take(99).collect::<String>())
                } else {
                    value
                }
            })
        };
        let _ = writeln!(
            out,
            "    {}: {} → {}",
            text(field, "field"),
            shown("before"),
            shown("after")
        );
    }
    out
}

/// One line per example: what it expects, what the enforcer said, where.
fn fixture_lines(report: &Value) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Fixtures {}: {} — {}",
        text(report, "rule"),
        text(report, "state"),
        text(report, "summary")
    );
    for example in list(&report["examples"]) {
        let expected = text(example, "expected").to_uppercase();
        let holds = example["holds"].as_bool().unwrap_or(false);
        let _ = writeln!(
            out,
            "  {} {expected} expected, {} actual{}: {}",
            if holds { "ok  " } else { "FAIL" },
            text(example, "actual"),
            example["location"]
                .as_str()
                .map(|location| format!(" at {location}"))
                .unwrap_or_default(),
            if holds {
                text(example, "reason")
            } else {
                text(example, "detail")
            }
        );
    }
    out
}

fn change(data: &Value) -> String {
    let mut out = String::new();
    if let Some(pending) = data.get("pending").filter(|pending| !pending.is_null()) {
        out.push_str(&pending_block(pending));
    }
    for change in list(&data["changes"]) {
        out.push_str(&entry_change(change));
    }
    for probed in list(&data["probes"]) {
        let _ = writeln!(
            out,
            "Probe {}: {}",
            text(probed, "record_id"),
            probed
                .pointer("/probe/summary")
                .and_then(Value::as_str)
                .unwrap_or_default()
        );
    }
    for report in list(&data["fixtures"]) {
        out.push_str(&fixture_lines(report));
    }
    for candidate in list(&data["needs_enforcer"]) {
        let _ = writeln!(
            out,
            "Needs an enforcer{}: {}{}",
            prose_location(candidate),
            candidate["prose"]
                .as_str()
                .or_else(|| candidate["statement"].as_str())
                .or_else(|| candidate["text"].as_str())
                .unwrap_or_default(),
            candidate["suggested_enforcer"]["command"]
                .as_str()
                .map(|command| format!(" (names `{command}`; not run)"))
                .unwrap_or_default()
        );
    }
    for covered in list(&data["already"]) {
        let _ = writeln!(
            out,
            "Already covered{} by {}: {}",
            prose_location(covered),
            text(covered, "record_id"),
            text(covered, "prose")
        );
    }
    out.push_str(&files_table(data));
    if let Some(command) = data["continue"].as_str() {
        let _ = writeln!(
            out,
            "{} more candidate(s); continue: {command}",
            data["remaining"].as_u64().unwrap_or_default()
        );
    }
    out.push_str(&superseded_lines(data));
    out
}

/// ` at path:line` or ` at path:line-end`, for a candidate that has a file.
fn prose_location(entry: &Value) -> String {
    let Some(file) = entry["file"].as_str() else {
        return String::new();
    };
    let line = entry["line"].as_u64().unwrap_or_default();
    match entry["end_line"].as_u64() {
        Some(end) if end > line => format!(" at {file}:{line}-{end}"),
        _ => format!(" at {file}:{line}"),
    }
}

/// The per-file summary of a prose compile, as `data.files` has it.
fn files_table(data: &Value) -> String {
    let files = list(&data["files"]);
    if files.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    let width = files
        .iter()
        .map(|file| text(file, "path").chars().count())
        .max()
        .unwrap_or(4)
        .max(4);
    let _ = writeln!(
        out,
        "{:<width$}  {:>7}  {:>10}  {:>7}  {:>14}  {:>14}  {:>15}",
        "File",
        "Bytes",
        "Candidates",
        "Drafted",
        "Not validated",
        "Needs enforcer",
        "Already covered"
    );
    let count = |file: &Value, field: &str| file[field].as_u64().unwrap_or_default();
    for file in files {
        let _ = writeln!(
            out,
            "{:<width$}  {:>7}  {:>10}  {:>7}  {:>14}  {:>14}  {:>15}{}",
            text(file, "path"),
            count(file, "bytes"),
            count(file, "candidates"),
            count(file, "drafted"),
            count(file, "not_validatable"),
            count(file, "needs_enforcer"),
            count(file, "already_covered"),
            file["skipped"]
                .as_str()
                .map(|why| format!("  skipped: {why}"))
                .unwrap_or_default()
        );
    }
    for pattern in list(&data["unmatched"]).iter().filter_map(Value::as_str) {
        let _ = writeln!(out, "{pattern} matches no tracked file");
    }
    out
}

/// What `wh change --accept` says the accepted rules make redundant.
fn superseded_lines(data: &Value) -> String {
    let mut out = String::new();
    for entry in list(&data["superseded"]) {
        let location = prose_location(entry);
        if entry["stale"].as_bool() == Some(true) {
            let _ = writeln!(
                out,
                "Superseded by {}, but the prose{location} has changed since; find it by its text: {}",
                text(entry, "rule"),
                text(entry, "prose")
            );
        } else {
            let _ = writeln!(
                out,
                "Superseded by {}{location}: {}",
                text(entry, "rule"),
                text(entry, "prose")
            );
        }
    }
    out
}

fn gate_line(gate: &Value) -> String {
    let state = match text(gate, "state") {
        "pass" => "PASS",
        "fail" if matches!(text(gate, "strength"), "must" | "tolerate") => "FAIL",
        "fail" => "WARN",
        _ => "UNKNOWN",
    };
    format!(
        "{state} {} ({}): {}",
        text(gate, "id"),
        text(gate, "strength"),
        text(gate, "summary")
    )
}

fn check(data: &Value) -> String {
    let mut out = String::new();
    if data["dry_run"].as_bool() == Some(true) {
        for gate in list(&data["gates"]) {
            let _ = writeln!(
                out,
                "Would run {} · {} · {}: {}",
                text(gate, "id"),
                text(gate, "strength"),
                text(gate, "mechanism"),
                text(gate, "command")
            );
        }
        for fixture in list(&data["fixtures"]) {
            let _ = writeln!(
                out,
                "Would run the fixtures of {}: {}",
                text(fixture, "id"),
                text(fixture, "command")
            );
        }
        return out;
    }
    if data["fixtures_only"].as_bool() == Some(true) {
        for gate in list(&data["gates"]) {
            let _ = writeln!(
                out,
                "{} {} ({})",
                text(gate, "proof"),
                text(gate, "id"),
                text(gate, "strength")
            );
            if text(gate, "proof") != "proven" {
                out.push_str(&fixture_lines(&gate["fixtures"]));
            }
        }
        return out;
    }
    for gate in list(&data["gates"]) {
        let _ = writeln!(out, "{}", gate_line(gate));
        for failure in list(&gate["failures"]).iter().take(10) {
            let _ = writeln!(
                out,
                "  {}: {}",
                failure["location"].as_str().unwrap_or("?"),
                text(failure, "message")
            );
        }
    }
    for gate in list(&data["fixtures"]["gates"]) {
        let _ = writeln!(
            out,
            "Fixtures {} {} ({})",
            text(gate, "proof"),
            text(gate, "id"),
            text(gate, "strength")
        );
        if text(gate, "proof") != "proven" {
            out.push_str(&fixture_lines(&gate["fixtures"]));
        }
    }
    for entry in list(&data["history"]) {
        for sample in list(&entry["samples"]).iter().take(10) {
            let _ = writeln!(
                out,
                "  {} [{}] ({} finding(s)) {}",
                text(sample, "commit"),
                text(sample, "outcome"),
                sample["findings"].as_u64().unwrap_or_default(),
                text(sample, "subject")
            );
        }
    }
    if let (Some(root), Some(run)) = (data["evidence_root"].as_str(), data["run_id"].as_str()) {
        let _ = writeln!(out, "Evidence: {root}/{run}");
    }
    for detail in finding_detail_lines(data) {
        let _ = writeln!(out, "{detail}");
    }
    out
}

/// Each finding in a check report, with what was observed, what the rule
/// expects, why, how to repair it and how to recheck the repair.
fn finding_detail_lines(data: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    let Some(results) = data.pointer("/report/results").and_then(Value::as_array) else {
        return lines;
    };
    for finding in results
        .iter()
        .filter_map(|result| result.get("findings").and_then(Value::as_array))
        .flatten()
        .take(20)
    {
        let file = finding.get("file").and_then(Value::as_str).unwrap_or("?");
        let line = finding.get("line").and_then(Value::as_u64).unwrap_or(0);
        let rule = finding
            .get("rule_id")
            .and_then(Value::as_str)
            .unwrap_or("unknown-rule");
        lines.push(format!("Finding: {file}:{line} [{rule}]"));
        for (label, field) in [
            ("Observed", "observed"),
            ("Expected", "expected"),
            ("Why", "rationale"),
            ("Repair", "repair_direction"),
            ("Recheck", "recheck_command"),
        ] {
            if let Some(value) = finding.get(field).and_then(Value::as_str) {
                lines.push(format!("{label}: {value}"));
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_prose_compile_shows_each_file_its_figures_and_the_continue_command() {
        let response = ServiceResponse {
            schema: crate::service::RESPONSE_SCHEMA.into(),
            schema_version: 1,
            request_id: "prose".into(),
            workflow: "change".into(),
            state: crate::service::ServiceState::NeedsInput,
            summary: "64 rule(s) found.".into(),
            required_snapshot: None,
            evidence: Vec::new(),
            blocking_questions: Vec::new(),
            permitted_actions: Vec::new(),
            data: serde_json::json!({
                "needs_enforcer": [{"file": "AGENTS.md", "line": 3, "end_line": 4, "prose": "Never push to main.",
                    "suggested_enforcer": {"kind": "validator", "command": "task land"}}],
                "already": [{"file": "REVIEW.md", "line": 9, "end_line": 9, "prose": "Scripts say why.", "record_id": "rule.why"}],
                "files": [
                    {"path": "AGENTS.md", "bytes": 9189, "candidates": 37, "drafted": 0, "not_validatable": 0, "needs_enforcer": 37, "already_covered": 0},
                    {"path": "docs/huge.md", "bytes": 400000, "candidates": 0, "drafted": 0, "not_validatable": 0, "needs_enforcer": 0, "already_covered": 0, "skipped": "is 400000 bytes"}
                ],
                "unmatched": ["nope/**"],
                "remaining": 18,
                "continue": "wh change --from-file AGENTS.md --start-at 65",
                "superseded": [{"rule": "rule.no-dbg", "file": "AGENTS.md", "line": 6, "end_line": 6, "prose": "No dbg!.", "stale": false}]
            }),
        };
        let rendered = render(&response);
        for expected in [
            "Needs an enforcer at AGENTS.md:3-4: Never push to main. (names `task land`; not run)",
            "Already covered at REVIEW.md:9 by rule.why: Scripts say why.",
            "AGENTS.md        9189          37        0               0              37                0",
            "skipped: is 400000 bytes",
            "nope/** matches no tracked file",
            "18 more candidate(s); continue: wh change --from-file AGENTS.md --start-at 65",
            "Superseded by rule.no-dbg at AGENTS.md:6: No dbg!.",
        ] {
            assert!(rendered.contains(expected), "missing {expected}:\n{rendered}");
        }
    }
    use serde_json::json;

    use super::*;
    use crate::service::{
        ChangeKind, ChangeRequest, CheckRequest, CommandService, DashRequest, ServiceRequest,
        ServiceState,
    };

    fn git(root: &std::path::Path, args: &[&str]) {
        assert!(std::process::Command::new("git")
            .args(args)
            .current_dir(root)
            .status()
            .expect("git")
            .success());
    }

    /// A repository with a served principle, an unserved one, a rule that
    /// serves none, a must rule whose example fails, and no gates.
    fn repository() -> tempfile::TempDir {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path();
        git(root, &["init", "--quiet"]);
        git(root, &["config", "user.name", "Owner"]);
        git(root, &["config", "user.email", "owner@example.test"]);
        git(root, &["config", "commit.gpgsign", "false"]);
        std::fs::create_dir_all(root.join("src")).expect("src");
        std::fs::write(root.join("src/lib.rs"), "pub fn f() {}\n").expect("source");
        let query = r#"((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))"#;
        let book = json!({
            "schema": "whetstone.rulebook.v1",
            "mission": {"statement": "Ship finished code."},
            "principles": [
                {"id": "principle.finish", "statement": "Finish the work.", "source": {"kind": "custom"}},
                {"id": "principle.small", "statement": "Keep changes small.", "source": {"kind": "custom"}}
            ],
            "rules": [
                {"id": "rule.no-dbg", "statement": "No dbg!.", "rationale": "Unfinished.", "strength": "must",
                 "enforcer": {"kind": "ast", "query": query, "language": "rust"},
                 "source": {"kind": "principle", "reference": "principle.finish"},
                 "examples": [
                     {"input": "fn f() { dbg!(1); }\n", "expected": "flag", "reason": "Left in.", "path": "src/lib.rs"},
                     {"input": "fn f() {}\n", "expected": "pass", "reason": "Clean.", "path": "src/lib.rs"}
                 ]},
                {"id": "rule.no-todo", "statement": "No todo!.", "rationale": "Unfinished.", "strength": "must",
                 "enforcer": {"kind": "ast", "query": query, "language": "rust"},
                 "source": {"kind": "owner"},
                 "examples": [
                     {"input": "fn f() { todo!(); }\n", "expected": "flag", "reason": "The query looks for dbg.", "path": "src/lib.rs"}
                 ]}
            ]
        });
        std::fs::create_dir_all(root.join("whetstone")).expect("dir");
        std::fs::write(
            root.join("whetstone/rulebook.json"),
            serde_json::to_string_pretty(&book).expect("JSON"),
        )
        .expect("rulebook");
        git(root, &["add", "-A"]);
        git(root, &["commit", "--quiet", "-m", "rulebook"]);
        temp
    }

    fn lines(rendered: &str) -> Vec<&str> {
        rendered.lines().map(str::trim_end).collect()
    }

    #[test]
    fn bare_wh_prints_the_map_from_the_same_projection_as_dash() {
        let temp = repository();
        let root = temp.path();
        let response = CommandService.execute(ServiceRequest::Orientation(root.to_path_buf()));
        let dash = CommandService.execute(ServiceRequest::Dash(DashRequest::basic(
            root.to_path_buf(),
            None,
        )));
        assert_eq!(
            response.data["current"], dash.data["current"],
            "bare wh and wh dash --json read one projection"
        );
        let rendered = render(&response);
        let shown = lines(&rendered);
        for expected in [
            "Purpose: Ship finished code.",
            "Principles",
            "  principle.finish  Finish the work.",
            "    rule.no-dbg  must · ast · proven  No dbg!.",
            "  principle.small  Keep changes small.",
            "Rules that serve no principle",
            "  ! rule.no-todo  must · ast · failing  No todo!.",
            "Health",
            "    fix: wh check --fixtures --rule rule.no-todo",
        ] {
            assert!(
                shown.contains(&expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
        assert!(
            rendered.contains("! no rule serves it (")
                && rendered.contains("--serves principle.small"),
            "{rendered}"
        );
        assert!(rendered.contains("! The pre-commit, pre-push and CI gates are not installed"));
        assert!(
            rendered.contains("x 1 must rule is not proven by its examples."),
            "{rendered}"
        );
        assert!(rendered.contains("Next: wh explain --for <paths> · wh explain <id> (or purpose)"));
        assert!(!rendered.contains("Pending"), "no drafts, no pending block");
    }

    #[test]
    fn bare_wh_without_a_rulebook_still_orients() {
        let temp = tempfile::tempdir().expect("temp");
        let response =
            CommandService.execute(ServiceRequest::Orientation(temp.path().to_path_buf()));
        assert_eq!(response.workflow, "orientation");
        assert!(response.data.get("current").is_none());
        let rendered = render(&response);
        assert!(
            rendered.contains("No rulebook here yet: wh init"),
            "{rendered}"
        );
        assert!(rendered.contains("wh check, wh explain"), "{rendered}");
    }

    #[test]
    fn a_change_shows_its_fields_its_fixtures_and_the_pending_drafts() {
        let temp = repository();
        let root = temp.path();
        let request = |definition: serde_json::Value, preview: bool| ChangeRequest {
            project_dir: root.to_path_buf(),
            kind: Some(ChangeKind::Rule),
            record_id: Some("rule.no-todo".into()),
            content: Some("No todo!.".into()),
            rationale: Some("Unfinished.".into()),
            definition: Some(Box::new(
                serde_json::from_value(definition).expect("definition"),
            )),
            serves: Some("principle.small".into()),
            preview,
            ..ChangeRequest::default()
        };
        let definition = json!({"type": "rule", "strength": "must",
        "enforcer": {"kind": "ast", "language": "rust", "query": "((macro_invocation macro: (identifier) @name) @match (#eq? @name \"todo\"))"},
        "examples": [
            {"input": "fn f() { todo!(); }\n", "expected": "flag", "reason": "Left in.", "path": "src/lib.rs"},
            {"input": "fn f() {}\n", "expected": "pass", "reason": "Clean.", "path": "src/lib.rs"}
        ]});
        let preview =
            CommandService.execute(ServiceRequest::Change(request(definition.clone(), true)));
        let rendered = render(&preview);
        let shown = lines(&rendered);
        assert_eq!(
            shown[0], "Whetstone · change · needs_decision",
            "{rendered}"
        );
        assert!(
            shown.contains(&"  changed rule rule.no-todo: No todo!."),
            "{rendered}"
        );
        assert!(
            rendered.contains("    enforcer: "),
            "the field-level diff: {rendered}"
        );
        assert!(
            shown.contains(&"  ok   FLAG expected, flag actual at src/lib.rs:1: Left in."),
            "{rendered}"
        );
        assert!(
            shown.contains(&"  ok   PASS expected, pass actual: Clean."),
            "{rendered}"
        );

        let written = CommandService.execute(ServiceRequest::Change(request(definition, false)));
        assert_eq!(written.state, ServiceState::Success, "{}", written.summary);
        // `wh change` alone, with a draft: the pending entries and links.
        let pending = CommandService.execute(ServiceRequest::Change(ChangeRequest {
            project_dir: root.to_path_buf(),
            ..ChangeRequest::default()
        }));
        assert_eq!(
            pending.state,
            ServiceState::NeedsDecision,
            "{}",
            pending.summary
        );
        let rendered = render(&pending);
        for expected in [
            "  changed rule rule.no-todo: No todo!.",
            "  + link rule.no-todo serves principle.small",
            "  Accepting commits: Change rule.no-todo in the rulebook",
            "  wh change --accept   ·   wh change --withdraw",
        ] {
            assert!(
                lines(&rendered).contains(&expected),
                "missing {expected:?} in:\n{rendered}"
            );
        }
    }

    #[test]
    fn a_dry_run_lists_each_rules_command_and_states_read_as_the_envelope_says() {
        let temp = repository();
        let root = temp.path();
        let response = CommandService.execute(ServiceRequest::Check(CheckRequest {
            project_dir: root.to_path_buf(),
            dry_run: true,
            ..CheckRequest::default()
        }));
        let rendered = render(&response);
        assert!(
            rendered.starts_with("Whetstone · check · needs_decision\n"),
            "{rendered}"
        );
        assert!(
            rendered.contains("Would run rule.no-dbg · must · AST query: ((macro_invocation"),
            "{rendered}"
        );
        assert!(!rendered.contains("NeedsDecision"));
        let fixtures = CommandService.execute(ServiceRequest::Check(CheckRequest {
            project_dir: root.to_path_buf(),
            fixtures: true,
            ..CheckRequest::default()
        }));
        let rendered = render(&fixtures);
        assert!(
            rendered.starts_with("Whetstone · check · violated\n"),
            "{rendered}"
        );
        assert!(
            lines(&rendered).contains(&"proven rule.no-dbg (must)"),
            "{rendered}"
        );
        assert!(
            rendered.contains("  FAIL FLAG expected, pass actual: The query matched nothing."),
            "{rendered}"
        );
        assert_eq!(
            rendered.matches("The query matched nothing.").count(),
            1,
            "each example's outcome is printed once: {rendered}"
        );
    }

    #[test]
    fn a_check_prints_each_gate_once() {
        let temp = repository();
        let response = CommandService.execute(ServiceRequest::Check(CheckRequest {
            project_dir: temp.path().to_path_buf(),
            ..CheckRequest::default()
        }));
        let rendered = render(&response);
        assert!(!response.summary.is_empty());
        assert_eq!(
            rendered.matches("rule.no-dbg (must)").count(),
            1,
            "{}\n---\n{rendered}",
            response.summary
        );
        assert!(!rendered.contains("gate:rule.no-dbg"), "{rendered}");
    }

    #[test]
    fn a_check_with_rubrics_in_scope_ends_with_the_judgement_line() {
        let mut response = ServiceResponse::new(
            "check".into(),
            "check",
            crate::service::ServiceState::Success,
            "Every applicable must rule holds.\n1 rule(s) need judgement by the host, which never passes or blocks here: rule.names (data.judgement holds each rubric).",
        );
        response.permitted_actions = vec![
            "handoff the verified result".into(),
            "wh explain --base main --format markdown".into(),
        ];
        response.data = serde_json::json!({"gates": [], "judgement": [{"id": "rule.names"}]});
        let rendered = render(&response);
        assert_eq!(
            rendered.lines().last(),
            Some("Judgement owed (not checked by wh): rule.names. Grade the change: wh explain --base main --format markdown"),
            "{rendered}"
        );
        assert_eq!(
            rendered.matches("wh explain --base main").count(),
            1,
            "{rendered}"
        );
        assert!(
            !rendered.contains("need judgement by the host"),
            "{rendered}"
        );
        response.data = serde_json::json!({"gates": []});
        response.permitted_actions.pop();
        assert!(!render(&response).contains("Judgement owed"));
    }

    #[test]
    fn explain_prints_its_text_with_the_proof_and_the_chain() {
        let temp = repository();
        let response =
            CommandService.execute(ServiceRequest::Explain(crate::service::ExplainRequest {
                project_dir: temp.path().to_path_buf(),
                request_id: None,
                history: None,
                target: "rule.no-dbg".into(),
                findings: None,
                paths: Vec::new(),
                base: None,
            }));
        let rendered = render(&response);
        assert!(
            rendered.starts_with("Rule rule.no-dbg · must"),
            "{rendered}"
        );
        assert!(rendered.contains("Proof: proven"), "{rendered}");
        assert!(rendered
            .contains("Chain: serves principle.finish, under the purpose: Ship finished code."));
    }
}
