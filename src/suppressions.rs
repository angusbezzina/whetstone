//! Exact-code inline suppression scanner for `Enforcer::Lint` rules.
//!
//! Scans in-scope source files for native inline suppression directives anchored
//! to a rule's exact lint code—never broad regexes across arbitrary prose:
//! - Rust (`#[allow(...)]`, `#![allow(...)]`, `#[expect(...)]`, `#![expect(...)]`,
//!   `cfg_attr(..., allow(...))`)
//! - Python (`# noqa: ...`, `# ruff: noqa: ...`)
//! - JS/TS (`eslint-disable*`, `biome-ignore`)

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::domain::{Enforcer, Rule};
use crate::gates::FileSet;

/// Count exact-code inline suppressions for `rule` across in-scope files in `files`.
/// Returns `None` for non-lint rules.
pub fn count_in_fileset(rule: &Rule, files: &FileSet) -> Option<usize> {
    let Enforcer::Lint { code, .. } = &rule.enforcer else {
        return None;
    };
    let code = code.trim();
    if code.is_empty() {
        return Some(0);
    }
    let mut total = 0usize;
    for path in files.paths() {
        if !crate::coverage::in_scope(rule, path) {
            continue;
        }
        if let Some(bytes) = files.contents(path) {
            if let Ok(text) = std::str::from_utf8(bytes.as_ref()) {
                total += count_in_text(path, text, code);
            }
        }
    }
    Some(total)
}

/// Count exact-code inline suppressions for `rule` across the working repository.
/// Returns `None` for non-lint rules.
pub fn count_in_repo(project_root: &Path, rule: &Rule) -> Option<usize> {
    if !matches!(rule.enforcer, Enforcer::Lint { .. }) {
        return None;
    }
    let files = FileSet::repository(project_root)
        .unwrap_or_default()
        .retain(|path| !crate::wire::is_generated(path));
    count_in_fileset(rule, &files)
}

/// Count exact-code inline suppressions for `rule` at a committed Git revision
/// without touching the working tree (reads blobs via `git cat-file --batch`).
pub fn count_at_revision(project_root: &Path, rev: &str, rule: &Rule) -> Option<usize> {
    counts_at_revision(project_root, rev, &[rule])
        .into_iter()
        .next()
        .flatten()
}

fn is_scannable_extension(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "rs" | "py" | "pyi" | "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts"
    )
}

/// Count exact-code inline suppressions for each rule in `rules` at a
/// committed Git revision, sharing a single `git ls-tree` and a single
/// `git cat-file --batch` pass across all in-scope `Enforcer::Lint` rules.
/// Returns `None` for non-lint rules or when `rev` cannot be read.
pub fn counts_at_revision(project_root: &Path, rev: &str, rules: &[&Rule]) -> Vec<Option<usize>> {
    let mut results = vec![None; rules.len()];
    let mut active: Vec<(usize, &Rule, &str)> = Vec::new();
    for (idx, &rule) in rules.iter().enumerate() {
        let Enforcer::Lint { code, .. } = &rule.enforcer else {
            continue;
        };
        let code = code.trim();
        if code.is_empty() {
            results[idx] = Some(0);
        } else {
            active.push((idx, rule, code));
        }
    }
    if active.is_empty() {
        return results;
    }
    let Ok(listed) = Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["ls-tree", "-r", "--name-only", "-z", rev])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
    else {
        return results;
    };
    if !listed.status.success() {
        return results;
    }
    let mut paths: Vec<(String, Vec<usize>)> = Vec::new();
    for entry in listed
        .stdout
        .split(|b| *b == 0)
        .filter(|entry| !entry.is_empty())
    {
        let path = String::from_utf8_lossy(entry).into_owned();
        if crate::wire::is_generated(&path) || !is_scannable_extension(&path) {
            continue;
        }
        let matching: Vec<usize> = active
            .iter()
            .enumerate()
            .filter(|(_, (_, rule, _))| crate::coverage::in_scope(rule, &path))
            .map(|(active_idx, _)| active_idx)
            .collect();
        if !matching.is_empty() {
            paths.push((path, matching));
        }
    }
    if paths.is_empty() {
        for (idx, _, _) in active {
            results[idx] = Some(0);
        }
        return results;
    }
    let Ok(mut child) = Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["cat-file", "--batch"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return results;
    };
    let batch_input: String = paths
        .iter()
        .map(|(path, _)| format!("{rev}:{path}\n"))
        .collect();
    let writer = child.stdin.take().map(|mut stdin| {
        std::thread::spawn(move || {
            let _ = stdin.write_all(batch_input.as_bytes());
        })
    });
    let output = child.wait_with_output();
    if let Some(handle) = writer {
        let _ = handle.join();
    }
    let Ok(output) = output else {
        return results;
    };
    if !output.status.success() {
        return results;
    }
    let blobs = parse_cat_file_batch(&output.stdout, paths.len());
    let mut totals = vec![0usize; active.len()];
    for ((path, matching), blob) in paths.iter().zip(blobs) {
        if let Some(bytes) = blob {
            if let Ok(text) = std::str::from_utf8(&bytes) {
                for &active_idx in matching {
                    let (_, _, code) = active[active_idx];
                    totals[active_idx] += count_in_text(path, text, code);
                }
            }
        }
    }
    for (active_idx, (rule_idx, _, _)) in active.into_iter().enumerate() {
        results[rule_idx] = Some(totals[active_idx]);
    }
    results
}

