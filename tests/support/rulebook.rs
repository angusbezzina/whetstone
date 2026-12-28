//! A rule written straight into `whetstone/rulebook.json`, the file
//! `wh check` reads: no record store and no `bd`.

use std::path::Path;

use serde_json::{json, Value};

/// Add a rule to the project's rulebook, creating the file when there is
/// none. The definition is what `wh change --definition` takes (its `type`
/// is dropped); a rationale and the owner as source are filled in, and a must
/// rule without both a flag and a pass example is given an allowance far
/// ahead, so that a test about something else need not prove it.
pub fn add_rule(root: &Path, id: &str, statement: &str, definition: &Value) {
    let path = root.join("whetstone/rulebook.json");
    let mut rulebook = match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes).expect("rulebook JSON"),
        Err(_) => json!({
            "schema": "whetstone.rulebook.v1",
            "mission": {"statement": "Nothing broken reaches the team."},
            "principles": [],
            "rules": [],
        }),
    };
    let mut rule = definition.clone();
    let fields = rule.as_object_mut().expect("a definition is an object");
    fields.remove("type");
    fields.insert("id".into(), json!(id));
    fields.insert("statement".into(), json!(statement));
    fields
        .entry("rationale")
        .or_insert_with(|| json!("The team relies on it."));
    fields.insert("source".into(), json!({"kind": "owner"}));
    let holds = |verdict: &str| {
        fields
            .get("examples")
            .and_then(Value::as_array)
            .is_some_and(|examples| {
                examples
                    .iter()
                    .any(|example| example["expected"] == verdict)
            })
    };
    let lacks_proof = fields["strength"] == "must"
        && fields["enforcer"]["kind"] != "rubric"
        && !(holds("flag") && holds("pass"));
    if lacks_proof {
        fields
            .entry("proof_allowance")
            .or_insert_with(|| json!({"until": "9999-12-31", "reason": "Not what is tested."}));
    }
    rulebook["rules"].as_array_mut().expect("rules").push(rule);
    std::fs::create_dir_all(root.join("whetstone")).expect("whetstone dir");
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&rulebook).expect("encode rulebook"),
    )
    .expect("write rulebook");
}
