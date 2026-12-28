//! Schema validation tests for the additive host-owned outcome & rubric
//! judgement receipt contracts under `references/`.

use serde_json::{json, Value};

#[test]
fn finding_outcome_schema_is_valid_draft_2020_12_and_aligns_with_findings() {
    let outcome_schema: Value =
        serde_json::from_str(include_str!("../references/finding-outcome-v1.schema.json"))
            .expect("valid JSON");
    let findings_schema: Value =
        serde_json::from_str(include_str!("../references/findings-v1.schema.json"))
            .expect("valid JSON");

    assert_eq!(
        outcome_schema["$schema"],
        json!("https://json-schema.org/draft/2020-12/schema")
    );
    assert_eq!(
        outcome_schema["properties"]["schema"]["const"],
        json!("whetstone.finding-outcome.v1")
    );
    assert_eq!(
        outcome_schema["properties"]["schema_version"]["const"],
        json!(1)
    );

    // Fingerprint and subjectDigest patterns must match findings-v1.schema.json identically.
    assert_eq!(
        outcome_schema["properties"]["fingerprint"]["pattern"],
        findings_schema["items"]["properties"]["fingerprint"]["pattern"]
    );
    assert_eq!(
        outcome_schema["properties"]["subjectDigest"]["pattern"],
        findings_schema["items"]["properties"]["subjectDigest"]["pattern"]
    );

    // Verify all 5 states in the outcome taxonomy.
    let outcomes: Vec<&str> = outcome_schema["properties"]["outcome"]["enum"]
        .as_array()
        .expect("enum")
        .iter()
        .map(|v| v.as_str().expect("string"))
        .collect();
    assert_eq!(
        outcomes,
        vec![
            "fixed",
            "dismissed_fp",
            "dismissed_accepted_risk",
            "ignored_stale",
            "unsure_abstained"
        ]
    );

    let required: Vec<&str> = outcome_schema["required"]
        .as_array()
        .expect("required")
        .iter()
        .map(|v| v.as_str().expect("string"))
        .collect();
    for field in [
        "schema",
        "schema_version",
        "rule",
        "rule_digest",
        "fingerprint",
        "subjectDigest",
        "outcome",
        "recorded_at",
    ] {
        assert!(required.contains(&field), "missing required field {field}");
    }
}

#[test]
fn rubric_judgement_schema_enforces_reasoning_before_verdict_and_aligns_with_rubric() {
    let schema: Value = serde_json::from_str(include_str!(
        "../references/rubric-judgement-v1.schema.json"
    ))
    .expect("valid JSON");

    assert_eq!(
        schema["$schema"],
        json!("https://json-schema.org/draft/2020-12/schema")
    );
    assert_eq!(
        schema["properties"]["schema"]["const"],
        json!("whetstone.rubric-judgement.v1")
    );
    // A rubric whose criteria graduated is judged on the ones it has left.
    assert_eq!(schema["properties"]["criteria"]["minItems"], json!(1));
    assert_eq!(schema["properties"]["criteria"]["maxItems"], json!(7));

    let crit_required: Vec<&str> = schema["properties"]["criteria"]["items"]["required"]
        .as_array()
        .expect("criteria required")
        .iter()
        .map(|v| v.as_str().expect("string"))
        .collect();
    assert_eq!(crit_required, vec!["index", "reasoning", "answer"]);

    let answers: Vec<&str> = schema["properties"]["criteria"]["items"]["properties"]["answer"]
        ["enum"]
        .as_array()
        .expect("answer enum")
        .iter()
        .map(|v| v.as_str().expect("string"))
        .collect();
    assert_eq!(answers, vec!["yes", "no", "unsure"]);
}

#[test]
fn command_response_schema_documents_additive_gate_telemetry_fields() {
    let schema: Value = serde_json::from_str(include_str!(
        "../references/command-response-v1.schema.json"
    ))
    .expect("valid JSON");
    let gate_props = schema["$defs"]["gate_outcome"]["properties"]
        .as_object()
        .expect("gate_outcome properties");
    for field in [
        "duration_ms",
        "files_in_scope",
        "finding_count",
        "suppression_count",
        "suppression_delta",
    ] {
        assert!(
            gate_props.contains_key(field),
            "command-response schema missing gate_outcome.{field}"
        );
    }
}