fn parse_cat_file_batch(raw: &[u8], expected: usize) -> Vec<Option<Vec<u8>>> {
    let mut out = Vec::with_capacity(expected);
    let mut cursor = 0usize;
    while cursor < raw.len() && out.len() < expected {
        let Some(nl_rel) = raw[cursor..].iter().position(|&b| b == b'\n') else {
            break;
        };
        let header = &raw[cursor..cursor + nl_rel];
        cursor += nl_rel + 1;
        let header_str = String::from_utf8_lossy(header);
        if header_str.ends_with(" missing") {
            out.push(None);
            continue;
        }
        let parts: Vec<&str> = header_str.split_whitespace().collect();
        if parts.len() >= 3 {
            if let Ok(size) = parts[2].parse::<usize>() {
                if cursor + size <= raw.len() {
                    out.push(Some(raw[cursor..cursor + size].to_vec()));
                    cursor += size;
                    if cursor < raw.len() && raw[cursor] == b'\n' {
                        cursor += 1;
                    }
                    continue;
                }
            }
        }
        out.push(None);
    }
    out
}

/// Count exact-code inline suppressions for `code` in a single source file `path`.
pub fn count_in_text(path: &str, text: &str, code: &str) -> usize {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "rs" => count_rust(text, code),
        "py" | "pyi" => count_python(text, code),
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" => count_jsts(text, code),
        _ => 0,
    }
}

