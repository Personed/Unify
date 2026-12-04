use unify_core::registry::parse_source_registry;

fn schema() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../contracts/json/unify-source-registry.schema.json"
    ))
    .unwrap()
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/../../contracts/examples/registry/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[test]
fn valid_registry_matches_schema_and_semantic_validation() {
    let input = fixture("valid.json");
    let json: serde_json::Value = serde_json::from_str(&input).unwrap();
    jsonschema::validate(&schema(), &json).unwrap();
    let registry = parse_source_registry(&input).unwrap();
    assert_eq!(registry.applications[0].id, "org.example.Editor");
}

#[test]
fn invalid_fixtures_are_rejected_by_schema_or_semantics() {
    for (name, expected) in [
        ("invalid-command.json", "registro JSON inválido"),
        ("invalid-http.json", "HTTPS"),
        ("invalid-ambiguous.json", "ambíguo"),
        ("invalid-limits.json", "redirects"),
    ] {
        let input = fixture(name);
        let json: serde_json::Value = serde_json::from_str(&input).unwrap();
        let schema_valid = jsonschema::is_valid(&schema(), &json);
        let error = parse_source_registry(&input).unwrap_err().to_string();
        assert!(
            !schema_valid || error.contains(expected),
            "{name}: schema={schema_valid} error={error}"
        );
    }
}

#[test]
fn executable_fields_are_not_part_of_the_versioned_format() {
    let schema = schema().to_string();
    for forbidden in ["command", "shell", "post_install", "arguments", "script"] {
        assert!(!schema.contains(&format!("\"{forbidden}\"")), "{forbidden}");
    }
}
