//! The agent contract: a short, marker-delimited block in `AGENTS.md` that
//! tells any agent, of any make, how to work with this repository's rules.
//! `wh init --action wire` writes it; text outside the markers is the team's
//! and is never touched, and text inside them is Whetstone's and is rewritten.

use std::path::Path;

pub const FILE: &str = "AGENTS.md";
pub const START: &str = "<!-- whetstone:agent-contract:start -->";
pub const END: &str = "<!-- whetstone:agent-contract:end -->";

/// What wiring did to the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The file or the block was added.
    Written,
    /// The block was there and its text changed.
    Updated,
    /// The block was already exactly this.
    Unchanged,
}

impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Written => "written",
            Self::Updated => "updated",
            Self::Unchanged => "unchanged",
        }
    }
}

/// The block, with the branch a push is checked against.
pub fn block(default_branch: &str) -> String {
    format!(
        "{START}
## Whetstone rules

This repository's rules live in `whetstone/rulebook.json` and are kept by Whetstone (`wh`); every agent follows them the same way.

- Before you change files, and again before pushing (or before landing a scan's PR), run `wh explain --for <paths> --format markdown` (or `--base {default_branch}` for the branch; `--json` for `data.rules`, `data.rubrics` with `rule_digest`, and `data.principles`): the rules that apply, the principles they serve with their reasons, the trade-offs in play (where `X yields to Y`, decide for Y), the campaigns they serve and any rubric to grade your change against. For a file no rule reads it gives the purpose and the principles: hold to them where no rule reaches.
- `wh --json` gives the whole map in `data.current` (the purpose, campaigns, principles, each rule and its proof, health, pending drafts).
- Before each commit run `wh check --staged --json`; before pushing, `wh check --base {default_branch} --json`.
- Read the envelope: `state` (`success`, `violated`, `unknown`, ...), each rule in `data.gates[]` with its `state`, `failures` and `evidence`, and `permitted_actions`.
- A check that ends with `Judgement owed` (or `wh check --scan --json` `data.judgement`) has not judged the rubrics it names: grade the change against each criterion (yes, no or unsure, citing file:line) before pushing. A passed check never means they hold. Only a person widens `--agents-may` or `--edit-budget`.
- A failed must rule blocks: repair the code, never the rule, and check again, even when the task asked for the breach. If the task cannot be done without it, stop and tell the person which rule blocks it. A tolerate rule blocks only when its breaks rise above the count it holds; never raise the count (`wh change --ratchet` drafts a lower one). A should rule's flag is repaired or left for a person.
- When a check says `Decision owed`, run `wh explain decisions`: the rules past their review date or with an expired exclusion, the facts and a command per outcome. Show it to the person; the decision is theirs.
- To understand a finding, a rule, a principle, a campaign or the purpose: `wh explain <fingerprint, id or purpose> --json` gives the rule, its enforcer and proof, the chain up to the purpose and the commits that accepted it.
- Prune before you add: `wh --json` lists in `data.current.retire_candidates` the rules worth retiring, each with its reason and `retire` command. Propose one to the person; never retire a rule yourself. A draft that repeats a held rule's check is refused.
- To write a rule, loop until it is proven (a must rule is refused without both examples): one enforcer and a flag and a pass example, `wh change --kind rule --record-id <id> --content <text> --rationale <why> --strength should --ast <query> --language <lang> --flag-example <code> --pass-example <code> --preview --json` (or `--template <name> --param k=v`; `wh change --template list`). Read `data.loop`: correct the enforcer until every example holds and the repository's matches are the ones intended, write it without `--preview`, and stop: a person accepts the draft with `wh change --accept`. Add `--serves <principle id>` when it serves one.
- For soft judgment left after splitting out mechanical checks, co-author a `should` rubric: ask the person for one real repo example, draft 3-5 yes/no criteria (`--rubric-scope`, `--criterion`, `--criterion-pass`, `--criterion-flag`, `--criterion-unsure`), dry-run against recent commits, preview with `--preview --json`, write the draft, and stop for the person to calibrate and accept.
- From prose: `wh change --from-file <path> --json` (repeatable) returns the candidates that need an enforcer, each with its file, lines and `next` command; a sentence that holds several checks becomes several narrow should rules serving the same principle. From a reviewer's correction: `wh change --from-diff <commit> --json` lists the rules already reading those files; tighten one (`--append-examples` for a hard rule, `--append-criterion <N> --rationale <why>` for a rubric) before drafting another.
- `wh check --fixtures --json` runs every rule's examples against its enforcer; only `proven` is good.
- To import a rule pack: `wh change --import-pack <file> --preview --json` lists every command and file and runs nothing. Importing drafts its principles and AST rules; only a person can let its commands run (`--allow-commands`), so stop and ask.
- When no lint code or AST query can express a rule, write a script under `whetstone/checks/` that reads the files listed in `$WH_PATHS` and prints `path:line message` findings, and point a validator rule at it. The contract is `whetstone/checks/README.md`.
- Never edit `.git/whetstone` or bypass the hooks with `--no-verify`.
{END}
"
    )
}

/// The file's new text and what changed: the block replaces the text between
/// the markers, or is appended when there are none.
pub fn merged(existing: Option<&str>, block: &str) -> (String, Outcome) {
    let Some(existing) = existing else {
        return (block.to_string(), Outcome::Written);
    };
    if let (Some(start), Some(end)) = (existing.find(START), existing.find(END)) {
        if start < end {
            let end = end + END.len();
            let tail = existing[end..]
                .strip_prefix('\n')
                .unwrap_or(&existing[end..]);
            let text = format!("{}{block}{tail}", &existing[..start]);
            let outcome = if text == existing {
                Outcome::Unchanged
            } else {
                Outcome::Updated
            };
            return (text, outcome);
        }
    }
    let separator = if existing.is_empty() || existing.ends_with("\n\n") {
        ""
    } else if existing.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    (format!("{existing}{separator}{block}"), Outcome::Written)
}

/// The branch pushes are compared with: the remote's default when Git knows
/// it, `origin/main` otherwise.
pub fn default_branch(root: &Path) -> String {
    std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|branch| !branch.is_empty())
        .unwrap_or_else(|| "origin/main".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_block_is_short_and_replaces_only_its_own_text() {
        let block = block("origin/main");
        assert!(block.lines().count() <= 25, "{}", block.lines().count());
        let (created, outcome) = merged(None, &block);
        assert_eq!(
            (created.as_str(), outcome),
            (block.as_str(), Outcome::Written)
        );
        let (same, outcome) = merged(Some(&created), &block);
        assert_eq!(
            (same.as_str(), outcome),
            (block.as_str(), Outcome::Unchanged)
        );

        let team = format!(
            "# Team notes\n\nKeep this.\n\n{}\nAfter.\n",
            block.replace("every agent", "EDITED")
        );
        let (fixed, outcome) = merged(Some(&team), &block);
        assert_eq!(outcome, Outcome::Updated);
        assert_eq!(
            fixed,
            format!("# Team notes\n\nKeep this.\n\n{block}\nAfter.\n")
        );

        let (appended, outcome) = merged(Some("# Ours"), &block);
        assert_eq!(outcome, Outcome::Written);
        assert_eq!(appended, format!("# Ours\n\n{block}"));
    }
}