/// Count Rust `#[allow(...)]`, `#![allow(...)]`, `#[expect(...)]`, `#![expect(...)]`,
/// and `cfg_attr(..., allow(...))` directives naming `code` (with or without `clippy::`).
fn count_rust(text: &str, code: &str) -> usize {
    let target = code.trim();
    let bare = target.strip_prefix("clippy::").unwrap_or(target);
    let prefixed = format!("clippy::{bare}");

    // Strip line comments and string literals before scanning attributes so prose/strings never match.
    let cleaned = strip_rust_comments_and_strings(text);
    let bytes = cleaned.as_bytes();
    let mut count = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'#' {
            let mut j = i + 1;
            if j < bytes.len() && bytes[j] == b'!' {
                j += 1;
            }
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'[' {
                if let Some((attr_body, end)) = extract_balanced(&cleaned, j, b'[', b']') {
                    count += count_rust_attr_body(attr_body, target, bare, &prefixed);
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    count
}

fn count_rust_attr_body(body: &str, target: &str, bare: &str, prefixed: &str) -> usize {
    let mut count = 0usize;
    let mut pos = 0usize;
    let bytes = body.as_bytes();
    while pos < bytes.len() {
        for kw in ["allow", "expect"] {
            if body[pos..].starts_with(kw) {
                let before_ok =
                    pos == 0 || !(bytes[pos - 1].is_ascii_alphanumeric() || bytes[pos - 1] == b'_');
                let after = pos + kw.len();
                if before_ok {
                    let mut k = after;
                    while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                        k += 1;
                    }
                    if k < bytes.len() && bytes[k] == b'(' {
                        if let Some((inner, end)) = extract_balanced(body, k, b'(', b')') {
                            for item in inner.split(',') {
                                let token = item.split('=').next().unwrap_or("").trim();
                                // Ignore reason = "..." items in #[expect(..., reason = "...")]
                                if token == "reason" {
                                    continue;
                                }
                                if token == target || token == bare || token == prefixed {
                                    count += 1;
                                }
                            }
                            pos = end;
                            continue;
                        }
                    }
                }
            }
        }
        pos += 1;
    }
    count
}

fn extract_balanced(s: &str, open_idx: usize, open: u8, close: u8) -> Option<(&str, usize)> {
    let bytes = s.as_bytes();
    if bytes.get(open_idx) != Some(&open) {
        return None;
    }
    let mut depth = 0usize;
    for (idx, &b) in bytes.iter().enumerate().skip(open_idx) {
        if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
            if depth == 0 {
                return Some((&s[open_idx + 1..idx], idx + 1));
            }
        }
    }
    None
}

fn strip_rust_comments_and_strings(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    let mut block_depth = 0usize;
    while i < bytes.len() {
        if block_depth > 0 {
            if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                block_depth += 1;
                out.push_str("  ");
                i += 2;
            } else if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                block_depth -= 1;
                out.push_str("  ");
                i += 2;
            } else {
                out.push(if bytes[i] == b'\n' { '\n' } else { ' ' });
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                out.push(' ');
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            block_depth = 1;
            out.push_str("  ");
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            out.push(' ');
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    out.push_str("  ");
                    i += 2;
                    continue;
                }
                let ch = bytes[i];
                out.push(if ch == b'\n' { '\n' } else { ' ' });
                i += 1;
                if ch == b'"' {
                    break;
                }
            }
            continue;
        }
        // Preserve ASCII safely; non-ASCII bytes copied cleanly via char iterator fallback.
        if bytes[i].is_ascii() {
            out.push(bytes[i] as char);
            i += 1;
        } else if let Some(ch) = text[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Count Python `# noqa: CODE` and `# ruff: noqa: CODE` inline suppressions.
fn count_python(text: &str, code: &str) -> usize {
    let target = code.trim();
    let mut count = 0usize;
    for line in text.lines() {
        let Some(comment) = python_line_comment(line) else {
            continue;
        };
        let trimmed = comment.trim_start();
        let after_prefix = strip_prefix_ascii_ci(trimmed, "ruff:")
            .map(str::trim_start)
            .unwrap_or(trimmed);
        let Some(after_noqa) = strip_prefix_ascii_ci(after_prefix, "noqa") else {
            continue;
        };
        let after_noqa = after_noqa.trim_start();
        let Some(codes_part) = after_noqa.strip_prefix(':') else {
            // Bare `# noqa` without an explicit code is not an exact-code match.
            continue;
        };
        // Stop before a trailing comment (`# ...`) if any, and split on comma/whitespace.
        let codes_part = codes_part.split('#').next().unwrap_or(codes_part);
        for raw_token in codes_part.split(|c: char| c == ',' || c.is_ascii_whitespace()) {
            let token = raw_token.trim();
            if token.is_empty() {
                continue;
            }
            // Stop parsing codes once prose starts (tokens that aren't valid lint code chars).
            if !token
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                break;
            }
            if token.eq_ignore_ascii_case(target) {
                count += 1;
            }
        }
    }
    count
}

