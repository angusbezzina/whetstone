//! AST enforcer: a raw tree-sitter query over the files in scope; every
//! `@match` capture is a violation.

use tree_sitter::{Query, QueryCursor, Tree};

use super::ArtifactFailure;
use crate::ast::{self, AstLang};

use super::files::FileSet;

/// The outcome of one query over a file set.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AstRun {
    pub files_checked: usize,
    pub failures: Vec<ArtifactFailure>,
    /// Languages the query compiled for.
    pub languages: Vec<&'static str>,
}

/// One AST rule's query and path scope for shared multi-rule evaluation.
pub struct AstQuerySpec<'a> {
    pub query: &'a str,
    pub language: Option<&'a str>,
    pub applies: &'a (dyn Fn(&str) -> bool + Sync),
}

struct CompiledSpec {
    queries: Vec<(AstLang, Query, u32)>,
    languages: Vec<&'static str>,
}

fn language_of(path: &str) -> Option<AstLang> {
    path.rsplit_once('.')
        .and_then(|(_, extension)| AstLang::from_extension(extension))
}

fn compile_spec(query: &str, language: Option<&str>) -> Result<CompiledSpec, String> {
    let languages = match language {
        Some(name) => vec![AstLang::from_str(name)
            .ok_or_else(|| format!("{name} is not a language the AST enforcer parses"))?],
        None => vec![AstLang::Rust, AstLang::TypeScript, AstLang::Python],
    };
    let mut queries = Vec::new();
    let mut errors = Vec::new();
    for lang in languages {
        match ast::compile_query(lang, query) {
            Ok(compiled) => {
                if let Some(match_index) = compiled.capture_index_for_name("match") {
                    queries.push((lang, compiled, match_index));
                }
            }
            Err(error) => errors.push(error),
        }
    }
    if queries.is_empty() {
        return Err(errors.join("; "));
    }
    let languages = queries.iter().map(|(lang, _, _)| lang.as_str()).collect();
    Ok(CompiledSpec { queries, languages })
}

fn collect_matches(
    cursor: &mut QueryCursor,
    query: &Query,
    match_index: u32,
    tree: &Tree,
    path: &str,
    source: &str,
    out: &mut Vec<ArtifactFailure>,
) {
    for found in cursor.matches(query, tree.root_node(), source.as_bytes()) {
        for capture in found.captures {
            if capture.index != match_index {
                continue;
            }
            let line = capture.node.start_position().row + 1;
            let text = source
                .get(capture.node.byte_range())
                .unwrap_or_default()
                .lines()
                .next()
                .unwrap_or_default()
                .trim()
                .chars()
                .take(160)
                .collect::<String>();
            out.push(ArtifactFailure {
                location: format!("{path}:{line}"),
                message: text,
            });
        }
    }
}

/// Run `query` over every file in `files` accepted by `applies`. With a named
/// language the query compiles once; without one it runs for each language
/// it compiles for. A query that compiles for no language is a configuration
/// error, never an empty pass.
pub fn run_query(
    files: &FileSet,
    query: &str,
    language: Option<&str>,
    applies: impl Fn(&str) -> bool,
) -> Result<AstRun, String> {
    let compiled = compile_spec(query, language)?;
    let mut run = AstRun {
        languages: compiled.languages,
        ..AstRun::default()
    };
    let mut cursor = QueryCursor::new();
    for path in files.paths() {
        if !applies(path) {
            continue;
        }
        let Some(lang) = language_of(path) else {
            continue;
        };
        let Some((_, query, match_index)) = compiled
            .queries
            .iter()
            .find(|(candidate, _, _)| *candidate == lang)
        else {
            continue;
        };
        let Some(bytes) = files.contents(path) else {
            continue;
        };
        let Ok(source) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let Some(tree) = ast::parse(lang, source) else {
            continue;
        };
        run.files_checked += 1;
        collect_matches(
            &mut cursor,
            query,
            *match_index,
            &tree,
            path,
            source,
            &mut run.failures,
        );
    }
    Ok(run)
}

