//! Deterministic, lossless Markdown projection of `PageView` for `wh dash --format markdown`.
//!
//! Reads `PageView` directly so agents, PR comments, and CI summaries render the exact
//! Purpose -> Campaigns -> Categories -> Principles -> Rules & Validations -> Gaps -> Drafts -> Retired
//! cascade verbatim with zero paraphrasing or invented state.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::page::{CampaignView, PageView, PrincipleView, RuleView};
use crate::proof::ProofState;

/// Render the full rulebook hierarchy from `PageView` as deterministic Markdown.
///
/// When `detail` is false, renders a compact lossless hierarchy (including every rule's
/// enforcer/command or rubric scope + numbered criteria questions). When `detail` is true,
/// expands hard-rule examples and every soft rubric criterion's pass/flag examples.
pub fn render(view: &PageView, detail: bool) -> String {
    let mut out = String::new();

    render_header(&mut out, view);
    render_purpose(&mut out, view);
    render_campaigns(&mut out, view);
    render_hierarchy(&mut out, view, detail);
    render_health(&mut out, view);
    render_pending(&mut out, view);
    render_retired(&mut out, view);

    out
}

fn render_header(out: &mut String, view: &PageView) {
    let header = &view.header;
    let _ = writeln!(out, "# Whetstone Rulebook — {}", header.project);
    let mut meta = Vec::new();
    if let Some(branch) = &header.branch {
        meta.push(format!("Branch: `{branch}`"));
    }
    let revision = header.revision.as_deref().map_or_else(
        || "uncommitted".to_string(),
        |rev| format!("`{}`", &rev[..rev.len().min(12)]),
    );
    meta.push(format!("Revision: {revision}"));
    meta.push(header.summary.clone());
    if view.principle_coverage.require_served {
        meta.push("Strict chain: `require_served = true`".to_string());
    }
    let issues = view.health.items.len();
    let drafts = view.pending.as_ref().map_or(0, |p| p.count);
    meta.push(format!(
        "{issues} {}, {drafts} {}",
        if issues == 1 { "issue" } else { "issues" },
        if drafts == 1 { "draft" } else { "drafts" }
    ));
    let _ = writeln!(out, "{}", meta.join(" · "));
    if !header.upkeep.is_empty() {
        let _ = writeln!(out, "\n{}", header.upkeep.join(" · "));
    }
}

fn render_purpose(out: &mut String, view: &PageView) {
    let _ = writeln!(out, "\n## Purpose");
    match view.purpose.as_ref().or(view.mission.as_ref()) {
        Some(purpose) => {
            let badge = lifecycle_badge(purpose.lifecycle);
            let _ = writeln!(out, "{}{badge}", purpose.statement);
            if let Some(rationale) = purpose
                .rationale
                .as_deref()
                .filter(|r| !r.trim().is_empty())
            {
                let _ = writeln!(out, "\n> Why: {rationale}");
            }
        }
        None => {
            let _ = writeln!(
                out,
                "_No purpose recorded yet._ Fix: `wh change --kind purpose --content \"<purpose>\"`"
            );
        }
    }
}

fn render_campaigns(out: &mut String, view: &PageView) {
    if view.campaigns.is_empty() {
        return;
    }
    let _ = writeln!(out, "\n## Campaigns");
    for campaign in &view.campaigns {
        render_campaign(out, campaign);
    }
}