fn python_line_comment(line: &str) -> Option<&str> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut in_quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' | b'"' => in_quote = Some(b),
            b'#' => return Some(&line[i + 1..]),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Count JS/TS `eslint-disable*` and `biome-ignore` inline suppressions anchored to `code`.
fn count_jsts(text: &str, code: &str) -> usize {
    let target = code.trim();
    let mut count = 0usize;
    for comment in extract_jsts_comments(text) {
        let trimmed = comment.trim();
        // ESLint: eslint-disable-next-line, eslint-disable-line, eslint-disable
        for prefix in [
            "eslint-disable-next-line",
            "eslint-disable-line",
            "eslint-disable",
        ] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                if rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_whitespace()) {
                    // Everything before `--` is the comma/space-separated rule list.
                    let rules_part = rest.split("--").next().unwrap_or(rest);
                    for token in rules_part.split(|c: char| c == ',' || c.is_ascii_whitespace()) {
                        let token = token.trim();
                        if !token.is_empty() && token == target {
                            count += 1;
                        }
                    }
                    break;
                }
            }
        }
        // Biome: biome-ignore <lint/category/rule>: <explanation>
        if let Some(rest) = trimmed.strip_prefix("biome-ignore") {
            if rest.starts_with(|c: char| c.is_ascii_whitespace()) {
                let rule_part = rest
                    .trim_start()
                    .split(|c: char| c == ':' || c.is_ascii_whitespace())
                    .next()
                    .unwrap_or("")
                    .trim();
                if !rule_part.is_empty()
                    && (rule_part == target
                        || rule_part
                            .rsplit('/')
                            .next()
                            .is_some_and(|leaf| leaf == target))
                {
                    count += 1;
                }
            }
        }
    }
    count
}

fn extract_jsts_comments(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut comments = Vec::new();
    let mut i = 0usize;
    let mut in_quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            in_quote = Some(b);
            i += 1;
            continue;
        }
        if i + 1 < bytes.len() && b == b'/' && bytes[i + 1] == b'/' {
            let start = i + 2;
            i = start;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            comments.push(text[start..i].to_string());
            continue;
        }
        if i + 1 < bytes.len() && b == b'/' && bytes[i + 1] == b'*' {
            let start = i + 2;
            i = start;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            let end = i;
            if i + 1 < bytes.len() {
                i += 2;
            }
            comments.push(text[start..end].to_string());
            continue;
        }
        i += 1;
    }
    comments
}

