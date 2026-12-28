//! Page model for `wh dash`, built directly from `PageView`.
//!
//! Home (`Contents`) shows:
//!   1. Issues (health items + pending drafts, when present)
//!   2. Decisions (rules past their review date, when present)
//!   3. Categories (when `>= 2` categories) or Principles (when `0-1` categories)
//!   4. Retired (when present)
//!
//! Campaigns (`M`), Changelog (`C`) and Defaults (`T`) are opened by keyboard
//! shortcut rather than crowding the Home table.

use crate::projection::page::{CampaignView, PageView, PrincipleView, RuleView};
use crate::proof::ProofState;

/// Synthetic category key for principles that carry no explicit category tag.
pub const UNCATEGORIZED_ID: &str = "_general";
/// Synthetic category key for rules that serve no principle yet.
pub const UNLINKED_ID: &str = "_unlinked";

/// Every screen a user can open in `wh dash`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Contents,
    Campaigns,
    Campaign {
        id: String,
    },
    Category {
        id: String,
    },
    Principle {
        category_id: String,
        id: String,
    },
    Rule {
        category_id: String,
        principle_id: Option<String>,
        id: String,
    },
    Changelog,
    Retired,
    /// The rulebook's `defaults.when_flagged`: what a rule inherits.
    Defaults,
    /// The `whetstone/checks/` script a rule runs, opened from its rule.
    Script {
        category_id: String,
        principle_id: Option<String>,
        id: String,
    },
}

/// A selectable row of a mechanical rule's specification grid. The renderer
/// and the key handler both read [`rule_rows`], so the row a person sees
/// selected is the row Enter edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleRow {
    Enforces,
    Check,
    Scope,
    Except,
    AgentsMay,
}

/// The selectable rows of `rule`'s grid, in the order they are drawn. A
/// rubric has none (its criteria are selected instead); `Except` is there
/// only when the rule excludes paths, and `AgentsMay` only below `must`
/// (a must rule blocks the gate and files no finding).
pub fn rule_rows(rule: &RuleView) -> Vec<RuleRow> {
    if rule.rubric.is_some() {
        return Vec::new();
    }
    let mut rows = vec![RuleRow::Enforces, RuleRow::Check, RuleRow::Scope];
    if !rule.exclude.is_empty() {
        rows.push(RuleRow::Except);
    }
    if rule.strength != "must" {
        rows.push(RuleRow::AgentsMay);
    }
    rows
}

/// One category chapter grouping principles (or unlinked rules).
#[derive(Debug, Clone)]
pub struct Chapter {
    pub id: String,
    pub title: String,
    pub owners: Vec<String>,
    pub statement: Option<String>,
    pub principle_ids: Vec<String>,
    pub unlinked_rule_ids: Vec<String>,
}

/// Mechanical proof tally for a principle's rules, keeping soft rubrics
/// separate so a rubric never makes a principle look unproven.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PrincipleTally {
    pub mechanical_proven: usize,
    pub mechanical_total: usize,
    pub failing: usize,
    pub rubrics: usize,
}

impl PrincipleTally {
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.mechanical_total > 0 {
            if self.mechanical_proven == self.mechanical_total && self.failing == 0 {
                parts.push(format!(
                    "✓ {}/{} verified",
                    self.mechanical_proven, self.mechanical_total
                ));
            } else {
                parts.push(format!(
                    "{}/{} verified",
                    self.mechanical_proven, self.mechanical_total
                ));
            }
        }
        if self.failing > 0 {
            parts.push(format!("{} failing", self.failing));
        }
        if self.rubrics > 0 {
            parts.push(plural(self.rubrics, "rubric", "rubrics"));
        }
        if parts.is_empty() {
            "no rules".into()
        } else {
            parts.join(" · ")
        }
    }
}

/// Selectable row on the current screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageTarget {
    HealthItem(usize),
    PendingDraft(String),
    /// A rule owed a decision.
    Decision(String),
    Campaign(String),
    Category(String),
    Principle {
        category_id: String,
        id: String,
    },
    Rule {
        category_id: String,
        principle_id: Option<String>,
        id: String,
    },
    Retired(String),
    /// One of the rulebook's defaults: `class`, `scope` or `priority`.
    Default(&'static str),
}

/// The Defaults page's rows, in the order they are drawn, as the field
/// picker names them.
pub const DEFAULT_ROWS: [&str; 3] = ["class", "scope", "priority"];

