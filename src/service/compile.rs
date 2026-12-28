//! `wh change --from-text|--from-file|--from-finding`: turn a team's prose,
//! or a finding that keeps coming back, into probed rule drafts in
//! `whetstone/rulebook.json`. What names its enforcer is probed on this
//! repository and written as a draft a person accepts; what does not is
//! returned as needing an enforcer, with its prose kept, for the user's agent
//! to complete.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::json;

use crate::compile::{self, Candidate};
use crate::date::Date;
use crate::domain::{
    Batch, Enforcer, ExampleVerdict, ProseSource, RecordId, Rule, RuleExample, RuleSource,
    RuleSourceKind, Strength, RULE_SCHEMA_V2,
};
use crate::layout::ProjectLayout;
use crate::rulebook::{self, RuleEntry, Rulebook, RulebookError, RULEBOOK_PATH};

use super::change::{
    draft, given_allowance, probes_json, rulebook_unreadable, Probed, Probing, LACKS_PROOF,
};
use super::check::findings;
use super::command_line::{change_command, quote};
use super::{AllowanceField, ChangeKind, ChangeRequest, RuleFields, ServiceResponse, ServiceState};

/// Where the candidates came from, for rationales and provenance.
struct Origin {
    /// `CONTRIBUTING.md`, `the given text` or the finding.
    label: String,
    kind: RuleSourceKind,
    /// For a finding: the flagged line as `(path, text)`, kept as an example.
    flagged: Option<(String, String)>,
}

/// One prose input: a file named to `--from-file`, or the given text.
struct Input {
    /// The repository-relative path, or `the given text`.
    label: String,
    bytes: u64,
    /// The text, unless the input was skipped.
    text: Option<String>,
    /// Why the input was not read.
    skipped: Option<String>,
}

/// What one input yielded in this request.
#[derive(Default)]
struct Tally {
    candidates: usize,
    drafted: usize,
    not_validatable: usize,
    needs_enforcer: usize,
    already_covered: usize,
    lacks_proof: usize,
}

fn needs(request_id: String, question: String) -> ServiceResponse {
    let mut response = ServiceResponse::new(
        request_id,
        "change",
        ServiceState::NeedsInput,
        question.clone(),
    );
    response.blocking_questions = vec![question];
    response
}