#[test]
fn the_schemas_define_what_became_of_a_rules_flags() {
    let read = |text: &str| serde_json::from_str::<Value>(text).expect("valid JSON");
    let response = read(include_str!(
        "../references/command-response-v1.schema.json"
    ));
    let defs = &response["$defs"];
    let trajectory = serde_json::json!({
        "caught": {"count": 1, "newest": {"commit": "a", "at": "b", "subject": "c"}, "commits_inspected": 50},
        "fought": {"exclusions": 1, "narrowing_edits": 2, "suppressions": null},
        "escapes": {"count": 2, "by_criterion": [0, 2, 0]}
    });
    validate(
        &defs["rule_trajectory"],
        &response,
        &trajectory,
        "trajectory",
    )
    .expect("fits");
    let expired = serde_json::json!({"rule": "rule.a", "glob": "src/**", "until": "2026-12-01", "reason": "Old."});
    validate(&defs["expired_exclusion"], &response, &expired, "expired").expect("fits");
    let payload = response["properties"]["data"]["description"]
        .as_str()
        .expect("description");
    for field in [
        "data.expired_exclusions",
        "data.failed_must",
        "not_replayable",
        "commits_no_verdict",
        "exclusion_reasons",
    ] {
        assert!(payload.contains(field), "{field}");
    }

    let rulebook = read(include_str!("../references/rulebook.schema.json"));
    let forms = rulebook["$defs"]["exclusion"]["oneOf"]
        .as_array()
        .expect("the two forms");
    assert_eq!(forms[0]["type"], "string");
    assert_eq!(forms[1]["required"], serde_json::json!(["glob", "reason"]));
    assert!(rulebook["$defs"]["rule_example"]["properties"]["escaped"].is_object());
}

#[test]
fn findings_schema_defines_owners_array_beside_owner() {
    let schema: Value = serde_json::from_str(include_str!("../references/findings-v1.schema.json"))
        .expect("valid JSON");
    let props = schema["items"]["properties"]
        .as_object()
        .expect("properties");
    assert_eq!(props["owner"]["type"], json!("string"));
    assert_eq!(props["owners"]["type"], json!("array"));
    assert_eq!(props["owners"]["minItems"], json!(1));
    assert_eq!(props["owners"]["items"]["type"], json!("string"));
}

#[test]
fn rulebook_and_findings_schemas_define_the_additive_edit_budget_enum() {
    let expected = json!([
        "flagged_lines_only",
        "same_file_mechanical",
        "delete_symbol",
        "cross_file"
    ]);
    let rulebook_schema: Value =
        serde_json::from_str(include_str!("../references/rulebook.schema.json"))
            .expect("valid JSON");
    let defs = &rulebook_schema["$defs"];
    assert_eq!(
        defs["when_flagged"]["properties"]["edit_budget"]["enum"],
        expected
    );
    // The flat names read as the member.
    for name in ["edit_budget", "sweep_scope"] {
        assert_eq!(
            defs["rule"]["properties"][name]["$ref"],
            "#/$defs/when_flagged/properties/edit_budget"
        );
    }

    let findings_schema: Value =
        serde_json::from_str(include_str!("../references/findings-v1.schema.json"))
            .expect("valid JSON");
    for key in ["sweepScope", "editBudget"] {
        assert_eq!(
            findings_schema["items"]["properties"][key]["enum"], expected,
            "{key}"
        );
    }
    let required: Vec<&str> = findings_schema["items"]["required"]
        .as_array()
        .expect("required")
        .iter()
        .map(|v| v.as_str().expect("string"))
        .collect();
    for key in ["sweepScope", "editBudget", "agentsMay"] {
        assert!(
            !required.contains(&key),
            "{key} must stay optional/additive"
        );
    }
}

