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
    assert_eq!(schema["properties"]["criteria"]["minItems"], json!(3));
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
fn rulebook_and_findings_schemas_define_additive_sweep_scope_enum() {
    let expected = json!([
        "flagged_lines_only",
        "same_file_mechanical",
        "delete_symbol",
        "cross_file"
    ]);
    let rulebook_schema: Value =
        serde_json::from_str(include_str!("../references/rulebook.schema.json"))
            .expect("valid JSON");
    assert_eq!(
        rulebook_schema["$defs"]["rule"]["properties"]["sweep_scope"]["enum"],
        expected
    );

    let findings_schema: Value =
        serde_json::from_str(include_str!("../references/findings-v1.schema.json"))
            .expect("valid JSON");
    assert_eq!(
        findings_schema["items"]["properties"]["sweepScope"]["enum"],
        expected
    );
    let required: Vec<&str> = findings_schema["items"]["required"]
        .as_array()
        .expect("required")
        .iter()
        .map(|v| v.as_str().expect("string"))
        .collect();
    assert!(
        !required.contains(&"sweepScope"),
        "sweepScope must stay optional/additive"
    );
}