pub(super) fn compile(
    layout: &ProjectLayout,
    request_id: String,
    request: &ChangeRequest,
) -> ServiceResponse {
    if request.kind.is_some_and(|kind| kind != ChangeKind::Rule) {
        return needs(
            request_id,
            "--from-text, --from-file and --from-finding draft rules; use them with --kind rule or alone.".into(),
        );
    }
    let root = layout.project_root();
    let book = match rulebook::load(root) {
        Ok(book) => book,
        Err(RulebookError::Missing) => {
            return needs(
                request_id,
                format!("{RULEBOOK_PATH} does not exist yet. Set the mission first: wh change --kind mission --content <text>."),
            )
        }
        Err(error) => return rulebook_unreadable(request_id, &error),
    };
    let (origins, inputs, unmatched, found) = if let Some(finding) = request.from_finding.as_deref()
    {
        match from_finding(layout, &book, finding, request.findings.as_deref()) {
            Ok((origin, candidates)) => {
                let input = Input {
                    label: origin.label.clone(),
                    bytes: 0,
                    text: None,
                    skipped: None,
                };
                let found = candidates
                    .into_iter()
                    .map(|candidate| (0, candidate))
                    .collect::<Vec<_>>();
                (vec![origin], vec![input], Vec::new(), found)
            }
            Err(question) => return needs(request_id, question),
        }
    } else {
        let (inputs, unmatched) = match read_inputs(root, request) {
            Ok(read) => read,
            Err(question) => return needs(request_id, question),
        };
        let origins = inputs
            .iter()
            .map(|input| Origin {
                label: input.label.clone(),
                kind: RuleSourceKind::Prose,
                flagged: None,
            })
            .collect::<Vec<_>>();
        let found = inputs
            .iter()
            .enumerate()
            .flat_map(|(index, input)| {
                input
                    .text
                    .as_deref()
                    .map(|text| compile::candidates(root, text))
                    .unwrap_or_default()
                    .into_iter()
                    .map(move |candidate| (index, candidate))
            })
            .collect::<Vec<_>>();
        (origins, inputs, unmatched, found)
    };
    let label = source_label(&inputs);
    if found.is_empty() {
        let skipped = inputs
            .iter()
            .filter_map(|input| {
                input
                    .skipped
                    .as_ref()
                    .map(|why| format!(" {} {why}.", input.label))
            })
            .collect::<String>();
        return needs(
            request_id,
            format!(
                "{label} holds no rule: no list item and no sentence that says must, never, should, avoid or prefer.{skipped}"
            ),
        );
    }
    // A bounded page of candidates per request, in a stable order (the
    // files as given, then line), so a continue offset is a plain index.
    let start = request.start_at.unwrap_or(1).max(1);
    if start > found.len() {
        return needs(
            request_id,
            format!(
                "{label} holds {} candidate(s); --start-at {start} is past the last one.",
                found.len()
            ),
        );
    }
    let end = (start - 1 + compile::MAX_CANDIDATES).min(found.len());
    let page = &found[start - 1..end];
    let remaining = found.len() - end;

    let allowance = match Date::today().and_then(|today| given_allowance(request, today)) {
        Ok(allowance) => allowance,
        Err(question) => return needs(request_id, question),
    };
    let review_by = match Date::today() {
        Ok(today) => today.plus_days(book.review_period()),
        Err(question) => return needs(request_id, question),
    };
    let mut after = book.clone();
    let mut taken = BTreeSet::new();
    let mut tallies = inputs.iter().map(|_| Tally::default()).collect::<Vec<_>>();
    let mut drafts = Vec::new();
    let mut probes = Vec::new();
    let mut unvalidated = Vec::new();
    let mut lacks_proof = Vec::new();
    let mut needs_enforcer = Vec::new();
    let mut already = Vec::new();
    for (index, candidate) in page {
        let origin = &origins[*index];
        let tally = &mut tallies[*index];
        tally.candidates += 1;
        let Some(enforcer) = candidate.enforcer.clone() else {
            let id = fresh_id(&after, &mut taken, &candidate.prose);
            needs_enforcer.push(needs_entry(candidate, origin, &id, None));
            tally.needs_enforcer += 1;
            continue;
        };
        let rule = rule_of(candidate, enforcer, origin);
        // Compiling the same prose again finds the rules it already wrote.
        if let Some(existing) = after.rules.iter().find(|entry| {
            entry.rule.statement == rule.statement && entry.rule.enforcer == rule.enforcer
        }) {
            already.push(json!({
                "file": origin.label,
                "line": candidate.line,
                "end_line": candidate.end_line,
                "prose": candidate.prose,
                "record_id": existing.id.as_str(),
            }));
            tally.already_covered += 1;
            continue;
        }
        // A sentence whose check a held rule already runs is not drafted
        // again under a second id; the rule that runs it is named.
        if let Some(existing) = after.rules.iter().find(|entry| {
            crate::retire::same_check(&entry.rule, &rule, &|script| {
                crate::retire::script_reads_rule_id(root, script)
            })
        }) {
            already.push(json!({
                "file": origin.label,
                "line": candidate.line,
                "end_line": candidate.end_line,
                "prose": candidate.prose,
                "record_id": existing.id.as_str(),
                "reason": format!("{} already runs this check", existing.id.as_str()),
            }));
            tally.already_covered += 1;
            continue;
        }
        // Prose that names a held rule's command or script is that rule's,
        // whatever paths each covers.
        if let Some(existing) = after
            .rules
            .iter()
            .find(|entry| crate::retire::same_enforcer(&entry.rule.enforcer, &rule.enforcer))
            .filter(|_| !matches!(rule.enforcer, Enforcer::Ast { .. }))
        {
            already.push(json!({
                "file": origin.label,
                "line": candidate.line,
                "end_line": candidate.end_line,
                "prose": candidate.prose,
                "record_id": existing.id.as_str(),
                "reason": format!("{} already runs this enforcer, on its own paths", existing.id.as_str()),
            }));
            tally.already_covered += 1;
            continue;
        }
        let id = fresh_id(&after, &mut taken, &candidate.prose);
        // A command the prose names is a suggestion: prose names commands
        // that are not checks (a dev server, a release step), so wh never
        // runs one it read without a person drafting it on purpose.
        if candidate.names_a_command() {
            needs_enforcer.push(needs_entry(candidate, origin, &id, Some(&rule.enforcer)));
            tally.needs_enforcer += 1;
            continue;
        }
        // A must rule without both examples is left out, not drafted: prose
        // and a finding seldom show what the rule must pass.
        if rule.lacks_proof() && allowance.is_none() {
            lacks_proof.push(json!({
                "file": origin.label,
                "line": candidate.line,
                "end_line": candidate.end_line,
                "prose": candidate.prose,
                "record_id": id.as_str(),
                "strength": candidate.strength.label(),
                "enforcer": rule.enforcer,
                "inferred": candidate.inferred,
                "paths": rule.paths,
                "reason": LACKS_PROOF,
                "next": draft_command(&id, &rule, origin),
            }));
            tally.lacks_proof += 1;
            continue;
        }
        let rule = Rule {
            proof_allowance: allowance.clone().filter(|_| rule.lacks_proof()),
            ..rule
        }
        .to_decide_by(review_by);
        let report = crate::probe::probe(layout, &id, &rule);
        let summary = json!({
            "file": origin.label,
            "line": candidate.line,
            "end_line": candidate.end_line,
            "prose": candidate.prose,
            "record_id": id.as_str(),
            "strength": candidate.strength.label(),
            "enforcer": rule.enforcer,
            "inferred": candidate.inferred,
            "paths": rule.paths,
            "probe": report,
        });
        if !report.validatable && !request.allow_unvalidated {
            unvalidated.push(summary);
            tally.not_validatable += 1;
            continue;
        }
        match RuleEntry::new(id.clone(), rule.clone()) {
            Ok(entry) => after.rules.push(entry),
            Err(error) => return rulebook_unreadable(request_id, &error),
        }
        probes.push(Probed { id, rule, report });
        drafts.push(summary);
        tally.drafted += 1;
    }
    let continue_command = (remaining > 0).then(|| continue_command(request, end + 1));
    let files = inputs
        .iter()
        .zip(&tallies)
        .map(|(input, tally)| {
            let mut entry = json!({
                "path": input.label,
                "bytes": input.bytes,
                "candidates": tally.candidates,
                "drafted": tally.drafted,
                "not_validatable": tally.not_validatable,
                "needs_enforcer": tally.needs_enforcer,
                "already_covered": tally.already_covered,
            });
            if tally.lacks_proof > 0 {
                entry["lacks_proof"] = json!(tally.lacks_proof);
            }
            if let Some(why) = &input.skipped {
                entry["skipped"] = json!(why);
            }
            entry
        })
        .collect::<Vec<_>>();
    let mut summary = format!(
        "{} rule(s) found in {label}: {} probed draft(s) {}, {} not validatable here, {} need an enforcer, {} already in the rulebook. Nothing takes force until a person accepts it.",
        page.len(),
        drafts.len(),
        if request.preview { "would be written" } else { "written" },
        unvalidated.len(),
        needs_enforcer.len(),
        already.len()
    );
    if !lacks_proof.is_empty() {
        summary.push_str(&format!(
            " {} left out because {LACKS_PROOF} (data.lacks_proof[].next drafts each; --unproven-until <YYYY-MM-DD> --unproven-reason <why> lets them block unproven until then).",
            lacks_proof.len()
        ));
    }
    if continue_command.is_some() {
        summary.push_str(&format!(
            " {remaining} more candidate(s) follow, from candidate {}: data.continue is the command that goes on.",
            end + 1
        ));
    }
    let skipped = inputs
        .iter()
        .filter(|input| input.skipped.is_some())
        .count();
    if skipped > 0 {
        summary.push_str(&format!(" {skipped} file(s) skipped (data.files)."));
    }
    let data = |written: bool| {
        let mut data = json!({
            "source": label,
            "path": RULEBOOK_PATH,
            "candidates": page.len(),
            "found": found.len(),
            "start_at": start,
            "remaining": remaining,
            "continue": continue_command,
            "files": files,
            "unmatched": unmatched,
            "drafts": drafts,
            "not_validatable": unvalidated,
            "needs_enforcer": needs_enforcer,
            "already": already,
            "preview_only": request.preview,
            "written": written,
        });
        if !lacks_proof.is_empty() {
            data["lacks_proof"] = json!(lacks_proof);
        }
        data
    };
    if drafts.is_empty() {
        let mut response =
            ServiceResponse::new(request_id, "change", ServiceState::NeedsInput, summary);
        response.blocking_questions =
            vec!["Name an enforcer for each rule that needs one, then draft it with wh change --kind rule.".into()];
        if !lacks_proof.is_empty() {
            response.blocking_questions.push(
                "Give each rule left out for lack of proof a flag and a pass example (data.lacks_proof[].next).".into(),
            );
        }
        response.permitted_actions = lacks_proof
            .iter()
            .filter_map(|entry| entry["next"].as_str().map(str::to_owned))
            .chain(continue_command.clone())
            .collect();
        response.data = data(false);
        return response;
    }
    let (_, mut response, probed) = match draft(
        root,
        request_id,
        request.preview,
        &after,
        Probing {
            allow_unvalidated: request.allow_unvalidated,
            known: &probes,
            repeat: None,
        },
        summary.clone(),
        summary,
    ) {
        Ok(drafted) => drafted,
        Err(response) => return *response,
    };
    response.permitted_actions = vec![
        "wh change --accept (a person accepts the drafts, which commits the file)".into(),
        "wh change --withdraw".into(),
        "for each needs_enforcer entry: name an enforcer and draft it with wh change --kind rule"
            .into(),
    ];
    if let Some(command) = &continue_command {
        response.permitted_actions.push(command.clone());
    }
    super::change::set_data(&mut response, data(!request.preview));
    response.data["probes"] = probes_json(&probed);
    response
}