pub fn plural(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("{count} {singular}")
    } else {
        format!("{count} {plural}")
    }
}

/// Home lists Categories when a repository defines multiple categories, and
/// jumps straight to Principles otherwise.
pub fn has_multiple_categories(page: &PageView) -> bool {
    page.categories.len() >= 2
}

pub fn all_rules(page: &PageView) -> Vec<&RuleView> {
    page.groups
        .iter()
        .flat_map(|group| group.rules.iter())
        .collect()
}

pub fn find_rule<'a>(page: &'a PageView, id: &str) -> Option<&'a RuleView> {
    all_rules(page).into_iter().find(|rule| rule.id == id)
}

pub fn find_principle<'a>(page: &'a PageView, id: &str) -> Option<&'a PrincipleView> {
    page.principles.iter().find(|entry| entry.id == id)
}

pub fn find_campaign<'a>(page: &'a PageView, id: &str) -> Option<&'a CampaignView> {
    page.campaigns.iter().find(|entry| entry.id == id)
}

pub fn principle_tally(page: &PageView, principle: &PrincipleView) -> PrincipleTally {
    let mut tally = PrincipleTally::default();
    for rule_id in &principle.served_by {
        let Some(rule) = find_rule(page, rule_id) else {
            continue;
        };
        if rule.validation == "soft" {
            tally.rubrics += 1;
        } else {
            tally.mechanical_total += 1;
            match rule.proof.as_ref().map(|proof| proof.state) {
                Some(ProofState::Proven) => tally.mechanical_proven += 1,
                Some(ProofState::Failing) => tally.failing += 1,
                _ => {}
            }
        }
    }
    tally
}

/// Build the ordered Chapters (Categories) from `PageView`.
pub fn chapters(page: &PageView) -> Vec<Chapter> {
    let mut out = Vec::new();

    for cat in &page.categories {
        let principle_ids = page
            .principles
            .iter()
            .filter(|p| p.category.as_deref() == Some(cat.id.as_str()))
            .map(|p| p.id.clone())
            .collect::<Vec<_>>();
        out.push(Chapter {
            id: cat.id.clone(),
            title: title_case(&cat.id),
            owners: cat.owners.clone(),
            statement: cat.statement.clone(),
            principle_ids,
            unlinked_rule_ids: Vec::new(),
        });
    }

    let uncategorized = page
        .principles
        .iter()
        .filter(|p| match p.category.as_deref() {
            None => true,
            Some(cid) => !page.categories.iter().any(|c| c.id == cid),
        })
        .map(|p| p.id.clone())
        .collect::<Vec<_>>();
    if !uncategorized.is_empty() {
        let title = if page.categories.is_empty() {
            "Principles".to_string()
        } else {
            "General".to_string()
        };
        out.push(Chapter {
            id: UNCATEGORIZED_ID.into(),
            title,
            owners: Vec::new(),
            statement: None,
            principle_ids: uncategorized,
            unlinked_rule_ids: Vec::new(),
        });
    }

    let unlinked = all_rules(page)
        .into_iter()
        .filter(|rule| rule.serves.is_none())
        .map(|rule| rule.id.clone())
        .collect::<Vec<_>>();
    if !unlinked.is_empty() {
        out.push(Chapter {
            id: UNLINKED_ID.into(),
            title: if page.principles.is_empty() {
                "Rules".into()
            } else {
                "Unlinked Rules".into()
            },
            owners: Vec::new(),
            statement: Some("Rules that do not serve a named principle yet.".into()),
            principle_ids: Vec::new(),
            unlinked_rule_ids: unlinked,
        });
    }

    out
}

/// Resolve which Chapter a principle belongs to.
pub fn category_for_principle(view: &PageView, principle_id: &str) -> String {
    if let Some(p) = find_principle(view, principle_id) {
        if let Some(cat) = &p.category {
            if view.categories.iter().any(|c| c.id == *cat) {
                return cat.clone();
            }
        }
    }
    UNCATEGORIZED_ID.into()
}