fn render_campaign(out: &mut String, campaign: &CampaignView) {
    let badge = lifecycle_badge(campaign.lifecycle);
    let status = if campaign.idle {
        format!(
            "`{}` · **Idle (gap: nothing serves or measures it)**",
            campaign.status
        )
    } else {
        format!("`{}`", campaign.status)
    };
    let _ = writeln!(
        out,
        "- **`{}`** ({status}){badge} — {}",
        campaign.id, campaign.statement
    );
    if !campaign.why.trim().is_empty() {
        let _ = writeln!(out, "  - Why: {}", campaign.why);
    }
    if !campaign.measures.is_empty() {
        let formatted = campaign
            .measures
            .iter()
            .map(|m| {
                let current = m
                    .count
                    .map_or_else(|| "no count".to_string(), |c| c.to_string());
                let state = match m.met {
                    Some(true) => " (met)",
                    Some(false) => " (open)",
                    None => "",
                };
                format!("`{}`: {current} -> {}{state}", m.rule, m.target)
            })
            .collect::<Vec<_>>()
            .join("; ");
        let _ = writeln!(out, "  - Measures: {formatted}");
    }
    if !campaign.principles.is_empty() || !campaign.rules.is_empty() {
        let mut serving = Vec::new();
        if !campaign.principles.is_empty() {
            let list = campaign
                .principles
                .iter()
                .map(|id| format!("`{id}`"))
                .collect::<Vec<_>>()
                .join(", ");
            serving.push(format!("principles: {list}"));
        }
        if !campaign.rules.is_empty() {
            let list = campaign
                .rules
                .iter()
                .map(|id| format!("`{id}`"))
                .collect::<Vec<_>>()
                .join(", ");
            serving.push(format!("rules: {list}"));
        }
        let _ = writeln!(out, "  - Served by: {}", serving.join("; "));
    }
}

fn render_hierarchy(out: &mut String, view: &PageView, detail: bool) {
    let all_rules: Vec<&RuleView> = view
        .groups
        .iter()
        .flat_map(|group| group.rules.iter())
        .collect();
    let rules_by_id: BTreeMap<&str, &RuleView> = all_rules
        .iter()
        .map(|rule| (rule.id.as_str(), *rule))
        .collect();
    let principles_by_id: BTreeMap<&str, &PrincipleView> =
        view.principles.iter().map(|p| (p.id.as_str(), p)).collect();

    if !view.categories.is_empty() {
        let _ = writeln!(out, "\n## Categories & Principles");
        let mut categorized_ids = std::collections::BTreeSet::new();
        for category in &view.categories {
            let owners = if category.owners.is_empty() {
                String::new()
            } else {
                format!(" ({})", category.owners.join(", "))
            };
            let _ = writeln!(out, "\n### Category: `{}`{owners}", category.id);
            if let Some(stmt) = category
                .statement
                .as_deref()
                .filter(|s| !s.trim().is_empty())
            {
                let _ = writeln!(out, "{stmt}");
            }
            if category.principles.is_empty() {
                let _ = writeln!(out, "- _No principles in this category._");
            } else {
                for pid in &category.principles {
                    categorized_ids.insert(pid.as_str());
                    if let Some(principle) = principles_by_id.get(pid.as_str()) {
                        render_principle(out, principle, &rules_by_id, detail);
                    }
                }
            }
        }
        let uncategorized: Vec<&PrincipleView> = view
            .principles
            .iter()
            .filter(|p| !categorized_ids.contains(p.id.as_str()))
            .collect();
        if !uncategorized.is_empty() {
            let _ = writeln!(out, "\n### Uncategorized Principles");
            for principle in uncategorized {
                render_principle(out, principle, &rules_by_id, detail);
            }
        }
    } else if !view.principles.is_empty() {
        let _ = writeln!(out, "\n## Principles (Uncategorized)");
        for principle in &view.principles {
            render_principle(out, principle, &rules_by_id, detail);
        }
    }

    let unlinked: Vec<&RuleView> = all_rules
        .into_iter()
        .filter(|rule| rule.serves.is_none())
        .collect();
    if !unlinked.is_empty() {
        if view.principles.is_empty() {
            let _ = writeln!(out, "\n## Rules");
        } else {
            let _ = writeln!(out, "\n## Unlinked Rules (Gap — serves no principle)");
        }
        for rule in unlinked {
            render_rule(out, rule, detail);
        }
    } else if view.principles.is_empty() && view.categories.is_empty() {
        let _ = writeln!(out, "\n## Rules");
        let _ = writeln!(out, "_No principles or rules recorded yet._");
    }
}

