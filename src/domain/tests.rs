use super::*;

fn rule(enforcer: Enforcer) -> Rule {
    Rule {
        schema: RULE_SCHEMA_V2.into(),
        tolerated: None,
        proof_allowance: None,
        review_by: None,
        review_note: None,
        campaign: None,
        statement: "No raw colours".into(),
        rationale: "The design system owns colour".into(),
        strength: Strength::Must,
        enforcer,
        examples: vec![RuleExample {
            input: ".a { color: #fff; }".into(),
            expected: ExampleVerdict::Flag,
            reason: "A literal colour".into(),
            path: Some("src/app.css".into()),
            fixture: None,
            escaped: None,
        }],
        source: RuleSource::owner(),
        paths: vec!["src/**".into()],
        when_flagged: Default::default(),
        exclude: None,
        mode: RuleMode::Tree,
    }
}

#[test]
fn a_rule_has_one_strength_one_enforcer_and_valid_examples() {
    let ast = rule(Enforcer::Ast {
        query: "(unsafe_block) @match".into(),
        language: Some("rust".into()),
    });
    ast.validate().expect("valid rule");
    assert!(ast.enforcer.runs_staged());
    assert!(ast.applies_to("src/app.rs"));
    assert!(!ast.applies_to("docs/a.rs"));
    let json = serde_json::to_value(&ast).expect("json");
    assert_eq!(json["enforcer"]["kind"], "ast");
    assert!(
        serde_json::from_value::<Rule>(serde_json::json!({
            "schema": RULE_SCHEMA_V2,
            "statement": "No unrequested tests",
            "rationale": "Maintenance cost",
            "strength": "should",
            "enforcer": {"kind": "question", "question": "Does this add a test nobody asked for?"},
            "source": {"kind": "starter"}
        }))
        .is_err(),
        "a rule is held by a mechanical check"
    );
    for broken in [
        {
            let mut rule = ast.clone();
            rule.schema = "whetstone.rule.v1".into();
            rule
        },
        {
            let mut rule = ast.clone();
            rule.paths = vec!["../outside".into()];
            rule
        },
        rule(Enforcer::Lint {
            tool: "ruff".into(),
            code: " ".into(),
        }),
    ] {
        assert!(broken.validate().is_err(), "{broken:?} was accepted");
    }
}

#[test]
fn principles_name_their_pstack_source_or_are_the_owners_own() {
    let pstack = |id: &str| {
        Principle::new(
            "Verify against the real artifact".into(),
            PrincipleSource::Pstack {
                id: id.into(),
                version: "0.15.5".into(),
            },
            None,
        )
    };
    pstack("prove-it-works")
        .validate()
        .expect("pstack principle");
    assert!(pstack("Not A Slug").validate().is_err());
    let custom = Principle::new(
        "Leave the campsite cleaner.".into(),
        PrincipleSource::Custom,
        None,
    );
    custom.validate().expect("custom principle");
}

#[test]
fn paths_match_prefixes_and_globs_only() {
    assert!(entry_point_matches(
        "assets/dashboard/",
        "assets/dashboard/app.js"
    ));
    assert!(entry_point_matches(
        "src/**/dashboard*.rs",
        "src/dashboard.rs"
    ));
    assert!(entry_point_matches(
        "src/**/dashboard*.rs",
        "src/nested/dashboard_service.rs"
    ));
    assert!(!entry_point_matches(
        "assets/dashboard/",
        "assets/dashboardx/app.js"
    ));
    assert!(!entry_point_matches(
        "src/**/dashboard*.rs",
        "src/service.rs"
    ));
    assert!(entry_point_matches("tests/*.rs", "tests/a.rs"));
    assert!(!entry_point_matches("tests/*.rs", "tests/nested/a.rs"));
    assert!(entry_point_matches("**/README.md", "docs/deep/README.md"));
}

