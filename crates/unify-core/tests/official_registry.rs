use unify_core::registry::parse_source_registry;

#[test]
fn curated_official_registry_is_semantically_valid_and_has_50_unique_apps() {
    let input = include_str!("../../../registry/official-apps.json");
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../../../contracts/json/unify-source-registry.schema.json"
    ))
    .unwrap();
    let json: serde_json::Value = serde_json::from_str(input).unwrap();
    jsonschema::validate(&schema, &json).unwrap();
    let registry = parse_source_registry(input).unwrap();
    assert!(registry.applications.len() >= 50);
    let mut ids = std::collections::BTreeSet::new();
    for app in &registry.applications {
        assert!(ids.insert(&app.id));
        assert_eq!(app.sources.len(), 1);
    }
}