/// The command that drafts a rule left out for lack of proof, with its
/// missing examples to fill in.
fn draft_command(id: &RecordId, rule: &Rule, origin: &Origin) -> Option<String> {
    let reads_text = matches!(rule.enforcer, Enforcer::Ast { .. }) || rule.enforcer.is_script();
    let command = change_command(&ChangeRequest {
        kind: Some(ChangeKind::Rule),
        record_id: Some(id.as_str().to_string()),
        content: Some(rule.statement.clone()),
        rationale: Some(rule.rationale.clone()),
        source_prose: (origin.kind == RuleSourceKind::Prose && origin.label != GIVEN_TEXT)
            .then(|| rule.source.reference.clone())
            .flatten(),
        rule: Some(Box::new(RuleFields {
            strength: Some(rule.strength),
            enforcer: Some(rule.enforcer.clone()),
            paths: (!rule.paths.is_empty()).then(|| rule.paths.clone()),
            examples: (reads_text && !rule.examples.is_empty()).then(|| rule.examples.clone()),
            ..RuleFields::default()
        })),
        ..ChangeRequest::default()
    })?;
    Some(format!(
        "{command} {}",
        crate::proof::example_flags(rule, false)
    ))
}

/// A candidate that needs an enforcer, or (with `suggested`) whose
/// enforcer is a command the prose names, which a person drafts on purpose.
fn needs_entry(
    candidate: &Candidate,
    origin: &Origin,
    id: &RecordId,
    suggested: Option<&Enforcer>,
) -> serde_json::Value {
    let paths = candidate
        .paths
        .iter()
        .map(|path| format!(" --path {}", quote(path)))
        .collect::<String>();
    let source = format!(
        " --source-prose {}",
        quote(&prose_reference(&origin.label, candidate))
    );
    let source = if origin.kind == RuleSourceKind::Prose && origin.label != GIVEN_TEXT {
        source
    } else {
        String::new()
    };
    let enforcer = match suggested {
        Some(Enforcer::Test { command }) => format!(
            " --test {} --flag-fixture <dir> --pass-fixture <dir>",
            quote(command)
        ),
        Some(Enforcer::Validator { command }) => format!(
            " --validator {} --flag-fixture <dir> --pass-fixture <dir>",
            quote(command)
        ),
        _ => " --ast '<query with @match>' --language <rust|typescript|python> --flag-example '<code it must flag>' --flag-path <file> --pass-example '<code it must pass>' --pass-path <file>".to_string(),
    };
    let preview = format!(
        "wh change --kind rule --record-id {} --content {} --rationale <why> --strength {}{paths}{source}{enforcer} --preview",
        id.as_str(),
        quote(&candidate.prose),
        candidate.strength.label()
    );
    let mut entry = json!({
        "file": origin.label,
        "line": candidate.line,
        "end_line": candidate.end_line,
        "prose": candidate.prose,
        "strength": candidate.strength.label(),
        "paths": candidate.paths,
        "suggested_record_id": id.as_str(),
        "examples": {"flag": [], "pass": []},
        "templates": crate::templates::list()
            .into_iter()
            .map(|template| json!({
                "name": template.name,
                "summary": template.summary,
                "params": template.params,
                "preview": format!("{} --record-id {}", template.command, id.as_str()),
            }))
            .collect::<Vec<_>>(),
        "preview": preview,
        "next": format!(
            "Give it an enforcer and a flag and a pass example, then preview until both hold and the repository's matches are the ones intended: {preview}. A template may fit (templates[].preview). A sentence that holds several checks becomes several narrow should rules, each with --serves <principle id>. When no lint code or AST query fits, write a script under whetstone/checks (see whetstone/checks/README.md); only for judgement left after splitting out mechanical checks, draft a should rubric (--rubric-scope and 3-7 --criterion questions with pass/flag examples)."
        ),
    });
    if let Some(enforcer) = suggested {
        entry["suggested_enforcer"] = json!(enforcer);
        entry["inferred"] = json!(candidate.inferred);
        entry["reason"] = json!(
            "The prose names this command; wh never runs a command it read in prose. If it is the check, draft it with preview and a flag and a pass fixture."
        );
    }
    entry
}