/// Resolve the exact `Page` for any record id (campaign, category, principle, or rule).
pub fn page_for_record(view: &PageView, record_id: &str) -> Option<Page> {
    if find_campaign(view, record_id).is_some() {
        return Some(Page::Campaign {
            id: record_id.to_string(),
        });
    }
    if view.categories.iter().any(|c| c.id == record_id) {
        return Some(Page::Category {
            id: record_id.to_string(),
        });
    }
    if find_principle(view, record_id).is_some() {
        return Some(Page::Principle {
            category_id: category_for_principle(view, record_id),
            id: record_id.to_string(),
        });
    }
    if let Some(rule) = find_rule(view, record_id) {
        return if let Some(serves) = &rule.serves {
            Some(Page::Rule {
                category_id: category_for_principle(view, &serves.id),
                principle_id: Some(serves.id.clone()),
                id: record_id.to_string(),
            })
        } else {
            Some(Page::Rule {
                category_id: UNLINKED_ID.into(),
                principle_id: None,
                id: record_id.to_string(),
            })
        };
    }
    None
}

/// Ordered selectable targets on the current screen (used for `↑↓` and `1–9`).
pub fn page_targets(view: &PageView, current: &Page, search: &str) -> Vec<PageTarget> {
    let q = search.trim().to_ascii_lowercase();
    let matches = |haystacks: &[&str]| {
        q.is_empty()
            || haystacks
                .iter()
                .any(|s| s.to_ascii_lowercase().contains(&q))
    };

    match current {
        Page::Contents => {
            let mut items = Vec::new();

            // 1. Issues on top: health items + pending drafts
            for (idx, item) in view.health.items.iter().enumerate() {
                if matches(&[item.kind, &item.text]) {
                    items.push(PageTarget::HealthItem(idx));
                }
            }
            if let Some(pending) = &view.pending {
                for change in &pending.changes {
                    if matches(&[&change.id, change.action, "draft", "pending"]) {
                        items.push(PageTarget::PendingDraft(change.id.clone()));
                    }
                }
            }

            // 2. Rules owed a decision
            for decision in &view.decisions_owed {
                let statement = find_rule(view, &decision.id).map_or("", |r| r.statement.as_str());
                if matches(&[&decision.id, statement, "decision"]) {
                    items.push(PageTarget::Decision(decision.id.clone()));
                }
            }

            // 3. Categories (multi-category repos) OR Principles (0-1 category repos)
            if has_multiple_categories(view) {
                for chap in chapters(view) {
                    let stmt = chap.statement.as_deref().unwrap_or("");
                    let mut haystack = vec![chap.id.as_str(), chap.title.as_str(), stmt];
                    haystack.extend(chap.owners.iter().map(String::as_str));
                    if matches(&haystack) {
                        items.push(PageTarget::Category(chap.id));
                    }
                }
            } else {
                for p in &view.principles {
                    if matches(&[&p.id, &p.statement, p.rationale.as_deref().unwrap_or("")]) {
                        items.push(PageTarget::Principle {
                            category_id: category_for_principle(view, &p.id),
                            id: p.id.clone(),
                        });
                    }
                }
                for r in all_rules(view).into_iter().filter(|r| r.serves.is_none()) {
                    if matches(&[&r.id, &r.statement, &r.rationale]) {
                        items.push(PageTarget::Rule {
                            category_id: UNLINKED_ID.into(),
                            principle_id: None,
                            id: r.id.clone(),
                        });
                    }
                }
            }

            // 4. Retired at the bottom
            for entry in &view.retired {
                if matches(&[&entry.id, &entry.reason, "retired"]) {
                    items.push(PageTarget::Retired(entry.id.clone()));
                }
            }

            items
        }
        Page::Campaigns => view
            .campaigns
            .iter()
            .filter(|c| matches(&[&c.id, &c.statement, &c.why, c.status]))
            .map(|c| PageTarget::Campaign(c.id.clone()))
            .collect(),
        Page::Campaign { id } => {
            let Some(camp) = find_campaign(view, id) else {
                return Vec::new();
            };
            let mut items = Vec::new();
            for pid in &camp.principles {
                if let Some(p) = find_principle(view, pid) {
                    if matches(&[&p.id, &p.statement]) {
                        items.push(PageTarget::Principle {
                            category_id: category_for_principle(view, pid),
                            id: pid.clone(),
                        });
                    }
                }
            }
            for rid in &camp.rules {
                if let Some(r) = find_rule(view, rid) {
                    if matches(&[&r.id, &r.statement]) {
                        let (cat_id, prin_id) = match &r.serves {
                            Some(s) => (category_for_principle(view, &s.id), Some(s.id.clone())),
                            None => (UNLINKED_ID.into(), None),
                        };
                        items.push(PageTarget::Rule {
                            category_id: cat_id,
                            principle_id: prin_id,
                            id: rid.clone(),
                        });
                    }
                }
            }
            items
        }
        Page::Category { id } => {
            let Some(chap) = chapters(view).into_iter().find(|c| c.id == *id) else {
                return Vec::new();
            };
            let mut items = Vec::new();
            for pid in &chap.principle_ids {
                if let Some(p) = find_principle(view, pid) {
                    if matches(&[&p.id, &p.statement, p.rationale.as_deref().unwrap_or("")]) {
                        items.push(PageTarget::Principle {
                            category_id: chap.id.clone(),
                            id: pid.clone(),
                        });
                    }
                }
            }
            for rid in &chap.unlinked_rule_ids {
                if let Some(r) = find_rule(view, rid) {
                    if matches(&[&r.id, &r.statement, &r.rationale]) {
                        items.push(PageTarget::Rule {
                            category_id: chap.id.clone(),
                            principle_id: None,
                            id: rid.clone(),
                        });
                    }
                }
            }
            items
        }
        Page::Principle { category_id, id } => {
            let Some(p) = find_principle(view, id) else {
                return Vec::new();
            };
            p.served_by
                .iter()
                .filter_map(|rid| find_rule(view, rid))
                .filter(|r| matches(&[&r.id, &r.statement, &r.rationale, r.strength, r.validation]))
                .map(|r| PageTarget::Rule {
                    category_id: category_id.clone(),
                    principle_id: Some(id.clone()),
                    id: r.id.clone(),
                })
                .collect()
        }
        Page::Defaults => DEFAULT_ROWS.into_iter().map(PageTarget::Default).collect(),
        Page::Rule { .. } | Page::Script { .. } | Page::Changelog | Page::Retired => Vec::new(),
    }
}

