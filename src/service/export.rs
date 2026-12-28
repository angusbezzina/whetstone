//! `wh dash --export <dir>`: the accepted rulebook as one standalone static
//! HTML page that opens from disk or GitHub Pages, so contributors and
//! reviewers without Whetstone installed can trace the full cascade —
//! purpose, campaigns, categories/owners, principles, rules (hard checks and
//! soft rubrics), retired entries and changelog. Zero JavaScript, zero
//! third-party requests, WCAG AA contrast in light and dark mode.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use serde_json::json;

use crate::domain::{Enforcer, ExampleVerdict, PrincipleSource, Strength};
use crate::layout::ProjectLayout;
use crate::rulebook::{RuleEntry, Rulebook, RULEBOOK_PATH};

use super::change::committed;
use super::{
    project_error, project_label, rulebook_log, unknown_response, utc_now, RulebookCommit,
    ServiceResponse, ServiceState,
};

pub const PAGE: &str = "index.html";

pub(crate) fn export(
    project_dir: &Path,
    request_id: Option<String>,
    dir: &Path,
) -> ServiceResponse {
    let request_id = request_id.unwrap_or_else(|| "dash-export".into());
    let layout = match ProjectLayout::resolve(project_dir) {
        Ok(layout) => layout,
        Err(error) => return project_error("dash", Some(request_id), error),
    };
    let root = layout.project_root();
    let book = match committed(root) {
        Some(Ok(book)) => Some(book),
        Some(Err(error)) => {
            return unknown_response(
                "dash",
                request_id,
                format!("The committed rulebook cannot be read: {error}"),
            )
        }
        None => None,
    };
    let log = match rulebook_log(root) {
        Ok(log) => log,
        Err(error) => return unknown_response("dash", request_id, error),
    };
    let scopes = book.as_ref().map(|book| {
        let files = crate::gates::FileSet::repository(root)
            .unwrap_or_default()
            .retain(|path| !crate::wire::is_generated(path));
        book.rules
            .iter()
            .map(|entry| {
                (
                    entry.id.as_str().to_string(),
                    crate::coverage::files_in_scope_in_fileset(&entry.rule, &files),
                )
            })
            .collect::<BTreeMap<_, _>>()
    });
    let (html, counts) = render(book.as_ref(), &project_label(root), &log, scopes.as_ref());
    let target = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        project_dir.join(dir)
    };
    let written =
        std::fs::create_dir_all(&target).and_then(|()| std::fs::write(target.join(PAGE), &html));
    if let Err(error) = written {
        return unknown_response(
            "dash",
            request_id,
            format!(
                "{} could not be written: {error}",
                target.join(PAGE).display()
            ),
        );
    }
    let mut response = ServiceResponse::new(
        request_id,
        "dash",
        ServiceState::Success,
        format!(
            "The accepted rulebook ({} rule(s), {} principle(s), {} changelog entr{}) was written to {}; it opens from disk and needs no server.",
            counts["rules"],
            counts["principles"],
            counts["changelog"],
            if counts["changelog"] == 1 { "y" } else { "ies" },
            target.join(PAGE).display()
        ),
    );
    response.data = json!({
        "path": target.join(PAGE).display().to_string(),
        "counts": counts,
        "read_only": true,
    });
    response
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Standards-Sheet zero-JS CSS: square corners, 1px hairlines, WCAG AA
/// contrast in light (#c2410c on #fff = 5.18:1) and dark (#ef7d4e on
/// #0b0c0f = 7.18:1), clean down to 320px with zero horizontal overflow.
const STYLE: &str = "\
:root{color-scheme:light dark;--desk:#e9e6df;--sheet:#ffffff;--fg:#0a0a0a;--ink2:#47443f;--ink3:#5c5850;--line:#c9c4ba;--frame:#0a0a0a;--card:#f6f4ef;--accent:#c2410c}\
@media (prefers-color-scheme:dark){:root{--desk:#050506;--sheet:#0b0c0f;--fg:#ece8df;--ink2:#bdb7ac;--ink3:#9e988c;--line:#343741;--frame:#8d877c;--card:#121419;--accent:#ef7d4e}}\
*{box-sizing:border-box}body{margin:0;background:var(--desk);color:var(--fg);font:16px/1.55 Georgia,'Iowan Old Style',serif;font-variant-numeric:lining-nums tabular-nums}\
main{max-width:60rem;margin:1.5rem auto;background:var(--sheet);border:1px solid var(--frame);padding:2rem clamp(1rem,3vw,2.5rem) 3rem}\
header{border-bottom:1px solid var(--frame);padding-bottom:1rem;margin-bottom:2rem}\
.eyebrow{font:600 .72rem/1.2 ui-sans-serif,system-ui,sans-serif;letter-spacing:.12em;text-transform:uppercase;color:var(--ink3)}\
header h1{margin:.35rem 0 0;font:600 1.45rem/1.25 ui-sans-serif,system-ui,sans-serif;letter-spacing:.03em;text-transform:uppercase}\
header p{margin:.35rem 0 0;color:var(--ink2);font-size:.93rem}\
section{margin-top:2.2rem}h2{margin:0 0 .9rem;font:600 .9rem/1 ui-sans-serif,system-ui,sans-serif;letter-spacing:.1em;text-transform:uppercase;border-bottom:1px solid var(--frame);padding-bottom:.4rem}\
.purpose{font-size:1.35rem;line-height:1.35;margin:.4rem 0}.why{color:var(--ink2);margin:.3rem 0 0}\
.campaigns{list-style:none;padding:0;margin:0;border-top:1px solid var(--line)}\
.campaigns li{padding:.65rem 0;border-bottom:1px solid var(--line)}\
.measure{font:500 .8rem/1.4 ui-monospace,SFMono-Regular,Menlo,monospace;color:var(--accent);margin-left:.5rem}\
.principle{border-top:1px solid var(--line);padding:1rem 0}\
.principle:first-of-type{border-top:0;padding-top:0}\
.principle h3{margin:0;font-size:1.12rem;line-height:1.35;font-weight:600}\
.meta{font:500 .75rem/1.4 ui-sans-serif,system-ui,sans-serif;letter-spacing:.06em;text-transform:uppercase;color:var(--ink3);margin:.25rem 0 .45rem;display:flex;flex-wrap:wrap;gap:.4rem .8rem}\
.yields{margin:.35rem 0 .6rem;padding-left:.8rem;border-left:2px solid var(--line);color:var(--ink2);font-size:.92rem}\
.rules{margin:.6rem 0 0 0;padding-left:1rem;border-left:1px solid var(--frame)}\
article.rule{padding:.75rem 0;border-bottom:1px solid var(--line)}\
article.rule:last-child{border-bottom:0}\
article.rule h4{margin:0 0 .35rem;font-size:1rem;font-weight:600;line-height:1.35}\
.badges{display:flex;flex-wrap:wrap;gap:.35rem;margin-bottom:.45rem}\
.badge{font:600 .68rem/1.2 ui-sans-serif,system-ui,sans-serif;letter-spacing:.08em;text-transform:uppercase;border:1px solid var(--line);padding:.14rem .4rem;color:var(--ink2)}\
.badge.must{border-color:var(--accent);color:var(--accent)}\
.badge.tolerate{border-color:var(--frame);color:var(--fg)}\
.badge.soft{border-style:dashed}\
dl{display:grid;grid-template-columns:7.5rem minmax(0,1fr);gap:.25rem .9rem;margin:.35rem 0 0;font-size:.92rem}\
dt{font:500 .7rem/1.6 ui-sans-serif,system-ui,sans-serif;letter-spacing:.09em;text-transform:uppercase;color:var(--ink3)}\
dd{margin:0;overflow-wrap:anywhere}\
code{font:.84em ui-monospace,SFMono-Regular,Menlo,monospace;background:var(--card);border:1px solid var(--line);padding:.04rem .28rem;overflow-wrap:anywhere}\
details{margin-top:.5rem}summary{cursor:pointer;font:500 .75rem/1.4 ui-sans-serif,system-ui,sans-serif;letter-spacing:.08em;text-transform:uppercase;color:var(--ink2)}\
ol.criteria{margin:.45rem 0 0;padding-left:1.25rem;font-size:.92rem}ol.criteria li{margin:.45rem 0}\
.ex{display:block;margin:.2rem 0;font-size:.86rem;color:var(--ink2)}\
.ex-flag{color:var(--accent);font-weight:600;text-transform:uppercase;font:600 .68rem/1 ui-sans-serif,sans-serif;letter-spacing:.06em}\
.ex-pass{color:var(--ink3);font-weight:600;text-transform:uppercase;font:600 .68rem/1 ui-sans-serif,sans-serif;letter-spacing:.06em}\
ul.retired,ol.changelog{list-style:none;padding:0;margin:0}\
ul.retired li,ol.changelog li{padding:.55rem 0;border-bottom:1px solid var(--line);font-size:.93rem}\
.del{text-decoration:line-through;text-decoration-color:var(--accent);color:var(--ink3)}\
ol.changelog time{color:var(--ink3);margin-right:.6rem;font-size:.86rem}\
ol.changelog p{margin:.15rem 0 0;color:var(--ink2);font-size:.88rem}\
.author{font-size:.82rem;color:var(--accent);margin-left:.45rem}\
footer{margin-top:2.5rem;padding-top:1rem;border-top:1px solid var(--line);color:var(--ink3);font-size:.86rem}\
@media (max-width:38rem){main{margin:0;border-left:0;border-right:0}dl{grid-template-columns:1fr}dt{margin-top:.35rem}.rules{padding-left:.65rem}}";

