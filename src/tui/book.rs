//! Notebook page model built directly from `PageView`.
//!
//! Turning pages follows the rulebook's exact trickle-down hierarchy:
//!   p. 1  Contents (Logo + Purpose/Mission + Active Campaigns + Categories TOC + Changelog)
//!   p. 2+ Category page (Principles in that category)
//!         Campaign page (Campaign goal, live measures & serving principles/rules)
//!         Principle page (Principle + Why + Yields-to + Rules serving it)
//!         Rule page (Hard check + stage sweep + examples, OR Soft rubric checklist)
//!   back  Changelog & Retired

use crate::projection::page::{CampaignView, PageView, PrincipleView, RuleView};
use crate::proof::ProofState;

/// Synthetic category key for principles that carry no explicit category tag.
pub const UNCATEGORIZED_ID: &str = "_general";
/// Synthetic category key for rules that serve no principle yet.
pub const UNLINKED_ID: &str = "_unlinked";

/// Every page a user can turn to in the Notebook TUI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Contents,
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
}

/// One category chapter in the Table of Contents.
#[derive(Debug, Clone)]
pub struct Chapter {
    pub id: String,
    pub title: String,
    pub owner: Option<String>,
    pub statement: Option<String>,
    pub principle_ids: Vec<String>,
    pub unlinked_rule_ids: Vec<String>,
    pub page_num: usize,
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
            parts.push(format!(
                "{}/{} hard proven",
                self.mechanical_proven, self.mechanical_total
            ));
        }
        if self.failing > 0 {
            parts.push(format!("{} failing", self.failing));
        }
        if self.rubrics > 0 {
            parts.push(format!(
                "{} {}",
                self.rubrics,
                if self.rubrics == 1 {
                    "rubric"
                } else {
                    "rubrics"
                }
            ));
        }
        if parts.is_empty() {
            "no rule yet".into()
        } else {
            parts.join(" · ")
        }
    }
}

/// Selectable item on the current notebook page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageTarget {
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
    Changelog,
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

/// Build the ordered Chapters (Categories) for the Table of Contents,
/// assigning stable sequential page numbers just like a printed notebook.
pub fn chapters(page: &PageView) -> Vec<Chapter> {
    let mut out = Vec::new();
    let mut next_page = 2usize + page.campaigns.len();

    // 1. Named categories from the rulebook
    for cat in &page.categories {
        let principle_ids = page
            .principles
            .iter()
            .filter(|p| p.category.as_deref() == Some(cat.id.as_str()))
            .map(|p| p.id.clone())
            .collect::<Vec<_>>();
        let rule_count: usize = principle_ids
            .iter()
            .filter_map(|id| find_principle(page, id))
            .map(|p| p.served_by.len())
            .sum();
        out.push(Chapter {
            id: cat.id.clone(),
            title: title_case(&cat.id),
            owner: cat.owner.clone(),
            statement: cat.statement.clone(),
            page_num: next_page,
            principle_ids,
            unlinked_rule_ids: Vec::new(),
        });
        next_page += 1 + out.last().map_or(0, |c| c.principle_ids.len()) + rule_count;
    }

    // 2. Uncategorized principles (e.g. rulebooks without explicit categories yet)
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
        let rule_count: usize = uncategorized
            .iter()
            .filter_map(|id| find_principle(page, id))
            .map(|p| p.served_by.len())
            .sum();
        let title = if page.categories.is_empty() {
            "Principles".to_string()
        } else {
            "General".to_string()
        };
        out.push(Chapter {
            id: UNCATEGORIZED_ID.into(),
            title,
            owner: None,
            statement: None,
            page_num: next_page,
            principle_ids: uncategorized,
            unlinked_rule_ids: Vec::new(),
        });
        next_page += 1 + out.last().map_or(0, |c| c.principle_ids.len()) + rule_count;
    }

    // 3. Unlinked rules (rules serving no principle)
    let unlinked = all_rules(page)
        .into_iter()
        .filter(|rule| rule.serves.is_none())
        .map(|rule| rule.id.clone())
        .collect::<Vec<_>>();
    if !unlinked.is_empty() {
        let count = unlinked.len();
        out.push(Chapter {
            id: UNLINKED_ID.into(),
            title: if page.principles.is_empty() {
                "Rules".into()
            } else {
                "Unlinked Rules".into()
            },
            owner: None,
            statement: Some("Rules that do not serve a named principle yet.".into()),
            page_num: next_page,
            principle_ids: Vec::new(),
            unlinked_rule_ids: unlinked,
        });
        let _ = next_page + 1 + count;
    }

    out
}