/// Parent screen when navigating back (`←` / `Backspace` / `Esc`).
pub fn parent_page(view: &PageView, current: &Page) -> Option<Page> {
    match current {
        Page::Contents => None,
        Page::Campaigns
        | Page::Category { .. }
        | Page::Changelog
        | Page::Retired
        | Page::Defaults => Some(Page::Contents),
        Page::Campaign { .. } => Some(Page::Campaigns),
        Page::Principle { category_id, .. } => {
            if has_multiple_categories(view) {
                Some(Page::Category {
                    id: category_id.clone(),
                })
            } else {
                Some(Page::Contents)
            }
        }
        Page::Rule {
            category_id,
            principle_id,
            ..
        } => match principle_id {
            Some(pid) => Some(Page::Principle {
                category_id: category_id.clone(),
                id: pid.clone(),
            }),
            None if has_multiple_categories(view) => Some(Page::Category {
                id: category_id.clone(),
            }),
            None => Some(Page::Contents),
        },
        Page::Script {
            category_id,
            principle_id,
            id,
        } => Some(Page::Rule {
            category_id: category_id.clone(),
            principle_id: principle_id.clone(),
            id: id.clone(),
        }),
    }
}

/// Adjacent sibling rule (`-1` prev, `+1` next) for `[` / `]` flipping.
pub fn sibling_rule(view: &PageView, current: &Page, delta: isize) -> Option<Page> {
    let Page::Rule {
        category_id,
        principle_id,
        id,
    } = current
    else {
        return None;
    };
    let siblings: Vec<String> = match principle_id {
        Some(pid) => find_principle(view, pid)
            .map(|p| p.served_by.clone())
            .unwrap_or_default(),
        None => chapters(view)
            .into_iter()
            .find(|c| c.id == *category_id)
            .map(|c| c.unlinked_rule_ids)
            .unwrap_or_default(),
    };
    let idx = siblings.iter().position(|r| r == id)? as isize;
    let target = idx + delta;
    if target < 0 || (target as usize) >= siblings.len() {
        return None;
    }
    Some(Page::Rule {
        category_id: category_id.clone(),
        principle_id: principle_id.clone(),
        id: siblings[target as usize].clone(),
    })
}

pub fn title_case(slug: &str) -> String {
    let trimmed = slug
        .strip_prefix("principle.")
        .or_else(|| slug.strip_prefix("campaign."))
        .or_else(|| slug.strip_prefix("rule."))
        .unwrap_or(slug);
    trimmed
        .split(['-', '_', '.'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