fn render_rule(
    out: &mut String,
    entry: &RuleEntry,
    flagged: crate::domain::Resolved,
    files_in_scope: Option<usize>,
) {
    let rule = &entry.rule;
    let strength = rule.strength.label();
    let gate_label = match rule.strength {
        Strength::Must => "Must · blocks gate".to_string(),
        Strength::Tolerate => format!("Tolerate ≤ {} · blocks rises", rule.tolerated.unwrap_or(0)),
        Strength::Should => "Should · reports".to_string(),
    };
    let is_soft = rule.enforcer.is_rubric();
    let (mechanism, command) = crate::gates::mechanism_label(rule);
    let validation_badge = if is_soft {
        "Soft rubric · judged by host".to_string()
    } else {
        format!("Hard check · {}", rule.enforcer.kind())
    };
    let _ = write!(
        out,
        "<article class=\"rule {strength}\" id=\"{}\"><h4>{}</h4><div class=badges><span class=\"badge {strength}\">{}</span><span class=\"badge {}\">{}</span></div><dl><dt>Why</dt><dd>{}</dd>",
        escape(entry.id.as_str()),
        escape(&rule.statement),
        escape(&gate_label),
        if is_soft { "soft" } else { "hard" },
        escape(&validation_badge),
        escape(&rule.rationale),
    );
    match &rule.enforcer {
        Enforcer::Rubric {
            scope, criteria, ..
        } => {
            let _ = write!(
                out,
                "<dt>Judges</dt><dd>{} ({})</dd>",
                escape(scope),
                crate::retire::counted(criteria.len(), "criterion", "criteria")
            );
        }
        _ => {
            let _ = write!(
                out,
                "<dt>Enforcer</dt><dd>{} <code>{}</code></dd>",
                escape(&mechanism),
                escape(&command)
            );
        }
    }
    let covers = if rule.paths.is_empty() {
        "every file".to_string()
    } else {
        rule.paths
            .iter()
            .map(|path| format!("<code>{}</code>", escape(path)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let excludes = rule.exclusions();
    let exclude_note = if excludes.is_empty() {
        String::new()
    } else {
        format!(
            " (except {})",
            excludes
                .iter()
                .map(|path| format!("<code>{}</code>", escape(path)))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let matched_note = match files_in_scope {
        Some(0) => " · <strong>0 files in scope (scope rot)</strong>".to_string(),
        Some(1) => " · 1 file in scope".to_string(),
        Some(n) => format!(" · {n} files in scope"),
        None => String::new(),
    };
    let _ = write!(
        out,
        "<dt>Covers</dt><dd>{covers}{exclude_note}{matched_note}</dd>"
    );
    if is_soft {
        let _ = write!(
            out,
            "<dt>Pre-land</dt><dd>Host-judged on matching diffs (<code>wh explain --base</code> / <code>wh check --json</code>; never blocks gates)</dd>"
        );
    } else {
        let inherited = |from: crate::domain::Origin| {
            if from.is_own() {
                ""
            } else {
                " (default)"
            }
        };
        let batch = rule
            .when_flagged
            .batch
            .map(|batch| format!(", batch <code>{}</code>", escape(batch.label())))
            .unwrap_or_default();
        let _ = write!(
            out,
            "<dt>When flagged</dt><dd>agents may {}{}, edit budget <code>{}</code>{}, priority {}{}{batch}</dd>",
            escape(&flagged.agents_may.label().replace('_', " ")),
            inherited(flagged.from.agents_may),
            escape(flagged.edit_budget.label()),
            inherited(flagged.from.edit_budget),
            flagged.priority,
            inherited(flagged.from.priority),
        );
        if !rule.when_flagged.unsure.is_empty() {
            let clauses = rule
                .when_flagged
                .unsure
                .iter()
                .map(|unsure| {
                    let target = if !unsure.paths.is_empty() {
                        unsure.paths.join(", ")
                    } else if let Some(pattern) = &unsure.matching {
                        format!("/{pattern}/")
                    } else {
                        "flagged lines".into()
                    };
                    format!(
                        "<code>{}</code> — {}",
                        escape(&target),
                        escape(&unsure.reason)
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            let _ = write!(out, "<dt>Unsure</dt><dd>{clauses}</dd>");
        }
    }
    let _ = write!(
        out,
        "<dt>Rule</dt><dd><code>{}</code></dd></dl>",
        escape(entry.id.as_str()),
    );
    if let Enforcer::Rubric { criteria, .. } = &rule.enforcer {
        let _ = write!(
            out,
            "<details open><summary>Rubric criteria ({})</summary><ol class=criteria>",
            criteria.len()
        );
        for criterion in criteria {
            let _ = write!(out, "<li><strong>{}</strong>", escape(&criterion.question));
            for example in &criterion.examples {
                let (cls, label) = match example.expected {
                    ExampleVerdict::Flag => ("ex-flag", "flag"),
                    ExampleVerdict::Pass => ("ex-pass", "pass"),
                };
                let _ = write!(
                    out,
                    "<span class=ex><span class={cls}>{label}</span> <code>{}</code> — {}</span>",
                    escape(example.input.lines().next().unwrap_or_default().trim()),
                    escape(&example.reason),
                );
            }
            if let Some(unsure) = &criterion.unsure {
                let _ = write!(
                    out,
                    "<span class=ex><span class=ex-pass>unsure</span> {}</span>",
                    escape(unsure)
                );
            }
            let _ = write!(out, "</li>");
        }
        let _ = write!(out, "</ol></details>");
    }
    let _ = write!(out, "</article>");
}

/// The page, and how many rules, principles and changelog entries it holds.
pub fn render(
    book: Option<&Rulebook>,
    project: &str,
    log: &[RulebookCommit],
    scopes: Option<&BTreeMap<String, usize>>,
) -> (String, serde_json::Value) {
    let mut out = String::new();
    let _ = write!(
        out,
        "<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content=\"width=device-width,initial-scale=1\"><meta name=color-scheme content=\"light dark\"><title>{0} rulebook</title><style>{STYLE}</style><main><header><div class=eyebrow>Whetstone · Standards Sheet</div><h1>{0} rulebook</h1><p>Read-only export of <code>{RULEBOOK_PATH}</code> as last committed, generated by Whetstone {1} on {2}.</p></header>",
        escape(project),
        env!("CARGO_PKG_VERSION"),
        escape(&utc_now()),
    );

    if let Some(book) = book {
        let _ = write!(
            out,
            "<section id=purpose><h2>Purpose</h2><p class=purpose>{}</p>",
            escape(&book.purpose.statement)
        );
        if let Some(why) = &book.purpose.rationale {
            let _ = write!(out, "<p class=why>{}</p>", escape(why));
        }
        let _ = write!(out, "</section>");

        if !book.campaigns.is_empty() {
            let _ = write!(
                out,
                "<section id=campaigns><h2>Campaigns</h2><ul class=campaigns>"
            );
            for entry in &book.campaigns {
                let campaign = &entry.campaign;
                let _ = write!(
                    out,
                    "<li id=\"{}\"><strong>{}</strong> <span class=badge>{}</span>",
                    escape(entry.id.as_str()),
                    escape(&campaign.statement),
                    escape(campaign.status.label()),
                );
                for measure in &campaign.measures {
                    let count = book
                        .rules
                        .iter()
                        .find(|rule| rule.id == measure.rule)
                        .and_then(|rule| match rule.rule.strength {
                            Strength::Tolerate => rule.rule.tolerated,
                            Strength::Must => Some(0),
                            Strength::Should => None,
                        });
                    let count_text = count.map_or_else(|| "?".into(), |n| n.to_string());
                    let _ = write!(
                        out,
                        "<span class=measure>{}: {} → {}</span>",
                        escape(measure.rule.as_str()),
                        count_text,
                        measure.target
                    );
                }
                let _ = write!(out, "<p class=why>{}</p></li>", escape(&campaign.why));
            }
            let _ = write!(out, "</ul></section>");
        }
    }

    let principles = book.map_or(&[][..], |book| book.principles.as_slice());
    let rules = book.map_or(&[][..], |book| book.rules.as_slice());

    let _ = write!(
        out,
        "<section id=principles><h2>Principles &amp; Rules</h2>"
    );
    if principles.is_empty() && rules.is_empty() {
        let _ = write!(
            out,
            "<p class=why>No principle or rule is accepted yet.</p>"
        );
    } else {
        for entry in principles {
            let principle = &entry.principle;
            let source = match &principle.source {
                PrincipleSource::Pstack { id, version } => format!("pstack {id} {version}"),
                PrincipleSource::Pack { pack, id, version } => format!("{pack} {id} {version}"),
                PrincipleSource::Custom => "our own".into(),
            };
            let owners = book
                .and_then(|b| b.category(principle.category.as_deref()?))
                .map(|cat| cat.owners.as_slice())
                .unwrap_or(&[]);
            let _ = write!(
                out,
                "<div class=principle id=\"{}\"><h3>{}</h3><div class=meta>",
                escape(entry.id.as_str()),
                escape(&principle.statement),
            );
            if let Some(cat) = &principle.category {
                let owners_html = if owners.is_empty() {
                    String::new()
                } else {
                    format!(
                        " · {}",
                        owners
                            .iter()
                            .map(|o| escape(o))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                let _ = write!(out, "<span>Category: {}{owners_html}</span>", escape(cat));
            }
            if let Some(campaign) = &principle.campaign {
                let _ = write!(out, "<span>Campaign: {}</span>", escape(campaign.as_str()));
            }
            let _ = write!(out, "<span>Source: {}</span></div>", escape(&source));
            if let Some(why) = &principle.rationale {
                let _ = write!(out, "<p class=why>{}</p>", escape(why));
            }
            if !principle.yields_to.is_empty() {
                let _ = write!(out, "<div class=yields>");
                for yielded in &principle.yields_to {
                    let _ = write!(
                        out,
                        "<div>Yields to <code>{}</code>: {}</div>",
                        escape(yielded.principle.as_str()),
                        escape(&yielded.reason)
                    );
                }
                let _ = write!(out, "</div>");
            }
            let serving = book.map(|b| b.served_by(&entry.id)).unwrap_or_default();
            if serving.is_empty() {
                let _ = write!(out, "<p class=why>No rule serves this principle yet.</p>");
            } else {
                let _ = write!(out, "<div class=rules>");
                for rule_entry in serving {
                    let matched = scopes.and_then(|map| map.get(rule_entry.id.as_str()).copied());
                    let flagged = rule_entry
                        .rule
                        .resolved(&book.map(|b| b.defaults).unwrap_or_default());
                    render_rule(&mut out, rule_entry, flagged, matched);
                }
                let _ = write!(out, "</div>");
            }
            let _ = write!(out, "</div>");
        }

        // Unlinked rules (rules serving no principle held in the rulebook)
        let unlinked = rules
            .iter()
            .filter(|entry| !book.is_some_and(|b| b.principle_for(&entry.rule).is_some()))
            .collect::<Vec<_>>();
        if !unlinked.is_empty() {
            let heading = if principles.is_empty() {
                "Rules"
            } else {
                "Rules serving no principle"
            };
            let _ = write!(
                out,
                "<div class=principle id=rules><h3>{heading}</h3><div class=rules>"
            );
            for rule_entry in unlinked {
                let matched = scopes.and_then(|map| map.get(rule_entry.id.as_str()).copied());
                let flagged = rule_entry
                    .rule
                    .resolved(&book.map(|b| b.defaults).unwrap_or_default());
                render_rule(&mut out, rule_entry, flagged, matched);
            }
            let _ = write!(out, "</div></div>");
        }
    }
    let _ = write!(out, "</section>");

    if let Some(book) = book {
        if !book.retired.is_empty() {
            let _ = write!(
                out,
                "<section id=retired><h2>Retired</h2><details><summary>{} retired entr{}</summary><ul class=retired>",
                book.retired.len(),
                if book.retired.len() == 1 { "y" } else { "ies" }
            );
            for entry in &book.retired {
                let _ = write!(
                    out,
                    "<li><code class=del>{}</code> — {}</li>",
                    escape(entry.id.as_str()),
                    escape(&entry.reason)
                );
            }
            let _ = write!(out, "</ul></details></section>");
        }
    }

    let _ = write!(out, "<section id=changelog><h2>Changelog</h2>");
    if log.is_empty() {
        let _ = write!(
            out,
            "<p class=why>No commit has touched the rulebook yet.</p>"
        );
    } else {
        let _ = write!(out, "<ol class=changelog>");
        for commit in log {
            let _ = write!(
                out,
                "<li class=entry><time datetime=\"{0}\">{0}</time><b>{1}</b><span class=author>{2}</span><p>{3}</p></li>",
                escape(&commit.date),
                escape(&commit.subject),
                escape(&commit.author),
                escape(commit.body.split("\n\n").next().unwrap_or_default()),
            );
        }
        let _ = write!(out, "</ol>");
    }
    let _ = writeln!(
        out,
        "</section><footer>Explain any rule with <code>wh explain &lt;rule id&gt;</code>. Open the interactive terminal view with <code>wh dash</code>; propose changes with <code>wh change</code>.</footer></main></html>"
    );
    (
        out,
        json!({"rules": rules.len(), "principles": principles.len(), "changelog": log.len()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_escaped_and_the_page_has_no_script() {
        let (page, counts) = render(
            None,
            "<demo>",
            &[RulebookCommit {
                commit: "a".repeat(40),
                author: "Owner".into(),
                date: "2026-10-17T00:00:00Z".into(),
                subject: "<script>x</script>".into(),
                body: "a & b".into(),
            }],
            None,
        );
        assert!(!page.contains("<script"));
        assert!(page.contains("&lt;demo&gt; rulebook"));
        assert!(page.contains("a &amp; b"));
        assert_eq!(counts["changelog"], 1);
    }

    #[test]
    fn static_export_renders_and_escapes_all_category_owners() {
        let book = crate::rulebook::parse(
            r#"{
                "schema": "whetstone.rulebook.v1",
                "purpose": {"statement": "Keep code clean."},
                "categories": [{"id": "quality", "owners": ["@a", "@b", "<team>"]}],
                "principles": [{
                    "id": "principle.clean",
                    "statement": "Stay clean.",
                    "source": {"kind": "custom"},
                    "category": "quality"
                }],
                "rules": []
            }"#,
            crate::rulebook::Revision::Uncommitted,
        )
        .expect("parse");
        let (page, _) = render(Some(&book), "demo", &[], None);
        assert!(
            page.contains("Category: quality · @a, @b, &lt;team&gt;"),
            "{page}"
        );
    }
}