fn render_principle(
    out: &mut String,
    principle: &PrincipleView,
    rules_by_id: &BTreeMap<&str, &RuleView>,
    detail: bool,
) {
    let badge = lifecycle_badge(principle.lifecycle);
    let mut tags = Vec::new();
    if let Some(campaign) = &principle.campaign {
        tags.push(format!("campaign: `{campaign}`"));
    }
    if !principle.source.trim().is_empty() {
        tags.push(principle.source.clone());
    }
    let tag_suffix = if tags.is_empty() {
        String::new()
    } else {
        format!(" _({})_", tags.join(" · "))
    };
    let _ = writeln!(
        out,
        "\n#### `{}`{badge}{tag_suffix}\n{}",
        principle.id, principle.statement
    );
    if let Some(rationale) = principle
        .rationale
        .as_deref()
        .filter(|r| !r.trim().is_empty())
    {
        let _ = writeln!(out, "- Why: {rationale}");
    }
    for yielded in &principle.yields_to {
        let _ = writeln!(
            out,
            "- Yields to `{}`: {}",
            yielded.principle, yielded.reason
        );
    }
    if principle.served_by.is_empty() {
        let _ = writeln!(
            out,
            "- **Gap:** No rule serves this principle ({}). Fix: `wh change --kind rule --record-id <rule-id> ... --serves {}`",
            principle.hint, principle.id
        );
    } else {
        for rule_id in &principle.served_by {
            if let Some(rule) = rules_by_id.get(rule_id.as_str()) {
                render_rule(out, rule, detail);
            }
        }
    }
}

