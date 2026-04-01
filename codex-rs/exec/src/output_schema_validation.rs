use codex_core::parse_tool_input_schema;
use serde_json::Value;

pub(crate) fn validate_final_message(
    final_message: Option<&str>,
    output_schema: &Value,
) -> Result<(), String> {
    let final_message =
        final_message.ok_or_else(|| "agent returned no final message to validate".to_string())?;
    let final_json = serde_json::from_str::<Value>(final_message)
        .map_err(|err| format!("final agent message is not valid JSON: {err}"))?;
    let normalized_schema = parse_tool_input_schema(output_schema)
        .map_err(|err| format!("failed to normalize output schema for local validation: {err}"))?;
    let normalized_schema = serde_json::to_value(normalized_schema)
        .map_err(|err| format!("failed to serialize normalized output schema: {err}"))?;
    validate_json_value(&final_json, &normalized_schema, "$")
}

fn validate_json_value(value: &Value, schema: &Value, path: &str) -> Result<(), String> {
    let Some(schema_type) = schema.get("type").and_then(Value::as_str) else {
        return Ok(());
    };

    match schema_type {
        "boolean" => ensure_type(value.is_boolean(), value, path, "boolean"),
        "string" => ensure_type(value.is_string(), value, path, "string"),
        "number" | "integer" => ensure_type(value.is_number(), value, path, "number"),
        "array" => {
            let items = value
                .as_array()
                .ok_or_else(|| type_mismatch(path, value, "array"))?;
            let item_schema = schema
                .get("items")
                .ok_or_else(|| format!("{path} array schema is missing items"))?;
            for (index, item) in items.iter().enumerate() {
                validate_json_value(item, item_schema, &format!("{path}[{index}]"))?;
            }
            Ok(())
        }
        "object" => validate_object(value, schema, path),
        _ => Ok(()),
    }
}

fn validate_object(value: &Value, schema: &Value, path: &str) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| type_mismatch(path, value, "object"))?;
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        for required_key in required.iter().filter_map(Value::as_str) {
            if !object.contains_key(required_key) {
                return Err(format!("{} is required", property_path(path, required_key)));
            }
        }
    }

    for (key, field_value) in object {
        if let Some(field_schema) = properties.get(key) {
            validate_json_value(field_value, field_schema, &property_path(path, key))?;
            continue;
        }

        match schema.get("additionalProperties") {
            Some(Value::Bool(false)) => {
                return Err(format!(
                    "{} is not allowed by additionalProperties: false",
                    property_path(path, key)
                ));
            }
            Some(Value::Bool(true)) | None => {}
            Some(field_schema) => {
                validate_json_value(field_value, field_schema, &property_path(path, key))?;
            }
        }
    }

    Ok(())
}

fn ensure_type(
    predicate: bool,
    value: &Value,
    path: &str,
    expected_type: &str,
) -> Result<(), String> {
    if predicate {
        Ok(())
    } else {
        Err(type_mismatch(path, value, expected_type))
    }
}

fn type_mismatch(path: &str, value: &Value, expected_type: &str) -> String {
    format!(
        "{path} expected {expected_type}, got {}",
        json_type_name(value)
    )
}

fn property_path(path: &str, key: &str) -> String {
    format!("{path}.{key}")
}

fn json_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

#[cfg(test)]
mod tests {
    use super::validate_final_message;
    use serde_json::json;

    #[test]
    fn accepts_matching_object_payload() {
        let schema = json!({
            "type": "object",
            "properties": {
                "status": { "type": "string" },
                "score": { "type": "number" }
            },
            "required": ["status", "score"],
            "additionalProperties": false
        });

        let result = validate_final_message(Some(r#"{"status":"ok","score":6.5}"#), &schema);

        assert!(result.is_ok(), "expected success, got {result:?}");
    }

    #[test]
    fn rejects_invalid_json_payload() {
        let schema = json!({
            "type": "object",
            "properties": {
                "status": { "type": "string" }
            },
            "required": ["status"]
        });

        let error = validate_final_message(Some("status: ok"), &schema).expect_err("should fail");

        assert!(
            error.contains("not valid JSON"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn rejects_missing_required_property() {
        let schema = json!({
            "type": "object",
            "properties": {
                "status": { "type": "string" },
                "score": { "type": "number" }
            },
            "required": ["status", "score"],
            "additionalProperties": false
        });

        let error =
            validate_final_message(Some(r#"{"status":"ok"}"#), &schema).expect_err("should fail");

        assert_eq!("$.score is required", error);
    }

    #[test]
    fn rejects_additional_properties_when_disallowed() {
        let schema = json!({
            "type": "object",
            "properties": {
                "status": { "type": "string" }
            },
            "required": ["status"],
            "additionalProperties": false
        });

        let error = validate_final_message(Some(r#"{"status":"ok","extra":"value"}"#), &schema)
            .expect_err("should fail");

        assert_eq!(
            "$.extra is not allowed by additionalProperties: false",
            error
        );
    }
}
