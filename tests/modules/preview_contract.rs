use super::*;
use serde_json::json;

fn registry() -> Registry {
    Registry::load(std::path::Path::new(
        &std::env::var_os("CIRNET_CONTRACTS_ROOT").expect("select pinned Contracts resources"),
    ))
    .expect("load pinned Contracts registry")
}

fn canonical_physical_graph() -> Value {
    serde_json::from_str(include_str!(
        "../fixtures/assignments/assignment-reference-v1.3.json"
    ))
    .unwrap()
}

#[test]
#[ignore = "requires the pinned Contracts resource directory"]
fn public_graph_route_accepts_only_circuitgraph_13() {
    let registry = registry();
    let result = validate_graph(&registry, &canonical_physical_graph()).unwrap();
    assert_eq!(result["valid"], true);

    for version in ["1.0", "1.1", "1.2"] {
        let graph = json!({"schema_version":version, "circuit_id":"retired",
            "modules":[], "connections":[]});
        let error = validate_graph(&registry, &graph).unwrap_err();
        assert_eq!(error.status, 422);
        assert_eq!(error.code, "UNSUPPORTED_SCHEMA_VERSION");
    }
    let error = validate_graph(&registry, &Value::Null).unwrap_err();
    assert_eq!(error.status, 422);
    let malformed = raw_graph_error();
    assert_eq!(malformed.status, 422);
    assert_eq!(malformed.code, "SCHEMA_VALIDATION_ERROR");
}

#[test]
#[ignore = "requires the pinned Contracts resource directory"]
fn physical_binding_validation_rejects_an_unknown_contact_or_board() {
    let registry = registry();
    let mut graph = canonical_physical_graph();
    assert_eq!(validate_graph(&registry, &graph).unwrap()["valid"], true);

    let mount = &mut graph["physical"]["mounts"][0];
    let mut invalid_contact = mount.clone();
    invalid_contact["contacts"][0]["contact"] = json!("missing-contact");
    let mut invalid_board = mount.clone();
    invalid_board["board"] = json!("missing-board");
    for invalid in [invalid_contact, invalid_board] {
        graph["physical"]["mounts"][0] = invalid;
        let error = validate_graph(&registry, &graph).unwrap_err();
        assert_eq!(error.status, 422);
        assert_eq!(error.code, "SCHEMA_VALIDATION_ERROR");
    }
}