pub fn changelog_page_num(page: &PageView) -> usize {
    let chaps = chapters(page);
    if let Some(last) = chaps.last() {
        let rules: usize = last
            .principle_ids
            .iter()
            .filter_map(|id| find_principle(page, id))
            .map(|p| p.served_by.len())
            .sum::<usize>()
            + last.unlinked_rule_ids.len();
        last.page_num + 1 + last.principle_ids.len() + rules
    } else {
        2 + page.campaigns.len()
    }
}

pub fn page_number(view: &PageView, current: &Page) -> usize {
    match current {
        Page::Contents => 1,
        Page::Campaign { id } => 2 + view.campaigns.iter().position(|c| c.id == *id).unwrap_or(0),
        Page::Category { id } => chapters(view)
            .into_iter()
            .find(|c| c.id == *id)
            .map_or(2, |c| c.page_num),
        Page::Principle { category_id, id } => {
            let Some(chapter) = chapters(view).into_iter().find(|c| c.id == *category_id) else {
                return 3;
            };
            let mut num = chapter.page_num + 1;
            for pid in &chapter.principle_ids {
                if pid == id {
                    return num;
                }
                let rc = find_principle(view, pid).map_or(0, |p| p.served_by.len());
                num += 1 + rc;
            }
            num
        }
        Page::Rule {
            category_id,
            principle_id,
            id,
        } => {
            if let Some(pid) = principle_id {
                let p_num = page_number(
                    view,
                    &Page::Principle {
                        category_id: category_id.clone(),
                        id: pid.clone(),
                    },
                );
                let offset = find_principle(view, pid)
                    .and_then(|p| p.served_by.iter().position(|rid| rid == id))
                    .unwrap_or(0);
                p_num + 1 + offset
            } else {
                let c_num = page_number(
                    view,
                    &Page::Category {
                        id: category_id.clone(),
                    },
                );
                let offset = chapters(view)
                    .into_iter()
                    .find(|c| c.id == *category_id)
                    .and_then(|c| c.unlinked_rule_ids.iter().position(|rid| rid == id))
                    .unwrap_or(0);
                c_num + 1 + offset
            }
        }
        Page::Changelog => changelog_page_num(view),
    }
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

/// Resolve the exact `Page` for any record id (campaign, principle, or rule).
pub fn page_for_record(view: &PageView, record_id: &str) -> Option<Page> {
    if find_campaign(view, record_id).is_some() {
        return Some(Page::Campaign {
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

/// Ordered selectable targets on the current page (used for ↑↓ and 1–9 turn).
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
            for camp in &view.campaigns {
                if matches(&[&camp.id, &camp.statement, &camp.why]) {
                    items.push(PageTarget::Campaign(camp.id.clone()));
                }
            }
            for chap in chapters(view) {
                let owner = chap.owner.as_deref().unwrap_or("");
                let stmt = chap.statement.as_deref().unwrap_or("");
                if matches(&[&chap.id, &chap.title, owner, stmt]) {
                    items.push(PageTarget::Category(chap.id));
                }
            }
            if matches(&["changelog", "retired", "history", "commits"]) {
                items.push(PageTarget::Changelog);
            }
            items
        }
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
        Page::Rule { .. } | Page::Changelog => Vec::new(),
    }
}

/// Parent page when flipping backwards (`←` / `Backspace` / `Esc`).
pub fn parent_page(current: &Page) -> Option<Page> {
    match current {
        Page::Contents => None,
        Page::Campaign { .. } | Page::Category { .. } | Page::Changelog => Some(Page::Contents),
        Page::Principle { category_id, .. } => Some(Page::Category {
            id: category_id.clone(),
        }),
        Page::Rule {
            category_id,
            principle_id,
            ..
        } => match principle_id {
            Some(pid) => Some(Page::Principle {
                category_id: category_id.clone(),
                id: pid.clone(),
            }),
            None => Some(Page::Category {
                id: category_id.clone(),
            }),
        },
    }
}

/// Adjacent sibling rule (`-1` prev, `+1` next) for smooth `[` / `]` flipping.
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

fn title_case(slug: &str) -> String {
    slug.split(['-', '_', '.'])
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
