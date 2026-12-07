//! The portable Skill, its references and the agent contract against the
//! real CLI: every `wh` invocation they document parses with clap (nothing
//! runs), and none names a top-level command outside the five.
//!
//! An invocation is an inline code span that starts with `wh`, or a line of
//! a fenced block that starts with `wh` (with its `\` continuations). Before
//! parsing, one rule turns a recipe into an argument list: every `<...>`
//! placeholder becomes `1` (valid as a number, an id, a path and a text),
//! and a bare `...` or `…` token is dropped. A trailing `# comment` is
//! ignored. A bare `wh <command>` names a command rather than running it, so
//! only its name is checked. A new recipe therefore needs no change here.

use std::path::Path;

/// The public surface, and the hidden runner the docs may name.
const PUBLIC: [&str; 5] = ["init", "dash", "change", "check", "explain"];
const HIDDEN: [&str; 1] = ["act"];

/// The documented invocations in one Markdown text, as written.
fn invocations(markdown: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut fenced = false;
    let mut pending: Option<String> = None;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            fenced = !fenced;
            pending = None;
            continue;
        }
        if fenced {
            let joined = match pending.take() {
                Some(head) => format!("{head} {trimmed}"),
                None if trimmed.starts_with("wh ") || trimmed == "wh" => trimmed.to_string(),
                None => continue,
            };
            match joined.strip_suffix('\\') {
                Some(head) => pending = Some(head.trim_end().to_string()),
                None => found.push(joined),
            }
            continue;
        }
        for (index, span) in line.split('`').enumerate() {
            if index % 2 == 1 && (span.starts_with("wh ") || span == "wh") {
                found.push(span.to_string());
            }
        }
    }
    found
}

/// A recipe as clap's argument list, by the one placeholder rule above.
fn arguments(recipe: &str) -> Vec<String> {
    let mut text = String::new();
    let mut rest = recipe;
    while let Some(start) = rest.find('<') {
        match rest[start..].find('>') {
            Some(end) => {
                text.push_str(&rest[..start]);
                text.push('1');
                rest = &rest[start + end + 1..];
            }
            None => break,
        }
    }
    text.push_str(rest);
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None::<char>;
    let mut started = false;
    for character in text.chars() {
        match (quote, character) {
            (Some(open), close) if open == close => quote = None,
            (Some(_), other) => word.push(other),
            (None, '\'' | '"') => {
                quote = Some(character);
                started = true;
            }
            (None, '#') if !started => break,
            (None, space) if space.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (None, other) => {
                word.push(other);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
        .into_iter()
        .filter(|word| word != "..." && word != "…")
        .collect()
}

/// Every problem with the invocations in one text: a recipe clap rejects,
/// or one that names a command outside the five.
fn problems(source: &str, markdown: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for recipe in invocations(markdown) {
        let words = arguments(&recipe);
        if let Some(command) = words.get(1).filter(|word| !word.starts_with('-')) {
            if !PUBLIC.contains(&command.as_str()) && !HIDDEN.contains(&command.as_str()) {
                problems.push(format!(
                    "{source}: `{recipe}` names `{command}`, not one of the five commands"
                ));
                continue;
            }
            if words.len() == 2 {
                continue;
            }
        }
        if let Err(error) = whetstone::cli_command().try_get_matches_from(&words) {
            problems.push(format!(
                "{source}: `{recipe}` does not parse as {words:?}: {}",
                error.render()
            ));
        }
    }
    problems
}

fn documents() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut documents = vec![(
        "skills/whetstone/SKILL.md".to_string(),
        std::fs::read_to_string(root.join("skills/whetstone/SKILL.md")).expect("the Skill"),
    )];
    let mut references = std::fs::read_dir(root.join("skills/whetstone/references"))
        .expect("the references")
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
        .collect::<Vec<_>>();
    references.sort();
    for path in references {
        documents.push((
            path.strip_prefix(root)
                .expect("under the root")
                .display()
                .to_string(),
            std::fs::read_to_string(&path).expect("a reference"),
        ));
    }
    documents.push((
        "src/contract.rs (the AGENTS.md block)".to_string(),
        whetstone::contract::block("main"),
    ));
    documents
}

#[test]
fn every_documented_invocation_parses_against_the_cli() {
    let mut count = 0;
    let mut all = Vec::new();
    for (source, text) in documents() {
        count += invocations(&text).len();
        all.extend(problems(&source, &text));
    }
    assert!(count >= 20, "the extractor found only {count} invocations");
    assert!(all.is_empty(), "{}", all.join("\n\n"));
}

#[test]
fn the_cli_exposes_exactly_the_five_commands() {
    let command = whetstone::cli_command();
    let visible = command
        .get_subcommands()
        .filter(|sub| !sub.is_hide_set())
        .map(|sub| sub.get_name().to_string())
        .collect::<Vec<_>>();
    assert_eq!(visible, PUBLIC);
    let hidden = command
        .get_subcommands()
        .filter(|sub| sub.is_hide_set())
        .map(|sub| sub.get_name().to_string())
        .collect::<Vec<_>>();
    assert_eq!(hidden, HIDDEN);
}

#[test]
fn a_stale_flag_or_a_sixth_command_fails() {
    let unknown_flag = "Run `wh explain --for <paths> --detail --json` first.";
    assert_eq!(problems("doc", unknown_flag).len(), 1);
    let sixth = "```bash\nwh deploy --json\n```\n";
    let found = problems("doc", sixth);
    assert_eq!(found.len(), 1);
    assert!(found[0].contains("not one of the five"), "{found:?}");
    let retired = "Then `wh sweep --json`.";
    assert_eq!(problems("doc", retired).len(), 1);
    let named = "The five: `wh init`, `wh explain`; never `wh deploy`.";
    assert_eq!(problems("doc", named).len(), 1);
    let continued =
        "```bash\nwh change --kind rule \\\n  --record-id <id> \\\n  --no-such-flag\n```\n";
    assert_eq!(problems("doc", continued).len(), 1);
}

#[test]
fn placeholders_quotes_and_comments_follow_the_one_rule() {
    assert_eq!(
        arguments("wh explain <fingerprint, id or purpose> --json"),
        ["wh", "explain", "1", "--json"]
    );
    assert_eq!(
        arguments("wh explain --for <path>... --json"),
        ["wh", "explain", "--for", "1...", "--json"]
    );
    assert_eq!(
        arguments("wh change --criterion-pass '1=<input> — <why>' --json   # runs nothing"),
        ["wh", "change", "--criterion-pass", "1=1 — 1", "--json"]
    );
    assert_eq!(
        arguments("wh change --kind rule ... --serves <id>"),
        ["wh", "change", "--kind", "rule", "--serves", "1"]
    );
}