fn strip_prefix_ascii_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_rust_allow_and_expect_without_prose_or_prefix_false_matches() {
        let src = r##"
#![allow(dead_code)]
#[allow(unused_variables, clippy::dead_code)]
#[expect(dead_code, reason = "legacy")]
#[cfg_attr(test, allow(dead_code))]
// #[allow(dead_code)] in a comment must not count
const S: &str = "#[allow(dead_code)] in a string must not count";
#[allow(dead_code_extra)]
fn f() {}
"##;
        assert_eq!(count_in_text("src/lib.rs", src, "dead_code"), 4);
        assert_eq!(count_in_text("src/lib.rs", src, "clippy::dead_code"), 4);
        assert_eq!(count_in_text("src/lib.rs", src, "unused_variables"), 1);
        assert_eq!(count_in_text("src/lib.rs", src, "unrelated_lint"), 0);
    }

    #[test]
    fn counts_python_noqa_exact_codes_only() {
        let src = r##"
import os  # noqa: F401
import sys  # ruff: noqa: E501, F401 # keep for side effect
x = "# noqa: F401 inside string"
# Just discussing F401 in a regular comment
y = 1  # noqa: F4010
z = 2  # noqa
"##;
        assert_eq!(count_in_text("app.py", src, "F401"), 2);
        assert_eq!(count_in_text("app.py", src, "E501"), 1);
        assert_eq!(count_in_text("app.py", src, "F4010"), 1);
        assert_eq!(count_in_text("app.py", src, "B006"), 0);
    }

    #[test]
    fn counts_eslint_and_biome_exact_codes_only() {
        let src = r#"
// eslint-disable-next-line no-explicit-any -- legacy bridge
/* eslint-disable @typescript-eslint/no-explicit-any, no-console */
// biome-ignore lint/suspicious/noExplicitAny: external SDK
const msg = "// eslint-disable-next-line no-explicit-any";
// Discussing no-explicit-any without a directive
// eslint-disable-next-line no-explicit-any-other
"#;
        assert_eq!(count_in_text("web/app.ts", src, "no-explicit-any"), 1);
        assert_eq!(
            count_in_text("web/app.ts", src, "@typescript-eslint/no-explicit-any"),
            1
        );
        assert_eq!(count_in_text("web/app.ts", src, "no-console"), 1);
        assert_eq!(count_in_text("web/app.ts", src, "noExplicitAny"), 1);
        assert_eq!(
            count_in_text("web/app.ts", src, "lint/suspicious/noExplicitAny"),
            1
        );
    }

    #[test]
    fn batched_counts_at_revision_match_individual_reads_across_multiple_lint_rules() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path();
        let git = |args: &[&str]| {
            let status = Command::new("git")
                .arg("-C")
                .arg(root)
                .args(args)
                .env("GIT_AUTHOR_NAME", "Test")
                .env("GIT_AUTHOR_EMAIL", "test@example.com")
                .env("GIT_COMMITTER_NAME", "Test")
                .env("GIT_COMMITTER_EMAIL", "test@example.com")
                .status()
                .expect("git");
            assert!(status.success(), "git {args:?} failed");
        };
        git(&["init", "--quiet"]);
        std::fs::create_dir_all(root.join("src")).expect("src");
        std::fs::create_dir_all(root.join("py")).expect("py");
        std::fs::write(
            root.join("src/lib.rs"),
            "#[allow(dead_code)]\n#[expect(unused_variables)]\nfn f() {}\n",
        )
        .expect("rs");
        std::fs::write(root.join("py/app.py"), "import os  # noqa: F401\n").expect("py");
        std::fs::write(root.join("README.md"), "#[allow(dead_code)]\n").expect("md");
        git(&["add", "."]);
        git(&["commit", "--quiet", "-m", "initial"]);

        let lint_rule = |tool: &str, code: &str, paths: &[&str]| -> Rule {
            serde_json::from_value(serde_json::json!({
                "schema": "whetstone.rule.v2",
                "statement": "Lint.",
                "rationale": "Because.",
                "strength": "must",
                "enforcer": {"kind": "lint", "tool": tool, "code": code},
                "paths": paths,
                "source": {"kind": "owner"},
            }))
            .expect("rule")
        };
        let non_lint: Rule = serde_json::from_value(serde_json::json!({
            "schema": "whetstone.rule.v2",
            "statement": "Test.",
            "rationale": "Because.",
            "strength": "must",
            "enforcer": {"kind": "test", "command": "true"},
            "source": {"kind": "owner"},
        }))
        .expect("rule");

        let r_dead = lint_rule("cargo clippy", "dead_code", &["src/**"]);
        let r_unused = lint_rule("cargo clippy", "unused_variables", &["src/**"]);
        let r_py = lint_rule("ruff check", "F401", &["py/**"]);
        let rules = [&r_dead, &non_lint, &r_unused, &r_py];

        let batched = counts_at_revision(root, "HEAD", &rules);
        assert_eq!(batched, vec![Some(1), None, Some(1), Some(1)]);
        for (rule, count) in rules.iter().zip(&batched) {
            assert_eq!(count_at_revision(root, "HEAD", rule), *count);
        }
        assert_eq!(
            counts_at_revision(root, "does-not-exist", &rules),
            vec![None, None, None, None]
        );
    }
}
