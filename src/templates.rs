//! Rule templates: parameterised rules kept as data in
//! `assets/templates/templates.json`. A template fills in a rule's
//! statement, enforcer, paths and a flag and a pass example from its
//! parameters, so the draft is proven or refused by the rule's own fixtures
//! like any other. Nothing here infers anything: a placeholder is replaced
//! by the parameter's text, escaped for where it lands.
//!
//! Placeholders name a template parameter (or `from_dir`, `paths_dir`):
//! `{name}` is the text as given, `{name:regex}` a literal regular
//! expression inside a query string, `{name:string}` the text inside a query
//! string, `{name:shell}` the text inside single quotes, `{name:over}` text
//! one byte longer than the number the parameter gives (for an example that
//! must exceed a size), `{name?}` the text or nothing, and `{name?:...}` the
//! clause when the parameter is given.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::domain::{Enforcer, ExampleVerdict, Exclusion, RuleExample};

const DATA: &str = include_str!("../assets/templates/templates.json");

#[derive(Debug, Clone, Deserialize)]
struct Catalogue {
    templates: Vec<Template>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub help: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct LanguageForm {
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    flag: Option<String>,
    #[serde(default)]
    pass: Option<String>,
    /// Per item kind (naming): the query, flag and pass input.
    #[serde(default)]
    kinds: BTreeMap<String, String>,
    #[serde(default)]
    flags: BTreeMap<String, String>,
    #[serde(default)]
    passes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
struct ScriptForm {
    path: String,
    command: String,
    text: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Template {
    name: String,
    summary: String,
    params: Vec<Param>,
    statement: String,
    rationale: String,
    #[serde(default)]
    paths: Vec<String>,
    #[serde(default)]
    languages: BTreeMap<String, LanguageForm>,
    #[serde(default)]
    script: Option<ScriptForm>,
    #[serde(default)]
    flag: Option<String>,
    #[serde(default)]
    pass: Option<String>,
    /// The parameter whose glob the rule's scope is; a pass example outside
    /// it proves the scope.
    #[serde(default)]
    scope_example: Option<String>,
    /// Name the examples' file after a path the scope glob matches (a
    /// guidance glob such as `docs/**/*.md`), not `example.txt` beside it.
    #[serde(default)]
    example_in_scope: bool,
}

/// A template as `wh change --template list` shows it.
#[derive(Debug, Clone, Serialize)]
pub struct TemplateInfo {
    pub name: String,
    pub summary: String,
    pub params: Vec<Param>,
    pub languages: Vec<String>,
    pub command: String,
}

/// What a template drafts.
#[derive(Debug, Clone, Serialize)]
pub struct Expanded {
    pub template: String,
    pub record_id: String,
    pub statement: String,
    pub rationale: String,
    pub enforcer: Enforcer,
    pub paths: Vec<String>,
    pub exclude: Option<Vec<Exclusion>>,
    pub examples: Vec<RuleExample>,
    /// Files the template writes beside the rule: `(path, text)`.
    pub files: Vec<(String, String)>,
}

fn catalogue() -> Catalogue {
    serde_json::from_str(DATA).expect("the built-in templates are valid JSON")
}

/// Every template, for `wh change --template list` and the page.
pub fn list() -> Vec<TemplateInfo> {
    catalogue()
        .templates
        .into_iter()
        .map(|template| TemplateInfo {
            command: format!(
                "wh change --template {} {} --preview",
                template.name,
                template
                    .params
                    .iter()
                    .filter(|param| param.required)
                    .map(|param| format!("--param {}=<{}>", param.name, param.name))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            name: template.name,
            summary: template.summary,
            params: template.params,
            languages: template.languages.keys().cloned().collect(),
        })
        .collect()
}

/// `k=v` pairs, refusing one without `=` or a repeated key.
pub fn parse_params(pairs: &[String]) -> Result<BTreeMap<String, String>, String> {
    let mut params = BTreeMap::new();
    for pair in pairs {
        let (key, value) = pair
            .split_once('=')
            .ok_or_else(|| format!("--param {pair}: give it as name=value"))?;
        let key = key.trim().to_string();
        if params.insert(key.clone(), value.to_string()).is_some() {
            return Err(format!("--param {key} is given twice"));
        }
    }
    Ok(params)
}

fn extension(language: &str) -> &'static str {
    match language {
        "rust" => "rs",
        "typescript" => "ts",
        _ => "py",
    }
}

/// The directory part of a glob: everything before its first wildcard.
fn glob_dir(glob: &str) -> String {
    let before = glob.split(['*', '?', '[', '{']).next().unwrap_or_default();
    let dir = if glob.contains(['*', '?', '[', '{']) {
        before
    } else {
        // A plain path: a file names its directory, a directory itself.
        match before.rsplit_once('/') {
            Some((dir, last)) if last.contains('.') => dir,
            _ => before,
        }
    };
    dir.trim_matches('/').to_string()
}

fn query_string(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Replace the placeholders that name `values`; anything else is left as
/// written (a shell's `${VAR}`, a brace in source text).
fn fill(text: &str, values: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let name_len = after
            .find(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
            .unwrap_or(after.len());
        let name = &after[..name_len];
        let known = !name.is_empty() && values.contains_key(name);
        let tail = &after[name_len..];
        if !known {
            out.push('{');
            rest = after;
            continue;
        }
        let value = values[name].as_str();
        if let Some(clause) = tail.strip_prefix("?:") {
            // The clause runs to its matching brace.
            let mut depth = 1;
            let mut end = clause.len();
            for (index, character) in clause.char_indices() {
                match character {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = index;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if !value.is_empty() {
                out.push_str(&fill(&clause[..end], values));
            }
            rest = clause.get(end + 1..).unwrap_or_default();
            continue;
        }
        let (shown, consumed) = if tail.starts_with('}') {
            (value.to_string(), 1)
        } else if tail.starts_with("?}") {
            (value.to_string(), 2)
        } else if let Some(modifier) = tail.strip_prefix(':') {
            let end = modifier.find('}').unwrap_or(modifier.len());
            let shown = match &modifier[..end] {
                "regex" => query_string(&regex::escape(value)),
                "string" => query_string(value),
                "shell" => value.replace('\'', "'\\''"),
                "over" => over(value),
                _ => value.to_string(),
            };
            (shown, end + 2)
        } else {
            out.push('{');
            rest = after;
            continue;
        };
        out.push_str(&shown);
        rest = &tail[consumed.min(tail.len())..];
    }
    out.push_str(rest);
    out
}

/// The most bytes `{name:over}` writes.
const MAX_OVER: usize = 64 * 1024;

/// Lines of text one byte longer than `value` bytes, or the value itself
/// when it is not a number within [`MAX_OVER`].
fn over(value: &str) -> String {
    let Some(limit) = value
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|limit| *limit < MAX_OVER)
    else {
        return value.to_string();
    };
    let line = "Guidance that runs past its budget.\n";
    line.repeat(limit / line.len() + 1)
}

/// A file path `glob` matches: its first brace alternative, with `**/`
/// dropped and each `*` named `example`.
fn example_in(glob: &str) -> String {
    let first = crate::domain::first_alternative(glob);
    let path = first
        .split('/')
        .filter(|segment| *segment != "**")
        .map(|segment| match segment {
            "*" => "example".to_string(),
            _ => segment.replace('*', "example").replace('?', "x"),
        })
        .collect::<Vec<_>>()
        .join("/");
    if path.is_empty() {
        "example.md".to_string()
    } else {
        path
    }
}

fn slug(text: &str) -> String {
    let mut slug = text
        .to_ascii_lowercase()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect::<String>();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    slug.trim_matches('-').chars().take(40).collect()
}

/// The rule `name` drafts from `params`, or what is missing.
pub fn expand(
    name: &str,
    params: &BTreeMap<String, String>,
    record_id: Option<&str>,
) -> Result<Expanded, String> {
    let catalogue = catalogue();
    let Some(template) = catalogue
        .templates
        .iter()
        .find(|template| template.name == name)
    else {
        return Err(format!(
            "{name} is not a template; the templates are {} (wh change --template list).",
            catalogue
                .templates
                .iter()
                .map(|template| template.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    };
    let unknown = params
        .keys()
        .filter(|key| !template.params.iter().any(|param| &param.name == *key))
        .cloned()
        .collect::<Vec<_>>();
    if !unknown.is_empty() {
        return Err(format!(
            "The {name} template takes no {} parameter; it takes {}.",
            unknown.join(", "),
            template
                .params
                .iter()
                .map(|param| param.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let missing = template
        .params
        .iter()
        .filter(|param| {
            param.required
                && params
                    .get(&param.name)
                    .map_or(true, |value| value.trim().is_empty())
        })
        .map(|param| format!("--param {}=<{}>", param.name, param.help))
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        return Err(format!("The {name} template needs {}.", missing.join(", ")));
    }
    let mut values = template
        .params
        .iter()
        .map(|param| {
            (
                param.name.clone(),
                params
                    .get(&param.name)
                    .cloned()
                    .or_else(|| param.default.clone())
                    .unwrap_or_default(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let scope_glob = template
        .scope_example
        .as_ref()
        .and_then(|param| values.get(param))
        .cloned()
        .unwrap_or_default();
    let dir = glob_dir(&scope_glob);
    values.insert("from_dir".into(), dir.clone());
    values.insert("paths_dir".into(), dir.clone());
    let language = values.get("language").cloned().unwrap_or_default();
    let at = |file: &str| {
        if dir.is_empty() {
            file.to_string()
        } else {
            format!("{dir}/{file}")
        }
    };
    let (enforcer, flag, pass, example_path, files) = match &template.script {
        Some(script) => {
            let path = fill(&script.path, &values);
            (
                Enforcer::Validator {
                    command: fill(&script.command, &values),
                },
                fill(template.flag.as_deref().unwrap_or_default(), &values),
                fill(template.pass.as_deref().unwrap_or_default(), &values),
                if template.example_in_scope {
                    example_in(&scope_glob)
                } else {
                    at("example.txt")
                },
                vec![(path, fill(&script.text, &values))],
            )
        }
        None => {
            let Some(form) = template.languages.get(&language) else {
                return Err(format!(
                    "The {name} template is written for {}; --param language={language} is not one.",
                    template.languages.keys().cloned().collect::<Vec<_>>().join(", ")
                ));
            };
            let (query, flag, pass) = if form.kinds.is_empty() {
                (
                    form.query.clone().unwrap_or_default(),
                    form.flag.clone().unwrap_or_default(),
                    form.pass.clone().unwrap_or_default(),
                )
            } else {
                let kind = values.get("kind").cloned().unwrap_or_default();
                let Some(query) = form.kinds.get(&kind) else {
                    return Err(format!(
                        "--param kind={kind}: the {name} template knows {}.",
                        form.kinds.keys().cloned().collect::<Vec<_>>().join(", ")
                    ));
                };
                (
                    query.clone(),
                    form.flags.get(&kind).cloned().unwrap_or_default(),
                    form.passes.get(&kind).cloned().unwrap_or_default(),
                )
            };
            (
                Enforcer::Ast {
                    query: fill(&query, &values),
                    language: Some(language.clone()),
                },
                fill(&flag, &values),
                fill(&pass, &values),
                at(&format!("example.{}", extension(&language))),
                Vec::new(),
            )
        }
    };
    let mut examples = vec![
        RuleExample {
            input: flag.clone(),
            expected: ExampleVerdict::Flag,
            reason: format!("The {name} template's flag example."),
            path: Some(example_path.clone()),
            fixture: None,
            escaped: None,
        },
        RuleExample {
            input: pass,
            expected: ExampleVerdict::Pass,
            reason: format!("The {name} template's pass example."),
            path: Some(example_path.clone()),
            fixture: None,
            escaped: None,
        },
    ];
    let outside = if dir.starts_with("outside") || example_path.starts_with("outside") {
        "elsewhere"
    } else {
        "outside"
    };
    let file = example_path.rsplit('/').next().unwrap_or("example");
    let outside_path = format!("{outside}/{file}");
    // The scope example proves the glob excludes something; a glob that
    // matches its path proves nothing and is left out.
    let scoped = !dir.is_empty()
        || (template.example_in_scope
            && !scope_glob.is_empty()
            && !crate::domain::entry_point_matches(&scope_glob, &outside_path));
    if scoped {
        examples.push(RuleExample {
            input: flag,
            expected: ExampleVerdict::Pass,
            reason: format!("Outside {scope_glob}, the rule does not apply."),
            path: Some(outside_path),
            fixture: None,
            escaped: None,
        });
    }
    let paths = template
        .paths
        .iter()
        .map(|path| fill(path, &values))
        .filter(|path| !path.trim().is_empty())
        .collect::<Vec<_>>();
    // A script would flag its own pattern in its own file.
    let exclude = template
        .script
        .as_ref()
        .map(|_| vec!["**/generated/**".into(), "whetstone/**".into()]);
    let id_hint = values
        .get("forbidden")
        .or_else(|| values.get("name"))
        .or_else(|| values.get("kind"))
        .cloned()
        .unwrap_or_default();
    Ok(Expanded {
        template: name.to_string(),
        record_id: record_id
            .map(str::to_string)
            .unwrap_or_else(|| match slug(&id_hint) {
                hint if hint.is_empty() => format!("rule.{name}"),
                hint => format!("rule.{name}-{hint}"),
            }),
        statement: fill(&template.statement, &values),
        rationale: fill(&template.rationale, &values),
        enforcer,
        paths,
        exclude,
        examples,
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    fn rule_of(expanded: &Expanded) -> crate::domain::Rule {
        crate::domain::Rule {
            schema: crate::domain::RULE_SCHEMA_V2.into(),
            tolerated: None,
            proof_allowance: None,
            review_by: None,
            review_note: None,
            campaign: None,
            statement: expanded.statement.clone(),
            rationale: expanded.rationale.clone(),
            strength: crate::domain::Strength::Should,
            enforcer: expanded.enforcer.clone(),
            examples: expanded.examples.clone(),
            source: crate::domain::RuleSource::owner(),
            paths: expanded.paths.clone(),
            exclude: expanded.exclude.clone(),
            mode: crate::domain::RuleMode::Tree,
            when_flagged: Default::default(),
        }
    }

    #[test]
    fn placeholders_fill_only_known_names_and_escape_for_where_they_land() {
        let values = params(&[("a", "x.y\"z"), ("b", ""), ("c", "it's")]);
        assert_eq!(fill("{a}", &values), "x.y\"z");
        assert_eq!(fill("{a:regex}", &values), "x\\\\.y\\\"z");
        assert_eq!(fill("{a:string}", &values), "x.y\\\"z");
        assert_eq!(fill("'{c:shell}'", &values), "'it'\\''s'");
        assert_eq!(fill("[{b?}]", &values), "[]");
        assert_eq!(fill("n{b?: under {b}}.", &values), "n.");
        assert_eq!(fill("n{a?: under {a}}.", &values), "n under x.y\"z.");
        assert_eq!(
            fill("${WH_PATHS:-} { Store }", &values),
            "${WH_PATHS:-} { Store }"
        );
    }

    #[test]
    fn every_ast_template_drafts_a_proven_rule_in_each_language() {
        for language in ["rust", "typescript", "python"] {
            for (name, given) in [
                (
                    "import-boundary",
                    vec![("from", "src/handlers/**"), ("forbidden", "storage")],
                ),
                ("forbidden-api", vec![("name", "eval"), ("paths", "src/**")]),
                (
                    "naming",
                    vec![
                        ("kind", "function"),
                        ("pattern", "^[a-z][a-z0-9_]*$"),
                        ("good", "parse_input"),
                        ("bad", "ParseInput"),
                    ],
                ),
                (
                    "naming",
                    vec![
                        ("kind", "type"),
                        ("pattern", "^[A-Z][A-Za-z0-9]*$"),
                        ("good", "Parser"),
                        ("bad", "parser_thing"),
                    ],
                ),
            ] {
                let mut given = given;
                given.push(("language", language));
                let expanded = expand(name, &params(&given), None)
                    .unwrap_or_else(|error| panic!("{name} {language}: {error}"));
                let report = crate::proof::run_ast(&expanded.record_id, &rule_of(&expanded));
                assert_eq!(
                    report.state,
                    crate::proof::ProofState::Proven,
                    "{name} {language}: {report:#?}\n{expanded:#?}"
                );
            }
        }
    }

    #[test]
    fn an_allowed_import_passes_the_boundary() {
        let expanded = expand(
            "import-boundary",
            &params(&[
                ("language", "rust"),
                ("from", "src/handlers/**"),
                ("forbidden", "storage"),
                ("allowed", "storage::interface"),
            ]),
            None,
        )
        .expect("expands");
        let mut rule = rule_of(&expanded);
        rule.examples.push(RuleExample {
            input: "use crate::storage::interface::Store;\n".into(),
            expected: ExampleVerdict::Pass,
            reason: "The interface is allowed.".into(),
            path: Some("src/handlers/a.rs".into()),
            fixture: None,
            escaped: None,
        });
        let report = crate::proof::run_ast("rule.x", &rule);
        assert_eq!(
            report.state,
            crate::proof::ProofState::Proven,
            "{report:#?}"
        );
    }

    #[test]
    fn an_unknown_template_or_a_missing_parameter_says_what_is_needed() {
        let unknown = expand("nope", &BTreeMap::new(), None).expect_err("unknown");
        assert!(
            unknown.contains("import-boundary, forbidden-api, naming, script"),
            "{unknown}"
        );
        let missing =
            expand("import-boundary", &params(&[("language", "rust")]), None).expect_err("missing");
        assert!(
            missing.contains("--param from=") && missing.contains("--param forbidden="),
            "{missing}"
        );
        let extra = expand(
            "forbidden-api",
            &params(&[("language", "rust"), ("name", "x"), ("colour", "red")]),
            None,
        )
        .expect_err("extra");
        assert!(extra.contains("no colour parameter"), "{extra}");
        assert_eq!(list().len(), 5);
    }

    #[test]
    fn the_prose_budget_example_lands_in_scope_and_runs_past_the_budget() {
        let expanded = expand(
            "prose-budget",
            &params(&[("paths", "{AGENTS.md,docs/**/*.md}"), ("bytes", "100")]),
            None,
        )
        .expect("expands");
        assert_eq!(
            expanded.enforcer,
            Enforcer::Validator {
                command: "sh whetstone/checks/prose-budget.sh 100".into()
            }
        );
        assert_eq!(expanded.paths, ["{AGENTS.md,docs/**/*.md}"]);
        let flag = &expanded.examples[0];
        assert_eq!(flag.path.as_deref(), Some("AGENTS.md"));
        assert!(flag.input.len() > 100);
        assert_eq!(
            expanded.examples[2].path.as_deref(),
            Some("outside/AGENTS.md")
        );
        assert!(expanded.statement.contains("over 100 bytes"));
        assert_eq!(example_in("docs/**/*.md"), "docs/example.md");
        assert_eq!(example_in(".agents/*.md"), ".agents/example.md");
        assert_eq!(over("12").len(), 36);
        assert_eq!(over("lots"), "lots");
    }
}