/// Validate `value` against the subset of JSON Schema the host schemas use:
/// type, const, enum, required, properties, additionalProperties,
/// items, minItems, minLength, minimum, pattern (anchored character
/// classes only) and local $ref. Returns the first violation's path.
fn validate(schema: &Value, root: &Value, value: &Value, at: &str) -> Result<(), String> {
    if let Some(reference) = schema["$ref"].as_str() {
        let target = root
            .pointer(reference.trim_start_matches('#'))
            .unwrap_or(&Value::Null);
        return validate(target, root, value, at);
    }
    if let Some(expected) = schema.get("const") {
        if value != expected {
            return Err(format!("{at}: expected {expected}"));
        }
    }
    if let Some(options) = schema["enum"].as_array() {
        if !options.contains(value) {
            return Err(format!("{at}: {value} is not one of {options:?}"));
        }
    }
    let kinds = match &schema["type"] {
        Value::String(kind) => vec![kind.as_str()],
        Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if !kinds.is_empty() {
        let fits = kinds.iter().any(|kind| match *kind {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "integer" => value.is_i64() || value.is_u64(),
            "number" => value.is_number(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            _ => false,
        });
        if !fits {
            return Err(format!("{at}: {value} is not {kinds:?}"));
        }
    }
    if let Some(text) = value.as_str() {
        if let Some(min) = schema["minLength"].as_u64() {
            if (text.chars().count() as u64) < min {
                return Err(format!("{at}: shorter than {min}"));
            }
        }
        if let Some(pattern) = schema["pattern"].as_str() {
            assert_eq!(
                pattern, "^[0-9a-f]{7,40}$",
                "the validator knows one pattern"
            );
            let hex = text
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
            if !hex || !(7..=40).contains(&text.len()) {
                return Err(format!("{at}: {text} is not a commit"));
            }
        }
    }
    if let (Some(number), Some(min)) = (value.as_f64(), schema["minimum"].as_f64()) {
        if number < min {
            return Err(format!("{at}: below {min}"));
        }
    }
    if let Some(items) = value.as_array() {
        if let Some(min) = schema["minItems"].as_u64() {
            if (items.len() as u64) < min {
                return Err(format!("{at}: fewer than {min} items"));
            }
        }
        if schema.get("items").is_some() {
            for (index, item) in items.iter().enumerate() {
                validate(&schema["items"], root, item, &format!("{at}[{index}]"))?;
            }
        }
    }
    if let Some(object) = value.as_object() {
        for required in schema["required"].as_array().into_iter().flatten() {
            let key = required.as_str().expect("required key");
            if !object.contains_key(key) {
                return Err(format!("{at}: missing {key}"));
            }
        }
        for (key, item) in object {
            match schema["properties"].get(key) {
                Some(property) => validate(property, root, item, &format!("{at}.{key}"))?,
                None => match schema.get("additionalProperties") {
                    Some(Value::Bool(false)) => return Err(format!("{at}: {key} is not allowed")),
                    Some(extra @ Value::Object(_)) => {
                        validate(extra, root, item, &format!("{at}.{key}"))?;
                    }
                    _ => {}
                },
            }
        }
    }
    Ok(())
}

#[test]
fn guidance_ablation_schema_validates_its_worked_example_and_requires_what_makes_it_honest() {
    let schema: Value = serde_json::from_str(include_str!(
        "../references/guidance-ablation-v1.schema.json"
    ))
    .expect("valid JSON");
    let example: Value =
        serde_json::from_str(include_str!("fixtures/guidance-ablation-v1.example.json"))
            .expect("valid JSON");
    assert_eq!(
        schema["$schema"],
        json!("https://json-schema.org/draft/2020-12/schema")
    );
    validate(&schema, &schema, &example, "$").expect("the worked example validates");

    // The prune rule, the judge model and each replicate's opened files are
    // required: without them the result proves nothing.
    for (pointer, key) in [
        ("", "prune_rule"),
        ("", "judge_model"),
        ("/replicates/0", "opened_files"),
        ("/replicates/0/judge", "model"),
        ("/prune_rule", "commit"),
    ] {
        let mut broken = example.clone();
        broken
            .pointer_mut(pointer)
            .and_then(Value::as_object_mut)
            .expect("object")
            .remove(key);
        assert!(
            validate(&schema, &schema, &broken, "$").is_err(),
            "{pointer}/{key} is not required"
        );
    }
    // A judge that saw the branch names is not blinded.
    let mut unblinded = example.clone();
    unblinded["replicates"][0]["judge"]["blinded"] = json!(false);
    assert!(validate(&schema, &schema, &unblinded, "$").is_err());
    // Twelve replicates: four conditions by three.
    assert_eq!(example["replicates"].as_array().map(Vec::len), Some(12));
}

#[test]
fn no_wh_source_reads_or_writes_the_guidance_ablation_result() {
    for entry in walk("src") {
        let text = std::fs::read_to_string(&entry).expect("source");
        assert!(
            !text.contains("guidance-ablation.v1") && !text.contains("guidance-ablation-v1"),
            "{} names the host-owned ablation result",
            entry.display()
        );
    }
}

fn walk(dir: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(dir)];
    while let Some(path) = stack.pop() {
        for entry in std::fs::read_dir(&path).expect("dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }
    found
}

#[test]
fn command_response_and_rulebook_schemas_describe_the_guidance_onboarding_fields() {
    let response: Value = serde_json::from_str(include_str!(
        "../references/command-response-v1.schema.json"
    ))
    .expect("valid JSON");
    let defs = &response["$defs"];
    for field in [
        "path",
        "bytes",
        "candidates",
        "drafted",
        "not_validatable",
        "needs_enforcer",
        "already_covered",
    ] {
        assert!(
            defs["prose_compile"]["properties"]["files"]["items"]["required"]
                .as_array()
                .expect("required")
                .contains(&json!(field)),
            "prose_compile.files[] does not require {field}"
        );
    }
    for field in ["found", "start_at", "remaining", "continue", "unmatched"] {
        assert!(
            defs["prose_compile"]["properties"].get(field).is_some(),
            "prose_compile lacks {field}"
        );
    }
    for field in ["rule", "file", "line", "end_line", "prose", "stale"] {
        assert!(defs["superseded_prose"]["required"]
            .as_array()
            .expect("required")
            .contains(&json!(field)));
    }
    for field in [
        "files",
        "total_files",
        "total_bytes",
        "total_candidates",
        "left_out",
    ] {
        assert!(defs["guidance_inventory"]["required"]
            .as_array()
            .expect("required")
            .contains(&json!(field)));
    }
    let rulebook: Value =
        serde_json::from_str(include_str!("../references/rulebook.schema.json")).expect("JSON");
    let source = &rulebook["$defs"]["rule_source"]["properties"]["prose"];
    assert_eq!(source["$ref"], "#/$defs/prose_source");
    assert_eq!(
        rulebook["$defs"]["prose_source"]["required"],
        json!(["path", "line", "text"])
    );
}