#[test]
fn exclude_takes_paths_out_of_scope_and_defaults_to_generated_code() {
    let mut scoped = rule(Enforcer::Ast {
        query: "(unsafe_block) @match".into(),
        language: Some("rust".into()),
    });
    scoped.paths = vec!["crates/**".into()];
    assert!(scoped.applies_to("crates/api/src/lib.rs"));
    assert!(
        !scoped.applies_to("crates/api/src/generated/client.rs"),
        "no exclude means generated code is out of scope"
    );
    assert_eq!(scoped.exclusions(), DEFAULT_EXCLUDE);

    scoped.exclude = Some(Vec::new());
    assert!(
        scoped.applies_to("crates/api/src/generated/client.rs"),
        "an empty exclude wants generated code"
    );
    assert!(scoped.exclusions().is_empty());

    scoped.exclude = Some(vec!["crates/legacy/".into(), "**/*.pb.rs".into()]);
    assert!(!scoped.applies_to("crates/legacy/src/lib.rs"));
    assert!(!scoped.applies_to("crates/api/src/types.pb.rs"));
    assert!(scoped.applies_to("crates/api/src/generated/client.rs"));
    assert!(
        !scoped.applies_to("docs/a.rs"),
        "exclude never widens paths"
    );
    scoped.validate().expect("valid exclude");

    for everything in ["**", "./**", "*"] {
        let mut broken = scoped.clone();
        broken.exclude = Some(vec![everything.into()]);
        assert!(
            broken.validate().is_err(),
            "{everything} excludes everything"
        );
    }
    let mut outside = scoped.clone();
    outside.exclude = Some(vec!["../outside".into()]);
    assert!(outside.validate().is_err());
}

#[test]
fn an_unsure_entry_never_covers_its_excluded_paths() {
    let unsure = Unsure {
        paths: vec!["tests/**".into()],
        exclude: vec!["tests/golden/**".into()],
        matching: Some("fixture".into()),
        reason: "fixtures may flag".into(),
    };
    assert!(unsure.covers(Some("tests/a.rs"), "x"));
    assert!(!unsure.covers(Some("tests/golden/a.rs"), "x"));
    assert!(
        !unsure.covers(Some("tests/golden/a.rs"), "a fixture"),
        "exclude wins over the pattern too"
    );
    assert!(unsure.covers(Some("src/a.rs"), "a fixture"));
    assert!(unsure.covers(None, "a fixture"));
}

#[test]
fn mode_and_batch_read_and_write_their_file_names() {
    let tree = rule(Enforcer::Ast {
        query: "(unsafe_block) @match".into(),
        language: Some("rust".into()),
    });
    let json = serde_json::to_value(&tree).expect("json");
    for field in ["exclude", "mode", "when_flagged"] {
        assert!(
            json.get(field).is_none(),
            "{field} is left out at its default"
        );
    }
    let mut change = tree.clone();
    change.mode = RuleMode::Change;
    change.when_flagged.batch = Some(Batch::ByCrate);
    change.exclude = Some(Vec::new());
    let json = serde_json::to_value(&change).expect("json");
    assert_eq!(json["mode"], "change");
    assert_eq!(json["when_flagged"]["batch"], "by-crate");
    assert_eq!(json["exclude"], serde_json::json!([]));
    assert_eq!(serde_json::from_value::<Rule>(json).expect("rule"), change);
    assert_eq!(
        serde_json::to_value(Batch::ByFile).expect("json"),
        "by-file"
    );
}

