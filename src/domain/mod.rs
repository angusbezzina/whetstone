//! The rule contract and the identifiers the rulebook file is built from:
//! who acts, record ids, content digests, the mission and principles, and
//! rules ([`Rule`]).

use std::fmt;

use serde::{Deserialize, Serialize};

mod rule;

pub use rule::*;

/// Who is acting: a person, or anything not clearly one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    Person,
    /// Anything not clearly a person.
    #[default]
    Agent,
}

impl ActorKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Agent => "agent",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RecordId(String);

impl RecordId {
    pub fn new(value: impl Into<String>) -> Result<Self, DomainError> {
        let value = value.into();
        let valid = (3..=96).contains(&value.len())
            && value
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || ".:_-".contains(character));
        if valid {
            Ok(Self(value))
        } else {
            Err(DomainError::InvalidRecordId(value))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for RecordId {
    type Error = DomainError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<RecordId> for String {
    fn from(value: RecordId) -> Self {
        value.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ContentDigest(String);

impl ContentDigest {
    pub fn new(value: impl Into<String>) -> Result<Self, DomainError> {
        let value = value.into();
        let suffix = value.strip_prefix("sha256:");
        if suffix.is_some_and(|hex| {
            hex.len() == 64 && hex.chars().all(|character| character.is_ascii_hexdigit())
        }) {
            Ok(Self(value.to_ascii_lowercase()))
        } else {
            Err(DomainError::InvalidDigest(value))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ContentDigest {
    type Error = DomainError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<ContentDigest> for String {
    fn from(value: ContentDigest) -> Self {
        value.0
    }
}

/// Where a piece of evidence lives, and its digest when it was taken.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceRef {
    pub system: String,
    pub locator: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<ContentDigest>,
}

/// Where the work is headed: a statement a person reads, with its reason.
/// The file calls it `purpose` and still reads `mission`, its old name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Purpose {
    pub statement: String,
    /// Why the project holds this purpose, when the owner said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
}

/// Whether a campaign is being worked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CampaignStatus {
    #[default]
    Active,
    Retired,
}

impl CampaignStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Retired => "retired",
        }
    }

    pub fn is_active(&self) -> bool {
        *self == Self::Active
    }
}

/// A rule a campaign is measured by, and the count it aims for: the rule's
/// tolerated count is the campaign's current number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measure {
    pub rule: RecordId,
    pub target: u32,
}

/// A fixed, tangible target under the purpose. Several may run at once,
/// and a campaign need not end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Campaign {
    pub statement: String,
    /// Why the campaign exists.
    pub why: String,
    #[serde(default, skip_serializing_if = "CampaignStatus::is_active")]
    pub status: CampaignStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub measures: Vec<Measure>,
}

impl Campaign {
    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        require_text(&self.statement)?;
        require_text(&self.why)?;
        let mut rules = std::collections::BTreeSet::new();
        for measure in &self.measures {
            if !rules.insert(measure.rule.as_str()) {
                return Err(DomainError::InvalidField(
                    "a campaign measures a rule at most once",
                ));
            }
        }
        Ok(())
    }
}

/// A tag principles share (not a level of the tree), and who is asked
/// about a finding or a decision under it: ordered opaque handles a host
/// reads; any one may answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Category {
    pub id: String,
    pub owners: Vec<String>,
    /// What the category covers, in a line.
    pub statement: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCategory {
    id: String,
    #[serde(default)]
    owner: Option<String>,
    #[serde(default)]
    owners: Option<Vec<String>>,
    #[serde(default)]
    statement: Option<String>,
}

impl<'de> Deserialize<'de> for Category {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = RawCategory::deserialize(deserializer)?;
        let owners = match (raw.owner, raw.owners) {
            (Some(_), Some(_)) => {
                return Err(serde::de::Error::custom(
                    "a category has either `owner` or `owners`, not both",
                ));
            }
            (Some(owner), None) => vec![owner],
            (None, Some(owners)) => {
                if owners.is_empty() {
                    return Err(serde::de::Error::custom(
                        "a category's `owners` list must not be empty; omit it when unowned",
                    ));
                }
                owners
            }
            (None, None) => Vec::new(),
        };
        Ok(Self {
            id: raw.id,
            owners,
            statement: raw.statement,
        })
    }
}

impl Serialize for Category {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let field_count =
            1 + usize::from(!self.owners.is_empty()) + usize::from(self.statement.is_some());
        let mut state = serializer.serialize_struct("Category", field_count)?;
        state.serialize_field("id", &self.id)?;
        match self.owners.as_slice() {
            [] => {}
            [owner] => state.serialize_field("owner", owner)?,
            owners => state.serialize_field("owners", owners)?,
        }
        if let Some(statement) = &self.statement {
            state.serialize_field("statement", statement)?;
        }
        state.end()
    }
}

