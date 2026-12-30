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

#[path = "tests/grp01.rs"]
mod grp01;
#[path = "tests/grp02.rs"]
mod grp02;
#[path = "tests/audit_regressions.rs"]
mod audit_regressions;
