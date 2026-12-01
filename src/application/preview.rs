use crate::{error::ApiError, hardware::HardwareClient};
use cirnet_contracts_native::validation::{Registry, ValidationError};
use serde_json::{Value, json};

const PREVIEW_FAILURE: &str = "The physical preview could not compile or settle this design.";

pub fn validate_graph(registry: &Registry, graph: &Value) -> Result<Value, ApiError> {
    validated_graph(registry, graph)?;
    Ok(json!({"valid":true,"code":"OK","message":"CircuitGraph 1.3 is structurally valid."}))
}

pub async fn physical_preview(
    registry: &Registry,
    hardware: &HardwareClient,
    graph: &Value,
) -> Result<Value, ApiError> {
    let graph = validated_graph(registry, graph)?;
    let result = hardware
        .preview(&graph)
        .await
        .map_err(|error| validation_error(&error.code, PREVIEW_FAILURE))?
        .ok_or_else(|| ApiError::new("HARDWARE_UNAVAILABLE", 503))?;
    let validated = registry
        .validate("PhysicalPreviewResult", "transport", &result)
        .map_err(|_| validation_error("PROTOCOL_MISMATCH", PREVIEW_FAILURE))?;
    let Value::Object(mut result) = validated else {
        return Err(validation_error("PROTOCOL_MISMATCH", PREVIEW_FAILURE));
    };
    result.insert("provenance".into(), json!("simulation_preview"));
    result.insert(
        "limitations".into(),
        json!([
            "Educational DC and digital component models have a limited execution envelope.",
            "Physical acquisition and full SPICE or mixed-signal execution remain unavailable.",
        ]),
    );
    let mut value = Value::Object(result);
    remove_optional_nulls(&mut value);
    Ok(value)
}

fn validated_graph(registry: &Registry, graph: &Value) -> Result<Value, ApiError> {
    if graph.get("schema_version").and_then(Value::as_str) != Some("1.3") {
        return Err(validation_error(
            "UNSUPPORTED_SCHEMA_VERSION",
            "Expected CircuitGraph 1.3.",
        ));
    }
    registry
        .validate("CircuitGraphV13", "structural", graph)
        .map_err(|error| match error {
            ValidationError::Invalid(issue) => {
                validation_error("SCHEMA_VALIDATION_ERROR", &issue.message)
            }
            _ => ApiError::new("INTERNAL_ERROR", 500),
        })
}

fn validation_error(code: &str, message: &str) -> ApiError {
    ApiError::new(code, 422)
        .with_message(message)
        .with_body(json!({"valid":false,"code":code,"message":message}))
}

fn remove_optional_nulls(value: &mut Value) {
    match value {
        Value::Object(object) => {
            object.retain(|_, value| !value.is_null());
            for value in object.values_mut() {
                remove_optional_nulls(value);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(remove_optional_nulls),
        _ => {}
    }
}

#[cfg(test)]
#[path = "../../tests/modules/preview_contract.rs"]
mod tests;

pub(crate) fn raw_graph_error() -> ApiError {
    validation_error(
        "SCHEMA_VALIDATION_ERROR",
        "Expected a JSON CircuitGraph 1.3.",
    )
}