impl Category {
    /// The first owner handle, if any.
    pub fn first_owner(&self) -> Option<&str> {
        self.owners.first().map(String::as_str)
    }

    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        if !valid_tag(&self.id) {
            return Err(DomainError::InvalidField(
                "a category id is 1 to 64 lowercase letters, digits, dots, dashes or underscores",
            ));
        }
        if self.owners.len() > 16 {
            return Err(DomainError::InvalidField(
                "a category has at most 16 owners",
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for owner in &self.owners {
            require_text(owner)?;
            if owner.len() > 200 || owner.contains('\n') {
                return Err(DomainError::InvalidField(
                    "a category owner is one line of at most 200 bytes",
                ));
            }
            if !seen.insert(owner.trim()) {
                return Err(DomainError::InvalidField("a category's owners are unique"));
            }
        }
        if let Some(statement) = &self.statement {
            require_text(statement)?;
        }
        Ok(())
    }
}

/// A tag: lowercase letters, digits, dots, dashes and underscores.
pub fn valid_tag(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value.chars().all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || ".-_".contains(character)
        })
}

/// A principle this one gives way to when the two conflict, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct YieldsTo {
    pub principle: RecordId,
    pub reason: String,
}

/// Where a principle comes from: a pstack principle pinned to the pstack
/// version it was read from, a principle from another pack pinned to that
/// pack's name and version, or the owner's own wording.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PrincipleSource {
    Pstack {
        id: String,
        version: String,
    },
    Pack {
        pack: String,
        id: String,
        version: String,
    },
    Custom,
}

/// A coding principle the owner picked; rules cite it as their source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Principle {
    pub statement: String,
    pub source: PrincipleSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    /// The category the principle is in: one the rulebook lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// The campaign the principle serves: one the rulebook holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign: Option<RecordId>,
    /// The principles this one gives way to, each with the reason.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub yields_to: Vec<YieldsTo>,
}

impl Principle {
    /// A principle with only its statement, source and reason.
    pub fn new(statement: String, source: PrincipleSource, rationale: Option<String>) -> Self {
        Self {
            statement,
            source,
            rationale,
            category: None,
            campaign: None,
            yields_to: Vec::new(),
        }
    }

    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        require_text(&self.statement)?;
        if let Some(rationale) = &self.rationale {
            require_text(rationale)?;
        }
        for yielded in &self.yields_to {
            require_text(&yielded.reason)?;
        }
        match &self.source {
            PrincipleSource::Pstack { id, version } => {
                require_text(id)?;
                require_text(version)?;
                if !id
                    .chars()
                    .all(|character| character.is_ascii_lowercase() || character == '-')
                {
                    return Err(DomainError::InvalidField(
                        "pstack principle ids are lowercase slugs",
                    ));
                }
                Ok(())
            }
            PrincipleSource::Pack { pack, id, version } => {
                require_text(pack)?;
                require_text(id)?;
                require_text(version)
            }
            PrincipleSource::Custom => Ok(()),
        }
    }
}

const MAX_BRACE_EXPANSIONS: usize = 64;

/// Path patterns compiled once, to match many paths: each is a prefix
/// (`src/`, `src/dashboard.rs`) or a glob with `*` (one segment), `?` (one
/// character), `**` (any depth), and `{a,b}` brace alternatives.
#[derive(Debug, Clone, Default)]
pub struct PathPatterns {
    prefixes: Vec<String>,
    globs: Vec<Vec<String>>,
}

impl PathPatterns {
    pub fn new<'a>(patterns: impl IntoIterator<Item = &'a str>) -> Self {
        let mut compiled = Self::default();
        for pattern in patterns {
            let pattern = pattern.trim().trim_start_matches("./");
            if pattern.is_empty() {
                continue;
            }
            for candidate in expand_braces(pattern) {
                let pat = candidate.trim().trim_start_matches("./");
                let pat = if pat.len() > 1 {
                    pat.trim_end_matches('/')
                } else {
                    pat
                };
                if pat.is_empty() {
                    continue;
                }
                if pat.contains('*') || pat.contains('?') {
                    compiled.globs.push(normalize_glob_segments(pat));
                } else {
                    compiled.prefixes.push(pat.to_string());
                }
            }
        }
        compiled
    }

    /// Whether any pattern matches the repository-relative `path`.
    pub fn matches(&self, path: &str) -> bool {
        let path = path.trim().trim_start_matches("./");
        if path.is_empty() {
            return false;
        }
        if self.prefixes.iter().any(|prefix| {
            path.strip_prefix(prefix.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        }) {
            return true;
        }
        if self.globs.is_empty() {
            return false;
        }
        let segments = path.split('/').collect::<Vec<_>>();
        self.globs.iter().any(|glob| glob_match(glob, &segments))
    }
}

/// Whether one pattern (see [`PathPatterns`]) matches a path.
pub fn entry_point_matches(pattern: &str, path: &str) -> bool {
    PathPatterns::new([pattern]).matches(path)
}

