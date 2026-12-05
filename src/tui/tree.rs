//! The 5-tier trickle-down tree built directly from `PageView`:
//! Purpose -> Campaigns -> Principles (with Category/Owner & Yields-to)
//! -> Rules (Gate strength + Hard/Soft validation), plus Unlinked,
//! Retired and Changelog.

use std::collections::BTreeSet;

use crate::projection::page::{PageView, PrincipleView, RuleView};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeKind {
    Purpose,
    Campaign(String),
    Principle(String),
    UnlinkedGroup,
    Rule(String),
    RetiredGroup,
    Retired(String),
    ChangelogGroup,
    Commit(String),
}

impl NodeKind {
    /// Stable collapse key for expandable nodes.
    pub fn collapse_key(&self) -> Option<String> {
        match self {
            Self::Principle(id) => Some(format!("principle:{id}")),
            Self::UnlinkedGroup => Some("group:unlinked".into()),
            Self::RetiredGroup => Some("group:retired".into()),
            Self::ChangelogGroup => Some("group:changelog".into()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TreeFilter {
    pub query: String,
    pub campaign: Option<String>,
    pub category: Option<String>,
}

impl TreeFilter {
    pub fn is_active(&self) -> bool {
        !self.query.trim().is_empty() || self.campaign.is_some() || self.category.is_some()
    }

    pub fn clear(&mut self) {
        self.query.clear();
        self.campaign = None;
        self.category = None;
    }
}

#[derive(Debug, Clone)]
pub struct TreeRow {
    pub kind: NodeKind,
    pub collapsible: bool,
    pub expanded: bool,
    /// Visual tree prefix (`""`, `"├ "`, `"└ "`).
    pub prefix: &'static str,
}

/// Every rule on the page in stable order.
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

/// Mechanical proof tally for a principle's rules, keeping soft rubrics
/// separate so a rubric never makes a principle look unproven.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PrincipleTally {
    pub mechanical_proven: usize,
    pub mechanical_total: usize,
    pub failing: usize,
    pub rubrics: usize,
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
                Some(crate::proof::ProofState::Proven) => tally.mechanical_proven += 1,
                Some(crate::proof::ProofState::Failing) => tally.failing += 1,
                _ => {}
            }
        }
    }
    tally
}

fn matches_query(query: &str, haystacks: &[&str]) -> bool {
    let term = query.trim().to_ascii_lowercase();
    if term.is_empty() {
        return true;
    }
    haystacks
        .iter()
        .any(|text| text.to_ascii_lowercase().contains(&term))
}

fn rule_matches(rule: &RuleView, filter: &TreeFilter) -> bool {
    if let Some(campaign) = filter.campaign.as_deref() {
        if rule.campaign.as_deref() != Some(campaign) {
            return false;
        }
    }
    matches_query(
        &filter.query,
        &[
            &rule.id,
            &rule.statement,
            &rule.rationale,
            rule.strength,
            rule.validation,
            rule.check.kind,
            &rule.check.command,
            rule.campaign.as_deref().unwrap_or(""),
        ],
    )
}

fn principle_matches(page: &PageView, principle: &PrincipleView, filter: &TreeFilter) -> bool {
    if let Some(category) = filter.category.as_deref() {
        if principle.category.as_deref() != Some(category) {
            return false;
        }
    }
    let serving_rules = principle
        .served_by
        .iter()
        .filter_map(|id| find_rule(page, id))
        .collect::<Vec<_>>();
    if let Some(campaign) = filter.campaign.as_deref() {
        let direct = principle.campaign.as_deref() == Some(campaign);
        let via_rule = serving_rules
            .iter()
            .any(|rule| rule.campaign.as_deref() == Some(campaign));
        if !direct && !via_rule {
            return false;
        }
    }
    if filter.query.trim().is_empty() {
        return true;
    }
    let self_hit = matches_query(
        &filter.query,
        &[
            &principle.id,
            &principle.statement,
            principle.rationale.as_deref().unwrap_or(""),
            principle.category.as_deref().unwrap_or(""),
            principle.owner.as_deref().unwrap_or(""),
            principle.campaign.as_deref().unwrap_or(""),
        ],
    );
    self_hit || serving_rules.iter().any(|rule| rule_matches(rule, filter))
}