/// The label for what was compiled: one file's path, or the paths joined.
fn source_label(inputs: &[Input]) -> String {
    match inputs {
        [one] => one.label.clone(),
        _ => inputs
            .iter()
            .map(|input| input.label.as_str())
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// The same request from candidate `start` (1-based) on.
fn continue_command(request: &ChangeRequest, start: usize) -> String {
    let mut command = vec!["wh".to_string(), "change".to_string()];
    if request.kind == Some(ChangeKind::Rule) {
        command.extend(["--kind".into(), "rule".into()]);
    }
    if let Some(text) = &request.from_text {
        command.extend(["--from-text".into(), quote(text)]);
    }
    for file in &request.from_file {
        command.extend(["--from-file".into(), quote(file)]);
    }
    if request.allow_unvalidated {
        command.push("--allow-unvalidated".into());
    }
    if let Some(AllowanceField::Given(allowance)) = request
        .rule
        .as_deref()
        .and_then(|fields| fields.proof_allowance.as_ref())
    {
        command.extend([
            "--unproven-until".into(),
            allowance.until.to_string(),
            "--unproven-reason".into(),
            quote(&allowance.reason),
        ]);
    }
    if request.preview {
        command.push("--preview".into());
    }
    command.extend(["--start-at".into(), start.to_string()]);
    command.join(" ")
}

const GIVEN_TEXT: &str = "the given text";

/// The prose to compile: the given text, or each file named, in order.
/// A glob is matched against the repository's tracked files. A file that
/// cannot be read whole is reported, never read in part.
fn read_inputs(root: &Path, request: &ChangeRequest) -> Result<(Vec<Input>, Vec<String>), String> {
    if let Some(text) = request.from_text.as_deref() {
        if text.trim().is_empty() {
            return Err("--from-text is empty.".into());
        }
        if text.len() > compile::MAX_INPUT_BYTES {
            return Err("--from-text is larger than 256 KiB; pass a file instead.".into());
        }
        return Ok((
            vec![Input {
                label: GIVEN_TEXT.into(),
                bytes: text.len() as u64,
                text: Some(text.to_string()),
                skipped: None,
            }],
            Vec::new(),
        ));
    }
    if request.from_file.is_empty() {
        return Err("Name the prose with --from-text or --from-file.".into());
    }
    let tracked = std::cell::OnceCell::new();
    let mut seen = BTreeSet::new();
    let mut inputs = Vec::new();
    let mut unmatched = Vec::new();
    for pattern in &request.from_file {
        let paths = if pattern.contains(['*', '?', '[', '{']) {
            let tracked = tracked.get_or_init(|| crate::guidance::tracked_files(root));
            let matched = tracked
                .iter()
                .filter(|path| crate::domain::entry_point_matches(pattern, path))
                .map(|path| root.join(path))
                .collect::<Vec<_>>();
            if matched.is_empty() {
                unmatched.push(pattern.clone());
            }
            matched
        } else {
            let path = Path::new(pattern);
            vec![if path.is_absolute() {
                path.to_path_buf()
            } else {
                root.join(path)
            }]
        };
        for full in paths {
            // A link and the file it points at are one input.
            let canonical = std::fs::canonicalize(&full).unwrap_or_else(|_| full.clone());
            if !seen.insert(canonical.clone()) {
                continue;
            }
            let shown = canonical
                .strip_prefix(std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()))
                .or_else(|_| full.strip_prefix(root))
                .unwrap_or(&full)
                .display()
                .to_string();
            inputs.push(read_input(&canonical, shown));
        }
    }
    if inputs.iter().all(|input| input.text.is_none()) {
        let mut reasons = inputs
            .iter()
            .filter_map(|input| {
                input
                    .skipped
                    .as_ref()
                    .map(|why| format!("{} {why}", input.label))
            })
            .collect::<Vec<_>>();
        reasons.extend(
            unmatched
                .iter()
                .map(|pattern| format!("{pattern} matches no tracked file")),
        );
        return Err(format!("No prose to compile: {}.", reasons.join("; ")));
    }
    Ok((inputs, unmatched))
}

fn read_input(full: &Path, label: String) -> Input {
    let skipped = |bytes: u64, why: String| Input {
        label: label.clone(),
        bytes,
        text: None,
        skipped: Some(why),
    };
    let metadata = match std::fs::metadata(full) {
        Ok(metadata) if metadata.is_file() => metadata,
        Ok(_) => return skipped(0, "is not a file".into()),
        Err(error) => return skipped(0, format!("could not be read: {error}")),
    };
    let bytes = metadata.len();
    if bytes > compile::MAX_INPUT_BYTES as u64 {
        return skipped(
            bytes,
            format!("is {bytes} bytes, larger than the 256 KiB a file may be; split it or name its parts"),
        );
    }
    match std::fs::read_to_string(full) {
        Ok(text) => Input {
            label,
            bytes,
            text: Some(text),
            skipped: None,
        },
        Err(error) => skipped(bytes, format!("is not text: {error}")),
    }
}

/// `path:line`, or `path:line-end` for prose over several lines.
fn prose_reference(label: &str, candidate: &Candidate) -> String {
    if candidate.end_line > candidate.line {
        format!("{label}:{}-{}", candidate.line, candidate.end_line)
    } else {
        format!("{label}:{}", candidate.line)
    }
}

/// A rule id the rulebook does not hold yet (nor its retired list), from the
/// prose's first words.
fn fresh_id(book: &Rulebook, taken: &mut BTreeSet<String>, prose: &str) -> RecordId {
    let slug = prose
        .to_ascii_lowercase()
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(6)
        .collect::<Vec<_>>()
        .join("-");
    let base = if slug.is_empty() {
        "rule.drafted".to_string()
    } else {
        format!("rule.{}", &slug[..slug.len().min(60)])
    };
    let held = |id: &RecordId| {
        book.rules.iter().any(|entry| entry.id == *id)
            || book.principles.iter().any(|entry| entry.id == *id)
            || book.retired.iter().any(|entry| entry.id == *id)
    };
    let mut candidate = base.clone();
    let mut counter = 1;
    loop {
        let free = RecordId::new(candidate.as_str())
            .ok()
            .filter(|id| !held(id) && !taken.contains(id.as_str()));
        if let Some(id) = free {
            taken.insert(id.as_str().to_string());
            return id;
        }
        counter += 1;
        candidate = format!("{base}-{counter}");
    }
}

fn rule_of(candidate: &Candidate, enforcer: Enforcer, origin: &Origin) -> Rule {
    let statement = candidate.prose.chars().take(500).collect::<String>();
    let reference = match origin.kind {
        RuleSourceKind::Prose => prose_reference(&origin.label, candidate),
        _ => origin.label.clone(),
    };
    // The sentence and where it was, so the line it replaces can be found
    // again; given text has no file to point at.
    let prose = (origin.kind == RuleSourceKind::Prose && origin.label != GIVEN_TEXT).then(|| {
        Box::new(ProseSource {
            path: origin.label.clone(),
            line: candidate.line,
            end_line: (candidate.end_line > candidate.line).then_some(candidate.end_line),
            text: candidate.prose.chars().take(2_000).collect(),
        })
    });
    Rule {
        schema: RULE_SCHEMA_V2.into(),
        tolerated: None,
        proof_allowance: None,
        review_by: None,
        review_note: None,
        campaign: None,
        statement: statement.clone(),
        rationale: match origin.kind {
            RuleSourceKind::Finding => format!(
                "Drafted from a recurring finding ({}): {}",
                origin.label, candidate.prose
            ),
            _ => format!("From {reference}: \"{statement}\""),
        },
        strength: candidate.strength,
        enforcer,
        examples: origin
            .flagged
            .iter()
            .map(|(path, text)| RuleExample {
                input: text.clone(),
                expected: ExampleVerdict::Flag,
                reason: format!("{} flagged this line.", origin.label),
                path: Some(path.clone()),
                fixture: None,
                escaped: None,
            })
            .collect(),
        source: RuleSource {
            kind: origin.kind,
            reference: Some(reference.chars().take(300).collect()),
            provenance: Vec::new(),
            prose,
        },
        paths: candidate.paths.clone(),
        when_flagged: Default::default(),
        exclude: None,
        mode: crate::domain::RuleMode::Tree,
    }
}

/// A candidate from a finding: the rule that raised it, narrowed to where it
/// keeps flagging and raised to must, with the flagged line as an example.
fn from_finding(
    layout: &ProjectLayout,
    book: &Rulebook,
    finding: &str,
    findings_file: Option<&Path>,
) -> Result<(Origin, Vec<Candidate>), String> {
    let root = layout.project_root();
    // A batched finding names a file or a crate; a crate narrows the rule
    // to its directory.
    let mut crate_directory = None;
    let (rule_id, location) = if let Some((rule, location)) = finding.split_once('@') {
        (rule.to_string(), location.to_string())
    } else if super::explain::looks_like_fingerprint(finding) {
        let fingerprint = super::explain::normalize(finding);
        let found = super::explain::from_findings_file(root, findings_file, &fingerprint)?
            .or_else(|| super::explain::recompute(root, book, &fingerprint))
            .ok_or_else(|| format!("No rule here produces the finding {fingerprint}."))?;
        let subject = |found: &str| {
            if findings::batch_of(found).is_some() {
                found.to_string()
            } else {
                found.split('#').next().unwrap_or_default().to_string()
            }
        };
        // A findings file gives a title, not a path: recompute the subject.
        let subject = if root.join(subject(&found.1)).is_file() {
            subject(&found.1)
        } else {
            super::explain::recompute(root, book, &fingerprint)
                .map(|(_, recomputed, _)| subject(&recomputed))
                .unwrap_or_default()
        };
        match findings::batch_of(&subject) {
            Some((Batch::ByFile, file)) => (found.0, file.to_string()),
            Some((Batch::ByCrate, directory)) => {
                crate_directory = Some(directory.to_string());
                (found.0, String::new())
            }
            None => (found.0, subject),
        }
    } else {
        return Err(format!(
            "{finding} is neither a finding fingerprint nor <rule id>@<path[:line]>."
        ));
    };
    let entry = book
        .rules
        .iter()
        .find(|entry| entry.id.as_str() == rule_id)
        .ok_or_else(|| format!("{rule_id} is not a rule in {RULEBOOK_PATH}."))?;
    let rule = &entry.rule;
    let (path, mut line) = match location.split_once(':') {
        Some((path, line)) => (path.to_string(), line.parse::<usize>().ok()),
        None => (location.clone(), None),
    };
    // A fingerprint names a file, not a line: the rule's own enforcer says
    // where in the file it flags.
    if line.is_none() && !path.is_empty() {
        let report = crate::probe::probe(layout, &entry.id, rule);
        line = report.samples.iter().find_map(|sample| {
            let (flagged, at) = sample.location.split_once(':')?;
            (flagged == path).then(|| at.split(':').next()?.parse::<usize>().ok())?
        });
    }
    let flagged = line.and_then(|line| {
        std::fs::read_to_string(root.join(&path))
            .ok()
            .and_then(|text| text.lines().nth(line.saturating_sub(1)).map(str::to_owned))
    });
    let directory = Path::new(&path)
        .parent()
        .map(|parent| parent.display().to_string())
        .filter(|parent| !parent.is_empty());
    let paths = match (directory, crate_directory) {
        (Some(directory), _) if !path.is_empty() => vec![format!("{directory}/**")],
        (_, Some(directory)) if directory != "." => vec![format!("{directory}/**")],
        _ => rule.paths.clone(),
    };
    let candidate = Candidate {
        line: line.unwrap_or(0),
        end_line: line.unwrap_or(0),
        prose: format!(
            "{}{}",
            rule.statement,
            if path.is_empty() {
                String::new()
            } else {
                format!(" (flagged in {location})")
            }
        ),
        strength: Strength::Must,
        enforcer: Some(rule.enforcer.clone()),
        inferred: Some(format!(
            "the enforcer of {rule_id}, which raised the finding"
        )),
        paths,
    };
    let origin = Origin {
        label: format!("{rule_id}@{location}"),
        kind: RuleSourceKind::Finding,
        flagged: flagged
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty())
            .map(|text| (path.clone(), text)),
    };
    Ok((origin, vec![candidate]))
}