/// Evaluate multiple AST queries in a single pass over `files`, reading and
/// parsing each in-scope file at most once per language and parallelizing
/// per-file parsing and matching under `jobs`. Returns results in `specs`
/// order, with each rule's findings in canonical `files.paths()` order —
/// identical to calling `run_query` for each rule with `jobs = 1`.
pub fn run_queries(
    files: &FileSet,
    specs: &[AstQuerySpec<'_>],
    jobs: usize,
) -> Vec<Result<AstRun, String>> {
    run_queries_with_parser(files, specs, jobs, &ast::parse)
}

fn run_queries_with_parser(
    files: &FileSet,
    specs: &[AstQuerySpec<'_>],
    jobs: usize,
    parse: &(impl Fn(AstLang, &str) -> Option<Tree> + Sync),
) -> Vec<Result<AstRun, String>> {
    if specs.is_empty() {
        return Vec::new();
    }
    let compiled_specs = specs
        .iter()
        .map(|spec| compile_spec(spec.query, spec.language))
        .collect::<Vec<_>>();

    let mut work: Vec<(&str, AstLang, Vec<usize>)> = Vec::new();
    for path in files.paths() {
        let Some(lang) = language_of(path) else {
            continue;
        };
        let mut applicable = Vec::new();
        for (spec_idx, compiled) in compiled_specs.iter().enumerate() {
            let Ok(compiled) = compiled else {
                continue;
            };
            if compiled
                .queries
                .iter()
                .any(|(candidate, _, _)| *candidate == lang)
                && (specs[spec_idx].applies)(path)
            {
                applicable.push(spec_idx);
            }
        }
        if !applicable.is_empty() {
            work.push((path, lang, applicable));
        }
    }

    let per_file = crate::execution::run_in_parallel(&work, jobs, |(path, lang, applicable)| {
        let bytes = files.contents(path)?;
        let source = std::str::from_utf8(&bytes).ok()?;
        let tree = parse(*lang, source)?;
        let mut cursor = QueryCursor::new();
        let mut hits = Vec::with_capacity(applicable.len());
        for &spec_idx in applicable {
            let Ok(compiled) = &compiled_specs[spec_idx] else {
                continue;
            };
            let Some((_, query, match_index)) = compiled
                .queries
                .iter()
                .find(|(candidate, _, _)| candidate == lang)
            else {
                continue;
            };
            let mut failures = Vec::new();
            collect_matches(
                &mut cursor,
                query,
                *match_index,
                &tree,
                path,
                source,
                &mut failures,
            );
            hits.push((spec_idx, failures));
        }
        Some(hits)
    });

    let mut results = compiled_specs
        .into_iter()
        .map(|compiled| match compiled {
            Ok(compiled) => Ok(AstRun {
                files_checked: 0,
                failures: Vec::new(),
                languages: compiled.languages,
            }),
            Err(error) => Err(error),
        })
        .collect::<Vec<_>>();

    for file_hits in per_file.into_iter().flatten() {
        for (spec_idx, failures) in file_hits {
            if let Ok(run) = &mut results[spec_idx] {
                run.files_checked += 1;
                run.failures.extend(failures);
            }
        }
    }

    results
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::gates::files::Source;

    #[test]
    fn a_query_reports_each_match_with_its_location() {
        let files = FileSet::from_contents(
            Source::Staged,
            BTreeMap::from([
                (
                    "src/lib.rs".to_string(),
                    b"fn a() { x.unwrap(); }\nfn b() { y.expect(\"why\"); }\n".to_vec(),
                ),
                ("README.md".to_string(), b"x.unwrap()".to_vec()),
            ]),
        );
        let run = run_query(
            &files,
            r#"(call_expression function: (field_expression field: (field_identifier) @m (#eq? @m "unwrap"))) @match"#,
            Some("rust"),
            |_| true,
        )
        .expect("run");
        assert_eq!(run.files_checked, 1);
        assert_eq!(run.failures.len(), 1);
        assert_eq!(run.failures[0].location, "src/lib.rs:1");
    }

    #[test]
    fn a_query_that_compiles_for_no_language_is_an_error() {
        let files = FileSet::default();
        assert!(run_query(&files, "(not_a_node) @match", None, |_| true).is_err());
        assert!(run_query(&files, "(identifier) @nomatch", Some("rust"), |_| true).is_err());
    }

    #[test]
    fn shared_pass_parses_each_file_once_and_matches_single_rule_results_across_languages() {
        let files = FileSet::from_contents(
            Source::WorkingTree,
            BTreeMap::from([
                (
                    "src/a.rs".to_string(),
                    b"fn a() { dbg!(1); todo!(); x.unwrap(); }\n".to_vec(),
                ),
                (
                    "src/b.rs".to_string(),
                    b"fn b() { unimplemented!(); }\n".to_vec(),
                ),
                (
                    "tests/t.rs".to_string(),
                    b"fn t() { dbg!(2); x.unwrap(); }\n".to_vec(),
                ),
                (
                    "web/a.ts".to_string(),
                    b"let x: any = 1;\nconsole.log(x);\n".to_vec(),
                ),
                (
                    "web/b.tsx".to_string(),
                    b"export const y: any = 2;\n".to_vec(),
                ),
                (
                    "py/a.py".to_string(),
                    b"print(1)\nx = [i for i in range(3)]\n".to_vec(),
                ),
                ("README.md".to_string(), b"dbg!(1) print(1) any\n".to_vec()),
            ]),
        );

        let all_files = |_: &str| true;
        let only_src = |p: &str| p.starts_with("src/");

        let specs = [
            // 3 Rust rules sharing src/*.rs and tests/t.rs
            AstQuerySpec {
                query: r#"((macro_invocation macro: (identifier) @n) @match (#eq? @n "dbg"))"#,
                language: Some("rust"),
                applies: &all_files,
            },
            AstQuerySpec {
                query: r#"((macro_invocation macro: (identifier) @n) @match (#match? @n "^(todo|unimplemented)$"))"#,
                language: Some("rust"),
                applies: &only_src,
            },
            AstQuerySpec {
                query: r#"(call_expression function: (field_expression field: (field_identifier) @m (#eq? @m "unwrap"))) @match"#,
                language: Some("rust"),
                applies: &only_src,
            },
            // 2 TypeScript rules sharing web/*
            AstQuerySpec {
                query: r#"((predefined_type) @match (#eq? @match "any"))"#,
                language: Some("typescript"),
                applies: &all_files,
            },
            AstQuerySpec {
                query: r#"(call_expression function: (member_expression object: (identifier) @o (#eq? @o "console"))) @match"#,
                language: Some("typescript"),
                applies: &all_files,
            },
            // 2 Python rules sharing py/a.py
            AstQuerySpec {
                query: r#"((call function: (identifier) @n) @match (#eq? @n "print"))"#,
                language: Some("python"),
                applies: &all_files,
            },
            AstQuerySpec {
                query: r#"((list_comprehension) @match)"#,
                language: None,
                applies: &all_files,
            },
            // An invalid query must still error without blocking valid rules.
            AstQuerySpec {
                query: "(not_a_node) @match",
                language: Some("rust"),
                applies: &all_files,
            },
        ];

        let expected = specs
            .iter()
            .map(|spec| run_query(&files, spec.query, spec.language, |p| (spec.applies)(p)))
            .collect::<Vec<_>>();

        for jobs in [1, 2, 4, 8] {
            let parse_calls = AtomicUsize::new(0);
            let actual = run_queries_with_parser(&files, &specs, jobs, &|lang, src| {
                parse_calls.fetch_add(1, Ordering::Relaxed);
                ast::parse(lang, src)
            });
            // 6 in-scope source files (3 Rust + 2 TS + 1 Python; README.md ignored),
            // each parsed exactly once across all 8 rules.
            assert_eq!(
                parse_calls.load(Ordering::Relaxed),
                6,
                "expected 6 parses for jobs={jobs}"
            );
            assert_eq!(actual, expected, "mismatch for jobs={jobs}");
        }
    }
}
