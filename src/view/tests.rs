use super::*;
use crate::view;

fn validate_schema(tree: &ViewTree) {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../schemas/ame-view-tree.schema.json"))
            .expect("schema JSON is valid");
    let validator = jsonschema::validator_for(&schema).expect("schema compiles");
    let serialized = serde_json::to_value(tree).expect("tree serializes");
    assert!(
        validator.is_valid(&serialized),
        "invalid tree: {serialized:#}"
    );
}

#[test]
fn view_tree_fixtures_match_current_schema_and_validation() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../schemas/ame-view-tree.schema.json"))
            .expect("schema JSON is valid");
    let validator = jsonschema::validator_for(&schema).expect("schema compiles");
    let fixtures: serde_json::Value =
        serde_json::from_str(include_str!("../../tests/fixtures/view-tree-v80.json"))
            .expect("v80 fixture JSON is valid");
    for case in fixtures["cases"].as_array().expect("fixture cases") {
        let name = case["name"].as_str().expect("case name");
        let valid = case["valid"].as_bool().expect("case validity");
        let input = &case["input"];
        let schema_ok = validator.is_valid(input);
        let parsed = serde_json::from_value::<ViewTree>(input.clone());
        let runtime_ok = parsed.as_ref().is_ok_and(|tree| tree.validate().is_ok());
        if valid {
            assert!(schema_ok, "valid fixture {name} rejected by the schema");
            assert!(
                runtime_ok,
                "valid fixture {name} rejected by runtime validation"
            );
        } else {
            assert!(
                !(schema_ok && runtime_ok),
                "invalid fixture {name} accepted by schema and runtime"
            );
        }
    }
}

#[path = "tests/grp01.rs"]
mod grp01;
#[path = "tests/grp02.rs"]
mod grp02;