fn render_rule(out: &mut String, rule: &RuleView, detail: bool) {
    let badge = lifecycle_badge(rule.lifecycle);
    let strength = match rule.tolerated {
        Some(count) => format!("`{} {count}`", rule.strength),
        None => format!("`{}`", rule.strength),
    };
    let validation = if rule.validation == "soft" {
        "soft rubric".to_string()
    } else {
        format!("hard check: `{}`", rule.check.kind)
    };
    let (proof_label, proof_detail) = match &rule.proof {
        Some(report) => {
            let state = report.state.label();
            let extra = if report.state == ProofState::JudgedByHost {
                String::new()
            } else if !rule.examples.is_empty() {
                let pass = rule
                    .examples
                    .iter()
                    .filter(|e| e["expected"].as_str() == Some("pass"))
                    .count();
                let flag = rule
                    .examples
                    .iter()
                    .filter(|e| e["expected"].as_str() == Some("flag"))
                    .count();
                format!(
                    " ({} examples: {flag} flag, {pass} pass)",
                    rule.examples.len()
                )
            } else {
                " (0 examples)".to_string()
            };
            (format!("`{state}`{extra}"), Some(report))
        }
        None => ("`not_run`".to_string(), None),
    };

    let _ = writeln!(
        out,
        "- **`{}`** [{strength} · {validation} · proof: {proof_label}]{badge} — {}",
        rule.id, rule.statement
    );
    if !rule.rationale.trim().is_empty() {
        let _ = writeln!(out, "  - Rationale: {}", rule.rationale);
    }

    let stages = if rule.validation == "soft" {
        "host-judged (never blocks mechanical gates)".to_string()
    } else {
        rule.stages
            .iter()
            .map(|s| format!("{}: {}", s.label, if s.runs { "yes" } else { "no" }))
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let paths = if rule.paths.is_empty() {
        "all files".to_string()
    } else {
        rule.paths
            .iter()
            .map(|p| format!("`{p}`"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let exclude = if rule.exclude.is_empty() {
        "none".to_string()
    } else {
        rule.exclude
            .iter()
            .map(|glob| {
                match rule
                    .exclusion_reasons
                    .iter()
                    .find(|entry| entry.glob == *glob)
                {
                    Some(entry) => format!("`{glob}`{}", &entry.line()[glob.len()..]),
                    None => format!("`{glob}`"),
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut scope_parts = vec![format!("Paths: {paths}"), format!("Exclude: {exclude}")];
    if rule.mode != "tree" {
        scope_parts.push(format!("Mode: `{}`", rule.mode));
    }
    if let Some(batch) = rule.batch {
        scope_parts.push(format!("Batch: `{batch}`"));
    }
    if let Some(campaign) = &rule.campaign {
        scope_parts.push(format!("Campaign: `{campaign}`"));
    }
    if rule.validation != "soft" {
        let flagged = &rule.when_flagged;
        let tag = |from: crate::domain::Origin| match from {
            crate::domain::Origin::Rule => "",
            crate::domain::Origin::Defaults => " (default)",
            crate::domain::Origin::BuiltIn => " (built-in)",
        };
        if rule.strength != "must" {
            scope_parts.push(format!(
                "When flagged: agents may `{}`{} · Edit budget: `{}`{} · Priority: P{}{}",
                flagged.agents_may,
                tag(flagged.from.agents_may),
                flagged.edit_budget,
                tag(flagged.from.edit_budget),
                flagged.priority,
                tag(flagged.from.priority),
            ));
        } else if flagged.edit_budget != crate::domain::EditBudget::default().label() {
            scope_parts.push(format!(
                "When flagged: edit budget `{}`{}",
                flagged.edit_budget,
                tag(flagged.from.edit_budget)
            ));
        }
        if !flagged.unsure.is_empty() {
            scope_parts.push(format!("Unsure: {} clause(s)", flagged.unsure.len()));
        }
    } else if let Some(count) = rule.files_in_scope {
        let note = if count == 0 {
            "Matched: `0` files (scope rot)".to_string()
        } else {
            format!(
                "Matched: `{count}` file{}",
                if count == 1 { "" } else { "s" }
            )
        };
        scope_parts.push(note);
    }
    let _ = writeln!(out, "  - Gates: {stages}");
    let _ = writeln!(out, "  - Scope: {}", scope_parts.join(" · "));
    if !rule.when_flagged.unsure.is_empty() {
        for unsure in &rule.when_flagged.unsure {
            let target = if !unsure.paths.is_empty() {
                unsure.paths.join(", ")
            } else if let Some(pattern) = &unsure.matching {
                format!("/{pattern}/")
            } else {
                "flagged lines".into()
            };
            let _ = writeln!(out, "  - Unsure (`{target}`): {}", unsure.reason);
        }
    }
    if let Some(allowance) = &rule.proof_allowance {
        let _ = writeln!(out, "  - {}", allowance.line());
    }
    if let Some(review) = &rule.review {
        let _ = writeln!(out, "  - {}", review.line());
    }
    if let Some(line) = super::decisions::expired_line(&rule.expired_exclusions) {
        let _ = writeln!(out, "  - {line}");
    }
    if let Some(trajectory) = &rule.trajectory {
        let _ = writeln!(out, "  - Trajectory: {}", trajectory.summary_line());
    }

    if let Some(rubric) = &rule.rubric {
        let _ = writeln!(
            out,
            "  - Rubric scope: {} ({})",
            rubric.scope,
            crate::retire::counted(rubric.criteria.len(), "criterion", "criteria")
        );
        for (idx, criterion) in rubric.criteria.iter().enumerate() {
            let unsure = criterion
                .unsure
                .as_deref()
                .filter(|u| !u.trim().is_empty())
                .map(|u| format!(" _[unsure: {u}]_"))
                .unwrap_or_default();
            let _ = writeln!(out, "    {}. {}{unsure}", idx + 1, criterion.question);
            if detail {
                for ex in &criterion.examples {
                    let path = ex
                        .path
                        .as_deref()
                        .map(|p| format!(" ({p})"))
                        .unwrap_or_default();
                    let _ = writeln!(
                        out,
                        "       - `{}`{path}: `{}` — {}",
                        ex.expected,
                        compact_inline(&ex.input),
                        ex.reason
                    );
                }
            }
        }
    } else {
        let lang = rule
            .check
            .language
            .as_deref()
            .map(|l| format!(" [{l}]"))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "  - Check ({}{lang}): `{}`",
            rule.check.label,
            compact_inline(&rule.check.command)
        );
        let show_examples = detail || proof_detail.is_some_and(|p| p.state == ProofState::Failing);
        if show_examples && !rule.examples.is_empty() {
            let _ = writeln!(out, "  - Examples:");
            for (idx, ex) in rule.examples.iter().enumerate() {
                let expected = ex["expected"].as_str().unwrap_or("?");
                let input = ex["input"].as_str().unwrap_or("");
                let reason = ex["reason"].as_str().unwrap_or("");
                let path = ex["path"]
                    .as_str()
                    .map(|p| format!(" ({p})"))
                    .or_else(|| ex["fixture"].as_str().map(|f| format!(" (fixture: {f})")))
                    .unwrap_or_default();
                let verdict_note = proof_detail
                    .and_then(|p| p.examples.iter().find(|r| r.index == idx))
                    .map(|r| {
                        if r.holds {
                            " [held]".to_string()
                        } else {
                            format!(" [FAILED: actual `{}`]", r.actual.label())
                        }
                    })
                    .unwrap_or_default();
                let _ = writeln!(
                    out,
                    "    - `{expected}`{path}{verdict_note}: `{}` — {reason}",
                    compact_inline(input)
                );
            }
        }
    }
}

fn render_health(out: &mut String, view: &PageView) {
    let _ = writeln!(out, "\n## Health & Coverage Gaps");
    if view.health.items.is_empty() {
        let line = view
            .health
            .healthy
            .as_deref()
            .unwrap_or("No health issues or coverage gaps.");
        let _ = writeln!(out, "- ✓ {line}");
        return;
    }
    for item in &view.health.items {
        let mark = if item.tone == "fail" { "✗" } else { "⚠" };
        let _ = writeln!(out, "- {mark} **[{}]** {}", item.kind, item.text);
        for detail in &item.detail {
            let _ = writeln!(out, "  - {detail}");
        }
        if let Some(fix) = &item.fix {
            let _ = writeln!(out, "  - Fix: `{fix}`");
        }
    }
}

fn render_pending(out: &mut String, view: &PageView) {
    let Some(pending) = &view.pending else {
        return;
    };
    let _ = writeln!(out, "\n## Pending Drafts ({})", pending.count);
    let _ = writeln!(out, "{}", pending.summary);
    for change in &pending.changes {
        let title = if change.title.is_empty() {
            String::new()
        } else {
            format!(" — {}", change.title)
        };
        let _ = writeln!(
            out,
            "- **{}** `{}` ({}){title}",
            change.action, change.id, change.kind
        );
        if let Some(reason) = &change.reason {
            let _ = writeln!(out, "  - Reason: {reason}");
        }
        for field in &change.fields {
            let before = field.before.as_deref().unwrap_or("(none)");
            let after = field.after.as_deref().unwrap_or("(none)");
            let _ = writeln!(out, "  - `{}`: `{}` -> `{}`", field.field, before, after);
        }
    }
    for link in &pending.links.added {
        let _ = writeln!(
            out,
            "- `+ link`: `{}` serves `{}`",
            link.rule, link.principle
        );
    }
    for link in &pending.links.removed {
        let _ = writeln!(
            out,
            "- `- link`: `{}` no longer serves `{}`",
            link.rule, link.principle
        );
    }
    for reaim in &pending.links.reaimed {
        let _ = writeln!(
            out,
            "- `~ link`: `{}` serves `{}` instead of `{}`",
            reaim.rule, reaim.to, reaim.from
        );
    }
    for id in &pending.links.unserved {
        let _ = writeln!(out, "- ⚠ Gap opened: `{id}` would have no rule serving it");
    }
    for id in &pending.links.unlinked {
        let _ = writeln!(out, "- ⚠ Gap opened: `{id}` would serve no principle");
    }
    let _ = writeln!(
        out,
        "\nAccepting commits: `{}`\n- Accept: `wh change --accept`\n- Withdraw: `wh change --withdraw`",
        pending.message.subject
    );
}

fn render_retired(out: &mut String, view: &PageView) {
    if view.retired.is_empty() {
        return;
    }
    let _ = writeln!(out, "\n## Retired ({})", view.retired.len());
    for entry in &view.retired {
        let when = entry
            .retired_in
            .as_ref()
            .map(|c| format!(" _({} · {})_", &c.commit[..c.commit.len().min(12)], c.at))
            .unwrap_or_default();
        let _ = writeln!(out, "- **`{}`**{when}: {}", entry.id, entry.reason);
    }
}

fn lifecycle_badge(lifecycle: &str) -> &'static str {
    match lifecycle {
        "new" => " _(draft: new)_",
        "changed" => " _(draft: changed)_",
        _ => "",
    }
}

fn compact_inline(text: &str) -> String {
    text.replace('\n', " ↵ ").replace('`', "'")
}