/// Build the ordered visible tree rows from `PageView`.
/// Principles and unlinked rules start expanded; Retired and Changelog
/// start collapsed so the cascade owns the viewport.
pub fn build_tree(
    page: &PageView,
    collapsed: &BTreeSet<String>,
    filter: &TreeFilter,
) -> Vec<TreeRow> {
    let mut rows = Vec::new();
    let rules = all_rules(page);

    // 1. Purpose
    rows.push(TreeRow {
        kind: NodeKind::Purpose,
        collapsible: false,
        expanded: false,
        prefix: "",
    });

    // 2. Campaigns (immediately under Purpose)
    for campaign in &page.campaigns {
        let hit = matches_query(
            &filter.query,
            &[&campaign.id, &campaign.statement, &campaign.why],
        );
        if !hit && filter.campaign.as_deref() != Some(campaign.id.as_str()) {
            continue;
        }
        rows.push(TreeRow {
            kind: NodeKind::Campaign(campaign.id.clone()),
            collapsible: false,
            expanded: false,
            prefix: "",
        });
    }

    // 3. Principles -> 4. Rules serving each principle
    for principle in &page.principles {
        if !principle_matches(page, principle, filter) {
            continue;
        }
        let serving = principle
            .served_by
            .iter()
            .filter_map(|id| find_rule(page, id))
            .filter(|rule| {
                // If the principle itself matched the text query, show its
                // rules (still honoring any campaign filter).
                if let Some(campaign) = filter.campaign.as_deref() {
                    if rule.campaign.as_deref() != Some(campaign)
                        && principle.campaign.as_deref() != Some(campaign)
                    {
                        return false;
                    }
                }
                if filter.query.trim().is_empty() {
                    return true;
                }
                let principle_hit = matches_query(
                    &filter.query,
                    &[
                        &principle.id,
                        &principle.statement,
                        principle.category.as_deref().unwrap_or(""),
                        principle.owner.as_deref().unwrap_or(""),
                    ],
                );
                principle_hit || rule_matches(rule, filter)
            })
            .collect::<Vec<_>>();
        let key = format!("principle:{}", principle.id);
        let expanded = !collapsed.contains(&key);
        rows.push(TreeRow {
            kind: NodeKind::Principle(principle.id.clone()),
            collapsible: !serving.is_empty(),
            expanded,
            prefix: "",
        });
        if expanded {
            let total = serving.len();
            for (index, rule) in serving.into_iter().enumerate() {
                rows.push(TreeRow {
                    kind: NodeKind::Rule(rule.id.clone()),
                    collapsible: false,
                    expanded: false,
                    prefix: if index + 1 == total { "└ " } else { "├ " },
                });
            }
        }
    }

    // Unlinked rules (rules serving no principle)
    if filter.category.is_none() {
        let unlinked = rules
            .iter()
            .copied()
            .filter(|rule| rule.serves.is_none())
            .filter(|rule| rule_matches(rule, filter))
            .collect::<Vec<_>>();
        if !unlinked.is_empty() {
            let expanded = !collapsed.contains("group:unlinked");
            rows.push(TreeRow {
                kind: NodeKind::UnlinkedGroup,
                collapsible: true,
                expanded,
                prefix: "",
            });
            if expanded {
                let total = unlinked.len();
                for (index, rule) in unlinked.into_iter().enumerate() {
                    rows.push(TreeRow {
                        kind: NodeKind::Rule(rule.id.clone()),
                        collapsible: false,
                        expanded: false,
                        prefix: if index + 1 == total { "└ " } else { "├ " },
                    });
                }
            }
        }
    }

    // Retired (collapsed by default unless user expands)
    if !page.retired.is_empty() && !filter.is_active() {
        let expanded = !collapsed.contains("group:retired");
        rows.push(TreeRow {
            kind: NodeKind::RetiredGroup,
            collapsible: true,
            expanded,
            prefix: "",
        });
        if expanded {
            let total = page.retired.len();
            for (index, entry) in page.retired.iter().enumerate() {
                rows.push(TreeRow {
                    kind: NodeKind::Retired(entry.id.clone()),
                    collapsible: false,
                    expanded: false,
                    prefix: if index + 1 == total { "└ " } else { "├ " },
                });
            }
        }
    }

    // Changelog (collapsed by default unless user expands)
    if !page.history.is_empty() && !filter.is_active() {
        let expanded = !collapsed.contains("group:changelog");
        rows.push(TreeRow {
            kind: NodeKind::ChangelogGroup,
            collapsible: true,
            expanded,
            prefix: "",
        });
        if expanded {
            let total = page.history.len();
            for (index, commit) in page.history.iter().enumerate() {
                rows.push(TreeRow {
                    kind: NodeKind::Commit(commit.commit.clone()),
                    collapsible: false,
                    expanded: false,
                    prefix: if index + 1 == total { "└ " } else { "├ " },
                });
            }
        }
    }

    rows
}

/// Default collapse set: Retired and Changelog folded, trickle-down expanded.
pub fn default_collapsed() -> BTreeSet<String> {
    BTreeSet::from(["group:retired".into(), "group:changelog".into()])
}
