//! The prose a repository already wrote for people and agents: AGENTS.md,
//! CLAUDE.md, skills, editor rules, contributing notes and docs. `wh init`
//! lists it, read-only, so onboarding can start from it: each file, its
//! bytes and how many candidate rules the prose splitter
//! ([`crate::compile::split`]) finds in it, and the `wh change --from-file`
//! command that compiles them. Only tracked files are read; vendored trees
//! are skipped, and a link to a listed file is not counted twice.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::service::command_line::quote;

/// The most files listed; the rest are counted in `left_out`.
pub const MAX_LISTED: usize = 40;

/// One guidance file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GuidanceFile {
    pub path: String,
    pub bytes: u64,
    /// Candidate rules the splitter finds; `None` for a file too large to
    /// compile in one piece.
    pub candidates: Option<usize>,
}

/// The guidance found, the largest first after the agent files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Inventory {
    pub files: Vec<GuidanceFile>,
    pub total_files: usize,
    pub total_bytes: u64,
    pub total_candidates: usize,
    /// Guidance files found but not listed.
    pub left_out: usize,
    /// The command that compiles the listed files, when there are any.
    pub command: Option<String>,
}

impl Inventory {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// The repository's tracked files, as repository-relative paths.
pub fn tracked_files(root: &Path) -> Vec<String> {
    std::process::Command::new("git")
        .args(["ls-files", "-z", "--cached"])
        .current_dir(root)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| {
            output
                .stdout
                .split(|byte| *byte == 0)
                .filter(|name| !name.is_empty())
                .map(|name| String::from_utf8_lossy(name).into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Directories that hold someone else's files, test inputs or a build's
/// output.
const VENDORED: [&str; 16] = [
    "node_modules",
    "vendor",
    "third_party",
    "third-party",
    "target",
    "dist",
    "build",
    ".git",
    ".venv",
    "venv",
    "__pycache__",
    ".worktrees",
    "bower_components",
    "fixtures",
    "testdata",
    "__fixtures__",
];

/// Agent guidance proper, listed before docs and skills.
fn agent_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    let depth = path.matches('/').count();
    matches!(
        name,
        "AGENTS.md" | "CLAUDE.md" | "GEMINI.md" | ".cursorrules"
    ) || lower == "contributing.md"
        || path == ".github/copilot-instructions.md"
        || (path.starts_with(".github/instructions/") && lower.ends_with(".instructions.md"))
        || path.contains(".cursor/rules/")
        || lower.ends_with(".mdc")
        || ((path.starts_with(".agents/") || path.starts_with(".claude/"))
            && depth == 1
            && lower.ends_with(".md"))
}

/// Whether a tracked path is guidance in one of the well-known places.
pub fn is_guidance(path: &str) -> bool {
    if path.split('/').any(|segment| VENDORED.contains(&segment)) {
        return false;
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    agent_file(path)
        || name == "SKILL.md"
        || (path.starts_with("docs/") && name.to_ascii_lowercase().ends_with(".md"))
}

/// The skills `skills-lock.json` says were installed from elsewhere: their
/// files are someone else's guidance, not this repository's.
fn installed_skills(root: &Path) -> BTreeSet<String> {
    let Some(lock) = std::fs::read(root.join("skills-lock.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
    else {
        return BTreeSet::new();
    };
    lock["skills"]
        .as_object()
        .map(|skills| {
            skills
                .iter()
                .filter(|(_, skill)| skill["sourceType"].as_str() != Some("local"))
                .map(|(name, _)| name.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether `path` is inside an installed skill's directory (`.../skills/<name>/...`).
fn in_installed_skill(path: &str, installed: &BTreeSet<String>) -> bool {
    let segments = path.split('/').collect::<Vec<_>>();
    segments
        .windows(2)
        .any(|pair| pair[0] == "skills" && installed.contains(pair[1]))
}

/// The guidance under `root`, read-only and deterministic.
pub fn inventory(root: &Path) -> Inventory {
    let canonical_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let installed = installed_skills(root);
    let mut found = tracked_files(root)
        .into_iter()
        .filter(|path| is_guidance(path) && !in_installed_skill(path, &installed))
        .filter_map(|path| {
            let full = root.join(&path);
            let link = std::fs::symlink_metadata(&full)
                .map(|metadata| metadata.file_type().is_symlink())
                .unwrap_or(false);
            let target = std::fs::canonicalize(&full).ok()?;
            // A link out of the repository is not this repository's prose.
            if !target.starts_with(&canonical_root) {
                return None;
            }
            let metadata = std::fs::metadata(&target).ok()?;
            metadata
                .is_file()
                .then_some((path, link, target, metadata.len()))
        })
        .collect::<Vec<(String, bool, PathBuf, u64)>>();
    // A file before any link to it, so the link is the one dropped.
    found.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let mut seen = BTreeSet::new();
    found.retain(|(_, _, target, _)| seen.insert(target.clone()));
    // Agent guidance first, then the largest; the order is the command's.
    found.sort_by(|a, b| {
        agent_file(&b.0)
            .cmp(&agent_file(&a.0))
            .then(b.3.cmp(&a.3))
            .then_with(|| a.0.cmp(&b.0))
    });
    let left_out = found.len().saturating_sub(MAX_LISTED);
    found.truncate(MAX_LISTED);
    let files = found
        .into_iter()
        .map(|(path, _, target, bytes)| {
            let candidates = (bytes <= crate::compile::MAX_INPUT_BYTES as u64)
                .then(|| std::fs::read_to_string(&target).ok())
                .flatten()
                .map(|text| crate::compile::split(&text).len());
            // A link listed alone stands for its target's path.
            let path = target
                .strip_prefix(&canonical_root)
                .map(|relative| relative.display().to_string())
                .unwrap_or(path);
            GuidanceFile {
                path,
                bytes,
                candidates,
            }
        })
        .collect::<Vec<_>>();
    let command = (!files.is_empty()).then(|| {
        let mut command = "wh change".to_string();
        for file in files.iter().filter(|file| file.candidates.is_some()) {
            command.push_str(" --from-file ");
            command.push_str(&quote(&file.path));
        }
        command.push_str(" --preview");
        command
    });
    Inventory {
        total_files: files.len(),
        total_bytes: files.iter().map(|file| file.bytes).sum(),
        total_candidates: files.iter().filter_map(|file| file.candidates).sum(),
        left_out,
        command,
        files,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_well_known_places_are_guidance_and_vendored_trees_are_not() {
        for path in [
            "AGENTS.md",
            "crates/core/AGENTS.md",
            "CLAUDE.md",
            "CONTRIBUTING.md",
            "skills/review/SKILL.md",
            ".cursor/rules/style.mdc",
            "rules/web.mdc",
            ".github/copilot-instructions.md",
            ".github/instructions/rust.instructions.md",
            "docs/runbooks/release.md",
            ".agents/PRIME.md",
        ] {
            assert!(is_guidance(path), "{path}");
        }
        for path in [
            "README.md",
            "node_modules/pkg/AGENTS.md",
            "vendor/lib/CONTRIBUTING.md",
            "src/docs/notes.md",
            "docs/diagram.png",
            "tools/lenses/agents.md",
            "whetstone/fixtures/rule/AGENTS.md",
            ".agents/skills/x/notes.md",
        ] {
            assert!(!is_guidance(path), "{path}");
        }
        let installed = BTreeSet::from(["clean-comments".to_string()]);
        assert!(in_installed_skill(
            ".agents/skills/clean-comments/SKILL.md",
            &installed
        ));
        assert!(!in_installed_skill("skills/own/SKILL.md", &installed));
    }
}