#[test]
fn category_owners_read_write_and_validate() {
    // (a) single owner string reads and writes back unchanged.
    let single_raw = r#"{"id":"quality","owner":"@a"}"#;
    let single: Category = serde_json::from_str(single_raw).expect("single owner");
    assert_eq!(single.owners, vec!["@a"]);
    assert_eq!(single.first_owner(), Some("@a"));
    single.validate().expect("valid");
    assert_eq!(serde_json::to_string(&single).expect("write"), single_raw);

    // (b) multiple owners round-trip byte-identical in order.
    let multi_raw = r#"{"id":"quality","owners":["@b","@a"]}"#;
    let multi: Category = serde_json::from_str(multi_raw).expect("multiple owners");
    assert_eq!(multi.owners, vec!["@b", "@a"]);
    assert_eq!(multi.first_owner(), Some("@b"));
    multi.validate().expect("valid");
    assert_eq!(serde_json::to_string(&multi).expect("write"), multi_raw);

    // (g) one-element owners list reads and normalises to owner on write.
    let one_list: Category =
        serde_json::from_str(r#"{"id":"quality","owners":["@a"]}"#).expect("one-element list");
    assert_eq!(one_list.owners, vec!["@a"]);
    assert_eq!(serde_json::to_string(&one_list).expect("write"), single_raw);

    // Unowned category omits both keys.
    let unowned: Category = serde_json::from_str(r#"{"id":"quality"}"#).expect("unowned");
    assert!(unowned.owners.is_empty());
    assert_eq!(unowned.first_owner(), None);
    assert_eq!(
        serde_json::to_string(&unowned).expect("write"),
        r#"{"id":"quality"}"#
    );

    // (c) empty owners list is refused.
    let empty_err = serde_json::from_str::<Category>(r#"{"id":"quality","owners":[]}"#)
        .expect_err("empty owners refused")
        .to_string();
    assert!(empty_err.contains("must not be empty"), "{empty_err}");

    // (d) owner and owners together are refused.
    let both_err =
        serde_json::from_str::<Category>(r#"{"id":"quality","owner":"@a","owners":["@b"]}"#)
            .expect_err("both owner and owners refused")
            .to_string();
    assert!(both_err.contains("not both"), "{both_err}");

    // (e) duplicate owners are refused with the uniqueness message.
    let dup: Category =
        serde_json::from_str(r#"{"id":"quality","owners":["@a","@a"]}"#).expect("parse dup");
    let dup_err = dup.validate().expect_err("dup refused").to_string();
    assert!(dup_err.contains("unique"), "{dup_err}");

    // (f) 16 owners accepted, 17 owners refused.
    let sixteen = Category {
        id: "quality".into(),
        owners: (1..=16).map(|n| format!("@owner-{n}")).collect(),
        statement: None,
    };
    sixteen.validate().expect("16 owners allowed");
    let seventeen = Category {
        id: "quality".into(),
        owners: (1..=17).map(|n| format!("@owner-{n}")).collect(),
        statement: None,
    };
    let max_err = seventeen.validate().expect_err("17 refused").to_string();
    assert!(max_err.contains("at most 16"), "{max_err}");
}

#[test]
fn edit_budget_orders_narrowest_to_widest_and_is_refused_on_rubrics() {
    let ordered = [
        EditBudget::FlaggedLinesOnly,
        EditBudget::SameFileMechanical,
        EditBudget::DeleteSymbol,
        EditBudget::CrossFile,
    ];
    for pair in ordered.windows(2) {
        assert!(pair[0] < pair[1], "{:?} < {:?}", pair[0], pair[1]);
        assert!(pair[0].reach() < pair[1].reach());
    }
    assert_eq!(EditBudget::default(), EditBudget::FlaggedLinesOnly);

    let mut mechanical = rule(Enforcer::Ast {
        query: "(unsafe_block) @match".into(),
        language: Some("rust".into()),
    });
    let none = FlagDefaults::default();
    assert_eq!(
        mechanical.resolved(&none).edit_budget,
        EditBudget::FlaggedLinesOnly
    );
    mechanical.when_flagged.edit_budget = Some(EditBudget::SameFileMechanical);
    mechanical
        .validate()
        .expect("mechanical rule allows an edit_budget");
    let serialized = serde_json::to_value(&mechanical).expect("serialize");
    assert_eq!(
        serialized["when_flagged"]["edit_budget"],
        "same_file_mechanical"
    );

    mechanical.when_flagged.edit_budget = None;
    let omitted = serde_json::to_value(&mechanical).expect("serialize");
    assert!(omitted.get("when_flagged").is_none());

    let criterion = Criterion {
        question: "Does it hold?".into(),
        unsure: None,
        examples: vec![
            RuleExample {
                input: "fn ok() {}".into(),
                expected: ExampleVerdict::Pass,
                reason: "ok".into(),
                path: None,
                fixture: None,
                escaped: None,
            },
            RuleExample {
                input: "fn bad() {}".into(),
                expected: ExampleVerdict::Flag,
                reason: "bad".into(),
                path: None,
                fixture: None,
                escaped: None,
            },
        ],
    };
    let mut rubric = rule(Enforcer::Rubric {
        scope: "diff".into(),
        criteria: vec![criterion.clone(), criterion.clone(), criterion],
        graduated: Vec::new(),
        calibration: None,
    });
    rubric.strength = Strength::Should;
    rubric.examples.clear();
    rubric
        .validate()
        .expect("valid rubric without an edit_budget");
    rubric.when_flagged.edit_budget = Some(EditBudget::FlaggedLinesOnly);
    let err = rubric
        .validate()
        .expect_err("rubric refuses an edit_budget");
    assert!(err.to_string().contains("edit_budget"), "{err}");
}

#[test]
fn glob_matching_handles_braces_trailing_slashes_leading_dot_slash_and_wildcards() {
    // Brace alternatives (single, multiple, nested).
    assert!(entry_point_matches(
        "src/**/*.{ts,tsx}",
        "src/components/Button.tsx"
    ));
    assert!(entry_point_matches("src/**/*.{ts,tsx}", "src/index.ts"));
    assert!(!entry_point_matches("src/**/*.{ts,tsx}", "src/index.js"));
    assert!(entry_point_matches(
        "apps/{web,api}/src/**/*.{ts,tsx}",
        "apps/api/src/routes/health.ts"
    ));
    assert!(entry_point_matches(
        "apps/{web,api}/src/**/*.{ts,tsx}",
        "apps/web/src/App.tsx"
    ));
    assert!(!entry_point_matches(
        "apps/{web,api}/src/**/*.{ts,tsx}",
        "apps/worker/src/job.ts"
    ));
    assert!(entry_point_matches("src/{a,{b,c}}.rs", "src/c.rs"));

    // Trailing slash on globbed directory patterns and leading `./` on pattern or path.
    assert!(entry_point_matches("src/**/", "src/nested/mod.rs"));
    assert!(entry_point_matches("./src/**/*.rs", "./src/nested/mod.rs"));
    assert!(entry_point_matches("src/**/*.rs", "./src/lib.rs"));

    // Single-character `?` wildcard and embedded `**` in segment.
    assert!(entry_point_matches("src/v?/api.ts", "src/v2/api.ts"));
    assert!(!entry_point_matches("src/v?/api.ts", "src/v10/api.ts"));
    assert!(entry_point_matches("src/**.rs", "src/deep/nested/lib.rs"));
    assert!(entry_point_matches("**.rs", "src/lib.rs"));

    // Unmatched brace is treated safely without panicking.
    assert!(!entry_point_matches("src/{unclosed", "src/a.rs"));
    assert!(entry_point_matches("src/{unclosed", "src/{unclosed"));
}

fn rubric_rule() -> Rule {
    let criterion = Criterion {
        question: "Does it hold?".into(),
        unsure: None,
        examples: vec![
            RuleExample {
                input: "fn ok() {}".into(),
                expected: ExampleVerdict::Pass,
                reason: "ok".into(),
                path: None,
                fixture: None,
                escaped: None,
            },
            RuleExample {
                input: "fn bad() {}".into(),
                expected: ExampleVerdict::Flag,
                reason: "bad".into(),
                path: None,
                fixture: None,
                escaped: None,
            },
        ],
    };
    let mut rubric = rule(Enforcer::Rubric {
        scope: "diff".into(),
        criteria: vec![criterion.clone(), criterion.clone(), criterion],
        graduated: Vec::new(),
        calibration: None,
    });
    rubric.strength = Strength::Should;
    rubric.examples.clear();
    rubric
}

#[test]
fn a_rule_resolves_its_own_value_then_the_defaults_then_the_built_in_one() {
    let mut mechanical = rule(Enforcer::Ast {
        query: "(unsafe_block) @match".into(),
        language: Some("rust".into()),
    });
    let built_in = mechanical.resolved(&FlagDefaults::default());
    assert_eq!(
        (built_in.agents_may, built_in.edit_budget, built_in.priority),
        (
            AgentReach::Discuss,
            EditBudget::FlaggedLinesOnly,
            DEFAULT_PRIORITY
        )
    );
    assert_eq!(
        built_in.from,
        Origins {
            agents_may: Origin::BuiltIn,
            edit_budget: Origin::BuiltIn,
            priority: Origin::BuiltIn,
        }
    );
    let defaults = FlagDefaults {
        agents_may: Some(AgentReach::DraftPr),
        edit_budget: Some(EditBudget::SameFileMechanical),
        priority: Some(1),
    };
    let inherited = mechanical.resolved(&defaults);
    assert_eq!(
        (
            inherited.agents_may,
            inherited.edit_budget,
            inherited.priority
        ),
        (AgentReach::DraftPr, EditBudget::SameFileMechanical, 1)
    );
    assert_eq!(inherited.from.agents_may, Origin::Defaults);
    mechanical.when_flagged.agents_may = Some(AgentReach::ConfirmFirst);
    mechanical.when_flagged.priority = Some(4);
    let own = mechanical.resolved(&defaults);
    assert_eq!(
        (own.agents_may, own.edit_budget, own.priority),
        (AgentReach::ConfirmFirst, EditBudget::SameFileMechanical, 4)
    );
    assert_eq!(
        own.from,
        Origins {
            agents_may: Origin::Rule,
            edit_budget: Origin::Defaults,
            priority: Origin::Rule,
        }
    );
}

#[test]
fn a_default_never_gives_a_rule_a_value_its_kind_cannot_take() {
    let defaults = FlagDefaults {
        agents_may: Some(AgentReach::Merge),
        edit_budget: Some(EditBudget::CrossFile),
        priority: Some(0),
    };
    // A rubric takes neither merge nor an edit budget: merge falls to the
    // widest it may take, draft_pr, and the edit budget to the built-in one.
    let rubric = rubric_rule();
    rubric.validate().expect("a valid rubric");
    let capped = rubric.resolved(&defaults);
    assert_eq!(capped.agents_may, AgentReach::DraftPr);
    assert_eq!(capped.from.agents_may, Origin::Defaults);
    assert_eq!(capped.edit_budget, EditBudget::FlaggedLinesOnly);
    assert_eq!(capped.from.edit_budget, Origin::BuiltIn);
    assert_eq!(capped.priority, 0, "a rubric may take a priority");
    // A narrower default is not capped.
    let narrow = FlagDefaults {
        agents_may: Some(AgentReach::ConfirmFirst),
        ..defaults
    };
    assert_eq!(
        rubric.resolved(&narrow).agents_may,
        AgentReach::ConfirmFirst
    );
    // A mechanical rule takes merge from a default, as it could take it
    // itself; its proof is checked where its findings are filed.
    let mechanical = rule(Enforcer::Ast {
        query: "(unsafe_block) @match".into(),
        language: Some("rust".into()),
    });
    let wide = mechanical.resolved(&defaults);
    assert_eq!(wide.agents_may, AgentReach::Merge);
    assert_eq!(wide.edit_budget, EditBudget::CrossFile);
}

#[test]
fn flat_fields_nest_under_when_flagged_and_a_value_stated_twice_is_refused() {
    let base = serde_json::to_value(rule(Enforcer::Ast {
        query: "(unsafe_block) @match".into(),
        language: Some("rust".into()),
    }))
    .expect("json");
    let with = |pairs: &[(&str, serde_json::Value)]| {
        let mut value = base.clone();
        for (key, item) in pairs {
            value[*key] = item.clone();
        }
        value
    };
    let nested = with(&[(
        "when_flagged",
        serde_json::json!({
            "agents_may": "draft_pr",
            "edit_budget": "same_file_mechanical",
            "priority": 1,
            "batch": "by-file",
            "unsure": [{"paths": ["tests/**"], "reason": "fixtures"}]
        }),
    )]);
    let unsure = serde_json::json!([{"paths": ["tests/**"], "reason": "fixtures"}]);
    let older = with(&[
        ("sweep", "draft_pr".into()),
        ("sweep_scope", "same_file_mechanical".into()),
        ("sweep_priority", 1.into()),
        ("batch", "by-file".into()),
        ("sweep_unsure", unsure.clone()),
    ]);
    let flat = with(&[
        ("agents_may", "draft_pr".into()),
        ("edit_budget", "same_file_mechanical".into()),
        ("sweep_priority", 1.into()),
        ("batch", "by-file".into()),
        ("sweep_unsure", unsure),
    ]);
    let read = |value: serde_json::Value| serde_json::from_value::<Rule>(value);
    let expected = read(nested.clone()).expect("the block reads");
    assert_eq!(read(older).expect("0.27 names read"), expected);
    assert_eq!(read(flat).expect("0.28 names read"), expected);
    assert_eq!(serde_json::to_value(&expected).expect("json"), nested);
    for twice in [
        with(&[
            ("sweep", "discuss".into()),
            ("agents_may", "discuss".into()),
        ]),
        with(&[
            ("edit_budget", "cross_file".into()),
            (
                "when_flagged",
                serde_json::json!({"edit_budget": "cross_file"}),
            ),
        ]),
        with(&[
            ("sweep_priority", 1.into()),
            ("when_flagged", serde_json::json!({"priority": 1})),
        ]),
    ] {
        let error = read(twice).expect_err("a value stated twice").to_string();
        assert!(error.contains("twice"), "{error}");
    }
}