/// A glob's first brace alternative: `{a,b}/c` gives `a/c`.
pub fn first_alternative(pattern: &str) -> String {
    expand_braces(pattern)
        .into_iter()
        .next()
        .unwrap_or_else(|| pattern.to_string())
}

/// Expand `{a,b}` brace groups (including nested/multiple groups) up to
/// [`MAX_BRACE_EXPANSIONS`] patterns. Unmatched braces are kept literally.
fn expand_braces(pattern: &str) -> Vec<String> {
    let mut results = vec![pattern.to_string()];
    let mut index = 0;
    while index < results.len() {
        let current = results[index].clone();
        let Some((open, close)) = first_brace_pair(&current) else {
            index += 1;
            continue;
        };
        let prefix = &current[..open];
        let inner = &current[open + 1..close];
        let suffix = &current[close + 1..];
        let alternatives = split_top_level_commas(inner);
        let mut expanded = Vec::with_capacity(alternatives.len());
        for alt in alternatives {
            expanded.push(format!("{prefix}{alt}{suffix}"));
        }
        results.remove(index);
        for item in expanded.into_iter().rev() {
            if results.len() < MAX_BRACE_EXPANSIONS {
                results.insert(index, item);
            }
        }
        if results.len() >= MAX_BRACE_EXPANSIONS {
            break;
        }
    }
    results
}

fn first_brace_pair(text: &str) -> Option<(usize, usize)> {
    let open = text.find('{')?;
    let mut depth = 0usize;
    for (offset, ch) in text[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((open, open + offset));
                }
            }
            _ => {}
        }
    }
    None
}

fn split_top_level_commas(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (offset, ch) in text.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&text[start..offset]);
                start = offset + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

/// Split a glob pattern on `/` and normalize segments with embedded `**`
/// (e.g. `**.rs` -> `["**", "*.rs"]`, `foo**` -> `["foo*", "**"]`) while
/// collapsing adjacent `**` segments.
fn normalize_glob_segments(pattern: &str) -> Vec<String> {
    let mut segments = Vec::new();
    for raw in pattern.split('/') {
        if raw.is_empty() {
            continue;
        }
        if raw == "**" {
            if segments.last().map(String::as_str) != Some("**") {
                segments.push("**".into());
            }
        } else if let Some(suffix) = raw.strip_prefix("**") {
            if segments.last().map(String::as_str) != Some("**") {
                segments.push("**".into());
            }
            segments.push(format!("*{suffix}"));
        } else if let Some(prefix) = raw.strip_suffix("**") {
            segments.push(format!("{prefix}*"));
            if segments.last().map(String::as_str) != Some("**") {
                segments.push("**".into());
            }
        } else {
            segments.push(raw.to_string());
        }
    }
    segments
}

/// Iterative DP segment glob matcher: `**` matches 0+ segments, other
/// segments match via [`segment_match`].
fn glob_match(pattern: &[String], path: &[&str]) -> bool {
    let s_len = path.len();
    // One row of the table at a time: `row[j]` says the pattern so far
    // matches the first `j` segments.
    let mut row = vec![false; s_len + 1];
    row[0] = true;
    for segment in pattern {
        if segment == "**" {
            for j in 1..=s_len {
                row[j] = row[j] || row[j - 1];
            }
        } else {
            for j in (1..=s_len).rev() {
                row[j] = row[j - 1] && segment_match(segment, path[j - 1]);
            }
            row[0] = false;
        }
    }
    row[s_len]
}

fn segment_match(pattern: &str, candidate: &str) -> bool {
    // The two common shapes need no character table: a literal segment,
    // and one leading `*` before a literal (`*.rs`).
    let wild = |text: &str| text.contains('*') || text.contains('?');
    if !wild(pattern) {
        return pattern == candidate;
    }
    if let Some(suffix) = pattern.strip_prefix('*').filter(|rest| !wild(rest)) {
        return candidate.ends_with(suffix);
    }
    let p: Vec<char> = pattern.chars().collect();
    let c: Vec<char> = candidate.chars().collect();
    let (mut pi, mut ci) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while ci < c.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == c[ci]) {
            pi += 1;
            ci += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ci));
            pi += 1;
        } else if let Some((star_pi, star_ci)) = star {
            let next_ci = star_ci + 1;
            star = Some((star_pi, next_ci));
            pi = star_pi + 1;
            ci = next_ci;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub(crate) fn require_text(value: &str) -> Result<(), DomainError> {
    if value.trim().is_empty() {
        Err(DomainError::InvalidField("required text is empty"))
    } else {
        Ok(())
    }
}

pub fn safe_relative_path(value: &str) -> bool {
    let path = std::path::Path::new(value);
    !value.is_empty()
        && !path.is_absolute()
        && !path.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DomainError {
    InvalidRecordId(String),
    InvalidDigest(String),
    InvalidField(&'static str),
}

impl fmt::Display for DomainError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidField(message) => formatter.write_str(message),
            other => write!(formatter, "{other:?}"),
        }
    }
}

impl std::error::Error for DomainError {}

#[cfg(test)]
mod tests;
